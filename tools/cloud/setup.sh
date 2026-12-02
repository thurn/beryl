#!/usr/bin/env bash
# Bootstraps a cloud container at snapshot build. Runs as root from the checkout's parent.
# The environment snapshots the filesystem only if setup ends within about five minutes, and
# its own apt step runs first, so this script keeps to a budget (`SETUP_BUDGET_SECONDS`).
#
# Steps run in the order of what a session cannot work without: `just`, `uv` and
# `cargo-nextest`, then `ignite`, then the system packages, then the oracles,
# `gungraun-runner` and a warm engine build. Each step states the fewest seconds it needs; a
# step is skipped when less than that is left, and every timed command inside a step is
# limited to what is left, so no step runs past the budget. Every step tolerates failure, so
# the snapshot is still taken when one fails.
#
# The script writes `/var/lib/beryl/setup.json` with each step's name, outcome (`ok`,
# `failed` or `skipped`) and seconds, so that a session can tell why a tool is missing. A
# change here reaches containers only when the snapshot is rebuilt.

# The step functions are called through `step`, which shellcheck cannot follow.
# shellcheck disable=SC2329
set -u -o pipefail

START=$(date +%s)
BUDGET=${SETUP_BUDGET_SECONDS:-200}
BIN=/usr/local/bin
REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
RECORD=${SETUP_RECORD:-/var/lib/beryl/setup.json}
RECORDS=()

log() { echo "setup: $*"; }
left() { echo $(( BUDGET - ($(date +%s) - START) )); }
# Runs a command under `timeout`, limited to what is left of the budget, or to $1 seconds when
# that is smaller. Fails without running it when fewer than 5 seconds are left, because
# `timeout 0` would run it with no limit and a negative limit is an error.
bounded() {
  local limit
  limit=$(left)
  [ "$1" -lt "$limit" ] && limit=$1
  shift
  [ "$limit" -ge 5 ] || return 124
  timeout "$limit" "$@"
}
write_record() {
  local IFS=,
  mkdir -p "$(dirname "$RECORD")" \
    && printf '{"budget":%s,"seconds":%s,"steps":[%s]}\n' \
      "$BUDGET" "$(( $(date +%s) - START ))" "${RECORDS[*]}" > "$RECORD"
}
# `step <name> <minimum seconds> <function>`: runs the function when at least the minimum is
# left of the budget, and records its outcome either way.
step() {
  local name=$1 minimum=$2 began outcome
  shift 2
  began=$(date +%s)
  if [ "$(left)" -lt "$minimum" ]; then
    outcome=skipped
    log "$name skipped: $(left) s left, needs $minimum"
  else
    log "$name"
    if "$@"; then outcome=ok; else outcome=failed; log "$name failed (continuing)"; fi
  fi
  RECORDS+=("{\"name\":\"$name\",\"outcome\":\"$outcome\",\"seconds\":$(( $(date +%s) - began ))}")
  write_record
}

case "$(uname -m)" in
  aarch64 | arm64) NEXTEST_TARGET=linux-arm ;;
  *) NEXTEST_TARGET=linux ;;
esac

# Release binaries: `cargo install --locked` took 6 and 2.5 minutes.
install_just() {
  bounded 60 curl -LsSf https://just.systems/install.sh \
    | bash -s -- --force --to "$BIN"
}
install_uv() {
  command -v uv > /dev/null 2>&1 && return 0
  bounded 60 python3 -m pip install --quiet --break-system-packages uv 2> /dev/null \
    || bounded 60 python3 -m pip install --quiet uv 2> /dev/null \
    || bounded 60 curl -LsSf https://astral.sh/uv/install.sh \
      | UV_INSTALL_DIR="$BIN" UV_NO_MODIFY_PATH=1 sh
}
install_nextest() {
  bounded 60 curl -LsSf "https://get.nexte.st/latest/$NEXTEST_TARGET" \
    | tar -xzf - -C "$BIN"
}
# The snapshot's `ignite` is built from `origin/master`, never from the branch the session
# checked out: a clone holds only branches, and master holds every released change to Ignite.
# It is kept as `$HOME/.ignite/bin/<commit>/ignite`, the layout of Ignite's executable store, so
# that `ignite start` can tell which commit it was built from. The daemons run the release ref
# (`[repository] release`), which moves at each landing of Ignite's source, ahead of master, so
# `ignite start` builds the release ref's `ignite` when it has changed Ignite since this commit
# (ignite/crates/ignite_cli/src/cloud_version.rs).
build_ignite() {
  [ -f "$REPO/ignite/Cargo.toml" ] || return 0
  local tree commit store
  tree=$(mktemp -d)/master
  git -C "$REPO" worktree add --detach "$tree" origin/master > /dev/null 2>&1 || return 1
  commit=$(git -C "$tree" rev-parse HEAD) || return 1
  store="$HOME/.ignite/bin/$commit"
  bounded 600 cargo build --quiet --release --manifest-path "$tree/ignite/Cargo.toml" \
    -p ignite_cli --target-dir "$tree/ignite/target" || return 1
  mkdir -p "$store" && cp "$tree/ignite/target/release/ignite" "$store/ignite" \
    && ln -sf "$store/ignite" "$BIN/ignite"
}
# The engine's dependency `openssl-sys` needs the OpenSSL headers and `pkg-config`. The oracle
# checks need JDK 21 and Maven (`tools/src/beryl_tools/oracles.py` finds them under
# /usr/lib/jvm and on the PATH), `zstd` unpacks the prebuilt oracles, and the count gate
# (`just count-gate --relative`) runs its benchmarks under Valgrind. The client's Linux check
# families build `beryl_client`, whose `rodio` playback goes through `cpal` to `alsa-sys`, which
# finds the ALSA headers through `pkg-config`; and `just client png`, `film`, `spec`, `check`
# and `test` render through Vulkan, which a container without a GPU gets from Mesa's llvmpipe
# driver in `mesa-vulkan-drivers`, loaded through `libvulkan1`.
PACKAGES=(pkg-config libssl-dev libasound2-dev mesa-vulkan-drivers libvulkan1
  openjdk-21-jdk-headless maven zstd valgrind)
apt_install() {
  DEBIAN_FRONTEND=noninteractive bounded 150 apt-get install -y -qq --no-install-recommends \
    "${PACKAGES[@]}" > /dev/null 2>&1
}
install_packages() {
  command -v apt-get > /dev/null 2>&1 || return 0
  apt_install || { bounded 60 apt-get update -qq > /dev/null 2>&1 && apt_install; }
}
# The prebuilt XMage and Forge (`by oracle-pack`), from the hub's public URL. The archive's name
# holds a key computed from the checkout, so it is the one built for these pins and harnesses.
# Skipped quietly when the setting, the key or the archive is missing: the oracle families are
# then incomplete, as they are on a machine without `just oracle-setup`.
fetch_oracles() {
  local url key cache
  url=$(sed -n 's/^public_url *= *"\(.*\)"/\1/p' "$REPO/ignite.toml" | head -n 1)
  [ -n "$url" ] || return 0
  key=$(python3 -I "$REPO/tools/src/beryl_tools/oracle_pack.py" key 2> /dev/null) || return 0
  cache=${BERYL_CACHE:-$HOME/Library/Caches/beryl}/oracles
  mkdir -p "$cache" || return 1
  local archive="$cache/oracles-$key.tar.zst"
  if ! bounded 600 curl -fsSL -o "$archive" "$url/artifacts/oracles-$key.tar.zst"; then
    rm -f "$archive"
    log "no oracles-$key archive on the hub; skipped"
    return 0
  fi
  bounded 120 tar --use-compress-program zstd -xf "$archive" -C "$cache"
  local status=$?
  rm -f "$archive"
  return "$status"
}
# The count gate's runner must be the release `engine/Cargo.lock` pins. Installed here, the
# snapshot keeps it; otherwise `bench.provision_script` installs it in every session that counts.
install_gungraun() {
  local version
  version=$(sed -n '/^name = "gungraun"$/{n;s/^version = "\(.*\)"$/\1/p;}' "$REPO/engine/Cargo.lock")
  [ -n "$version" ] || return 0
  gungraun-runner --version 2> /dev/null | grep -qF "$version" && return 0
  (cd "$REPO" && bounded 600 cargo install --quiet --locked gungraun-runner --version "$version")
}
# A cold build takes about 200 s, so it rarely finishes. Cargo keeps every crate it finished
# before the limit, so even a partial build warms `engine/target` for the session, and running
# out of budget (`timeout`'s status 124) counts as done.
build_engine() {
  (cd "$REPO/engine" && bounded 600 cargo build --quiet --workspace --tests)
  local status=$?
  [ "$status" -eq 124 ] && { log "engine build stopped at the budget; finished crates kept"; return 0; }
  return "$status"
}

step "just" 10 install_just
step "uv" 10 install_uv
step "cargo-nextest" 10 install_nextest
step "ignite" 60 build_ignite
step "system packages" 30 install_packages
step "oracles" 20 fetch_oracles
step "gungraun-runner" 60 install_gungraun
step "engine tests build" 30 build_engine
log "done in $(( $(date +%s) - START )) seconds; record in $RECORD"
exit 0

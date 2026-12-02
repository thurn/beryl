#!/usr/bin/env bash
# Bootstraps a cloud container at snapshot build. Runs as root from the checkout's parent,
# and must finish within four minutes in total. Every step tolerates failure, so the
# snapshot is still taken when one fails. A change here reaches containers only when the
# snapshot is rebuilt.
set -u

START=$(date +%s)
BUDGET=${SETUP_BUDGET_SECONDS:-200}
BIN=/usr/local/bin
REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)

log() { echo "setup: $*"; }
left() { echo $(( BUDGET - ($(date +%s) - START) )); }
step() {
  local name=$1
  shift
  log "$name"
  "$@" || log "$name failed (continuing)"
}

case "$(uname -m)" in
  aarch64 | arm64) NEXTEST_TARGET=linux-arm ;;
  *) NEXTEST_TARGET=linux ;;
esac

# Release binaries: `cargo install --locked` took 6 and 2.5 minutes.
install_nextest() {
  curl -LsSf --max-time 60 "https://get.nexte.st/latest/$NEXTEST_TARGET" | tar -xzf - -C "$BIN"
}
install_just() {
  curl -LsSf --max-time 60 https://just.systems/install.sh | bash -s -- --force --to "$BIN"
}
install_uv() {
  command -v uv > /dev/null 2>&1 && return 0
  python3 -m pip install --quiet --break-system-packages uv 2> /dev/null \
    || python3 -m pip install --quiet uv 2> /dev/null \
    || curl -LsSf --max-time 60 https://astral.sh/uv/install.sh | UV_INSTALL_DIR="$BIN" UV_NO_MODIFY_PATH=1 sh
}
# The engine's dependency `openssl-sys` needs the OpenSSL headers and `pkg-config`. The oracle
# checks need JDK 21 and Maven (`tools/src/beryl_tools/oracles.py` finds them under
# /usr/lib/jvm and on the PATH), `zstd` unpacks the prebuilt oracles, and the count gate
# (`just count-gate --relative`) runs its benchmarks under Valgrind.
install_packages() {
  command -v apt-get > /dev/null 2>&1 || return 0
  DEBIAN_FRONTEND=noninteractive timeout 90 apt-get install -y -qq pkg-config libssl-dev openjdk-21-jdk-headless maven zstd valgrind > /dev/null 2>&1 \
    || { timeout 60 apt-get update -qq > /dev/null 2>&1 \
      && DEBIAN_FRONTEND=noninteractive timeout 90 apt-get install -y -qq pkg-config libssl-dev openjdk-21-jdk-headless maven zstd valgrind > /dev/null 2>&1; }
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
  # Skips quietly while `ignite` does not yet build on Linux.
  if timeout "$(( $(left) - 60 ))" cargo build --release --manifest-path "$tree/ignite/Cargo.toml" \
    -p ignite_cli --target-dir "$tree/ignite/target" > /dev/null 2>&1; then
    mkdir -p "$store" && cp "$tree/ignite/target/release/ignite" "$store/ignite" \
      && ln -sf "$store/ignite" "$BIN/ignite"
  else
    log "ignite does not build here yet; skipped"
  fi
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
  if ! curl -fsSL --max-time "$(( $(left) - 60 ))" -o "$archive" "$url/artifacts/oracles-$key.tar.zst"; then
    rm -f "$archive"
    log "no oracles-$key archive on the hub; skipped"
    return 0
  fi
  tar --use-compress-program zstd -xf "$archive" -C "$cache"
  rm -f "$archive"
}
# The count gate's runner must be the release `engine/Cargo.lock` pins. Installed here, the
# snapshot keeps it; otherwise `bench.provision_script` installs it in every session that counts.
install_gungraun() {
  local version
  version=$(sed -n '/^name = "gungraun"$/{n;s/^version = "\(.*\)"$/\1/p;}' "$REPO/engine/Cargo.lock")
  [ -n "$version" ] || return 0
  gungraun-runner --version 2> /dev/null | grep -qF "$version" && return 0
  (cd "$REPO" && timeout 150 cargo install --quiet --locked gungraun-runner --version "$version")
}
build_engine() {
  local remaining
  remaining=$(left)
  [ "$remaining" -gt 20 ] || return 0
  (cd "$REPO/engine" && timeout "$remaining" cargo build --workspace --tests)
}

step "system packages" install_packages
step "cargo-nextest" install_nextest
step "just" install_just
step "uv" install_uv
step "ignite" build_ignite
step "oracles" fetch_oracles
step "gungraun-runner" install_gungraun
step "engine tests build" build_engine
log "done in $(( $(date +%s) - START )) seconds"
exit 0

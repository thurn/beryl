#!/usr/bin/env bash
# Bootstraps a cloud container at snapshot build. Runs as root from the checkout's parent.
# The environment snapshots the filesystem only if setup ends within about five minutes, and
# its own apt step runs first, so this script keeps to a budget (`SETUP_BUDGET_SECONDS`).
#
# Every step first checks whether its result is already in place and returns at once if so, so
# running the script again over a snapshot an older version built costs only the steps whose
# result changed (see `tools/cloud/session_start.sh`).
#
# Steps run in the order of what a session cannot work without: Cargo's settings, `just`, `uv`
# and `cargo-nextest`, then `ignite`, then the system packages, then the oracles,
# `gungraun-runner` and the Japanese font pack. Each step states the fewest seconds it needs; a
# step is skipped when less than that is left, and every timed command inside a step is
# limited to what is left, so no step runs past the budget. Every step tolerates failure, so
# the snapshot is still taken when one fails.
#
# The script writes `/var/lib/vellum/setup.json` with each step's name, outcome (`ok`,
# `failed` or `skipped`) and seconds, so that a session can tell why a tool is missing, and the
# SHA-256 of this script. The environment rebuilds its snapshot only when its own setup script
# (which calls this one) changes or after about seven days, so a change here would otherwise not
# reach containers: `tools/cloud/session_start.sh` runs this script again at session start when
# the record is missing or names another version of it.

# The step functions are called through `step`, which shellcheck cannot follow.
# shellcheck disable=SC2329
set -u -o pipefail

START=$(date +%s)
BUDGET=${SETUP_BUDGET_SECONDS:-200}
BIN=/usr/local/bin
REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
RECORD=${SETUP_RECORD:-/var/lib/vellum/setup.json}
RECORDS=()
# The record names the version of this script that wrote it, so that
# `tools/cloud/session_start.sh` can tell a snapshot built by an older version and run this one.
SCRIPT_HASH=$(sha256sum "${BASH_SOURCE[0]}" | cut -d ' ' -f 1)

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
    && printf '{"script":"%s","budget":%s,"seconds":%s,"steps":[%s]}\n' \
      "$SCRIPT_HASH" "$BUDGET" "$(( $(date +%s) - START ))" "${RECORDS[*]}" > "$RECORD"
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
  aarch64 | arm64) NEXTEST_TARGET=linux-arm JUST_TARGET=aarch64-unknown-linux-musl ;;
  *) NEXTEST_TARGET=linux JUST_TARGET=x86_64-unknown-linux-musl ;;
esac
# just.systems' install script asks api.github.com for the latest release, which refuses
# unauthenticated requests from the containers' shared egress address, so the step failed in
# every container. The release archive itself downloads from github.com without the API.
JUST_VERSION=1.59.0

# Release binaries: `cargo install --locked` took 6 and 2.5 minutes.
install_just() {
  command -v just > /dev/null 2>&1 && return 0
  local base=https://github.com/casey/just/releases/download/$JUST_VERSION
  bounded 60 curl -LsSf "$base/just-$JUST_VERSION-$JUST_TARGET.tar.gz" \
    | tar -xzf - -C "$BIN" just
}
install_uv() {
  command -v uv > /dev/null 2>&1 && return 0
  bounded 60 python3 -m pip install --quiet --break-system-packages uv 2> /dev/null \
    || bounded 60 python3 -m pip install --quiet uv 2> /dev/null \
    || bounded 60 curl -LsSf https://astral.sh/uv/install.sh \
      | UV_INSTALL_DIR="$BIN" UV_NO_MODIFY_PATH=1 sh
}
install_nextest() {
  command -v cargo-nextest > /dev/null 2>&1 && return 0
  bounded 60 curl -LsSf "https://get.nexte.st/latest/$NEXTEST_TARGET" \
    | tar -xzf - -C "$BIN"
}
# The snapshot's `ignite` is built from the release ref (`[repository] release` in
# `ignite.toml`), which the daemons run and which moves at each landing of Ignite's source, ahead
# of master. A clone holds only branches, so the ref is fetched first; when that fails, the build
# falls back to `origin/master`, never the branch the session checked out. It is kept as
# `$HOME/.ignite/bin/<commit>/ignite`, the layout of Ignite's executable store, so that
# `ignite start` can tell which commit it was built from and build the release ref's `ignite`
# when this one is behind it (ignite/crates/ignite_daemon/src/cloud_version.rs). Building the
# release ref here saves that second build of about four minutes.
#
# Before building, the step downloads the release `ignite` that the pack producer
# (`tools/src/vellum_tools/cloud_pack.py`) uploads as `ignite-linux-<commit>.tar.zst`, trying the
# checkout's HEAD and its first-parent ancestors, up to 30, as the pack lookup does. It keeps a
# download only if `ignite --version` runs; otherwise it falls back to the build below.
#
# The build takes about 200 s on a container's 4 cores, as long as the whole budget, so its
# target folder is fixed rather than temporary: the crates finished when the budget runs out
# stay in the snapshot, and the session-start hook's run finishes the build in seconds.
fetch_ignite() {
  command -v zstd > /dev/null 2>&1 \
    || DEBIAN_FRONTEND=noninteractive bounded 40 apt-get install -y -qq zstd > /dev/null 2>&1
  command -v zstd > /dev/null 2>&1 || return 1
  local commit dir archive
  archive=$(mktemp) || return 1
  for commit in $(git -C "$REPO" rev-list --first-parent --max-count=30 HEAD 2> /dev/null); do
    fetch_mirrored "ignite-linux-$commit.tar.zst" "$archive" || continue
    dir="$HOME/.ignite/bin/$commit"
    mkdir -p "$dir" || continue
    if tar --use-compress-program zstd -xf "$archive" -C "$dir" ignite 2> /dev/null \
      && "$dir/ignite" --version > /dev/null 2>&1; then
      rm -f "$archive"
      ln -sf "$dir/ignite" "$BIN/ignite"
      log "ignite $commit downloaded from the mirror"
      return 0
    fi
    rm -rf "$dir"
  done
  rm -f "$archive"
  return 1
}
build_ignite() {
  [ -f "$REPO/ignite/Cargo.toml" ] || return 0
  local tree target commit store release base=origin/master
  release=$(sed -n 's/^release *= *"\(.*\)"/\1/p' "$REPO/ignite.toml" | head -n 1)
  if [ -n "$release" ] && bounded 60 git -C "$REPO" fetch --quiet --no-tags origin \
    "+$release:refs/remotes/origin/ignite-release" 2> /dev/null; then
    base=refs/remotes/origin/ignite-release
  fi
  commit=$(git -C "$REPO" rev-parse "$base") || return 1
  store="$HOME/.ignite/bin/$commit"
  if [ -x "$store/ignite" ]; then
    ln -sf "$store/ignite" "$BIN/ignite"
    return 0
  fi
  fetch_ignite && return 0
  if [ "${SETUP_SESSION_START:-0}" = "1" ] && command -v ignite > /dev/null 2>&1; then
    log "ignite source build skipped at session start; using existing $(command -v ignite)"
    return 0
  fi
  tree=$(mktemp -d)/ignite
  target="$HOME/.ignite/build-target"
  git -C "$REPO" worktree add --detach "$tree" "$commit" > /dev/null 2>&1 || return 1
  bounded 600 cargo build --quiet --release --manifest-path "$tree/ignite/Cargo.toml" \
    -p ignite_cli --target-dir "$target" || return 1
  mkdir -p "$store" && cp "$target/release/ignite" "$store/ignite" \
    && ln -sf "$store/ignite" "$BIN/ignite"
}
# The engine's dependency `openssl-sys` needs the OpenSSL headers and `pkg-config`. The oracle
# checks need JDK 21 and Maven (`tools/src/vellum_tools/oracles.py` finds them under
# /usr/lib/jvm and on the PATH), `zstd` unpacks the prebuilt oracles, and the count gate
# (`just count-gate`) runs its benchmarks under Valgrind. The client's Linux check
# families build `vellum_client`, whose `rodio` playback goes through `cpal` to `alsa-sys`, which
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
  dpkg -s "${PACKAGES[@]}" > /dev/null 2>&1 && return 0
  apt_install || { bounded 60 apt-get update -qq > /dev/null 2>&1 && apt_install; }
}
# The address the hub's public listener serves artifacts at. Every hub route is under
# `/<project>/api`, so an artifact is `<public_url>/<project>/api/artifacts/<name>`, with both
# settings from `[hub]` in `ignite.toml`. Until 2026-12-02 this script asked for
# `<public_url>/artifacts/<name>`, which answers 404, so no container got the prebuilt oracles.
# Prints nothing when either setting is missing.
artifacts_url() {
  local url project
  url=$(sed -n '/^\[hub\]/,/^\[/s/^public_url *= *"\(.*\)"/\1/p' "$REPO/ignite.toml" | head -n 1)
  project=$(sed -n '/^\[hub\]/,/^\[/s/^project *= *"\(.*\)"/\1/p' "$REPO/ignite.toml" | head -n 1)
  [ -n "$url" ] && [ -n "$project" ] && echo "${url%/}/$project/api/artifacts"
}
# The mirror of the hub's artifacts in R2 (`[hub.mirror] url`), which holds each artifact as
# parts and an index; empty when the setting is missing.
mirror_url() {
  sed -n '/^\[hub\.mirror\]/,/^\[/s/^url *= *"\(.*\)"/\1/p' "$REPO/ignite.toml" | head -n 1
}
# Downloads the mirrored artifact `$1` to the file `$2`: every part in parallel, joined in the
# index's order. Returns 1 when the artifact is not mirrored or a part fails.
fetch_mirrored() {
  local url name out dir index part pids pid status
  url=$(mirror_url)
  [ -n "$url" ] || return 1
  name=$1
  out=$2
  dir=$(mktemp -d) || return 1
  index="$dir/index"
  if ! bounded 20 curl -fsS -o "$index" "${url%/}/$name.parts"; then
    rm -rf "$dir"
    return 1
  fi
  pids=()
  while read -r part _; do
    bounded 600 curl -fsS --retry 3 -o "$dir/$part" "${url%/}/$part" &
    pids+=("$!")
  done < "$index"
  status=0
  for pid in "${pids[@]}"; do
    wait "$pid" || status=1
  done
  if [ "$status" -eq 0 ]; then
    # The parts are named in order, so the index's order is the file's.
    while read -r part _; do cat "$dir/$part"; done < "$index" > "$out" || status=1
  fi
  rm -rf "$dir"
  return "$status"
}
# The prebuilt XMage and Forge (`vl oracle-pack`). The archive's name holds a key computed from
# the checkout, so it is the one built for these pins. It comes from the R2 mirror when the
# mirror has it, in parts downloaded in parallel; otherwise from the hub's public address, which
# is a single stream through Tailscale Funnel.
# Skipped quietly when the setting, the key or the archive is missing: the oracle families are
# then incomplete, as they are on a machine without `just oracle-setup`.
fetch_oracles() {
  local url key cache
  url=$(artifacts_url)
  key=$(python3 -I "$REPO/tools/src/vellum_tools/oracle_pack.py" key 2> /dev/null) || return 0
  # The default is Linux's, from `default_cache` in tools/src/vellum_tools/paths.py.
  cache=${VELLUM_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/vellum}/oracles
  mkdir -p "$cache" || return 1
  # The marker says the archive for this key was unpacked here, by this or an earlier run.
  local marker="$cache/.oracles-$key"
  [ -f "$marker" ] && return 0
  local archive="$cache/oracles-$key.tar.zst"
  if ! fetch_mirrored "oracles-$key.tar.zst" "$archive"; then
    rm -f "$archive"
    [ -n "$url" ] || return 0
    if ! bounded 600 curl -fsSL -o "$archive" "$url/oracles-$key.tar.zst"; then
      rm -f "$archive"
      log "no oracles-$key archive on the mirror or the hub; skipped"
      return 0
    fi
  fi
  bounded 120 tar --use-compress-program zstd -xf "$archive" -C "$cache"
  local status=$?
  rm -f "$archive"
  [ "$status" -eq 0 ] && touch "$marker"
  return "$status"
}
# The count gate's runner must be the release `engine/Cargo.lock` pins. Installed here, the
# snapshot keeps it; otherwise the count gate's probe (`bench.provision_script`) installs it in
# every session that counts. `cargo install` takes about 72 s on a container's 4 cores, which
# outlasted what was left of the budget on 2026-12-02, so the step first downloads the binary
# from the hub as `gungraun-runner-<key>.tar.gz`, keyed by the version and architecture. Cygnus's
# count guest runs the same Ubuntu 24.04 as a container, so its binary runs here. To upload one,
# in that guest: `key=$(printf '%s %s' <version> x86_64 | sha256sum | cut -c1-12)`, then
# `tar -czf gungraun-runner-$key.tar.gz -C ~/.cargo/bin gungraun-runner` and
# `ignite artifact put gungraun-runner-$key.tar.gz` from a fleet machine.
install_gungraun() {
  local version url key
  version=$(sed -n '/^name = "gungraun"$/{n;s/^version = "\(.*\)"$/\1/p;}' "$REPO/engine/Cargo.lock")
  [ -n "$version" ] || return 0
  gungraun-runner --version 2> /dev/null | grep -qF "$version" && return 0
  url=$(artifacts_url)
  key=$(printf '%s %s' "$version" "$(uname -m)" | sha256sum | cut -c1-12)
  if [ -n "$url" ] && bounded 60 curl -fsSL "$url/gungraun-runner-$key.tar.gz" \
    | tar -xzf - -C "$BIN" gungraun-runner 2> /dev/null \
    && "$BIN/gungraun-runner" --version 2> /dev/null | grep -qF "$version"; then
    return 0
  fi
  rm -f "$BIN/gungraun-runner"
  if [ "${SETUP_SESSION_START:-0}" = "1" ]; then
    log "gungraun-runner source build skipped at session start; installed on demand if needed"
    return 0
  fi
  (cd "$REPO" && bounded 600 cargo install --quiet --locked gungraun-runner --version "$version")
}
# Cargo settings for this container only, in Cargo's own configuration, which takes precedence
# over the profiles in `engine/Cargo.toml`. `[profile.test]` there keeps full debug info
# (`debug = 2`), and the landing gate's test builds use that profile. On a container's 4 cores,
# with no warm target folder, writing that debug info made each build slower, and the target
# folder filled the disk during a landing on 2026-12-02. Line tables still give file and line
# numbers in backtraces, and no check reads more than that. Incremental compilation stays on,
# because a worker rebuilds the crate it is changing many times in one session.
CARGO_SETTINGS='# Written by tools/cloud/setup.sh for cloud containers only.
[profile.dev]
debug = "line-tables-only"

[profile.test]
debug = "line-tables-only"

[profile.test.build-override]
debug = "line-tables-only"'
configure_cargo() {
  local config=${CARGO_HOME:-$HOME/.cargo}/config.toml
  [ -f "$config" ] && grep -qxF '# Written by tools/cloud/setup.sh for cloud containers only.' \
    "$config" && return 0
  mkdir -p "$(dirname "$config")" && printf '\n%s\n' "$CARGO_SETTINGS" >> "$config"
}
# The Japanese font pack, `data/fonts/ja/`, which is gitignored and which `vellum_host` needs to
# register the Japanese font: without it the `/japanese` variants of `client-interface` and any
# `client-test` that opens the font cannot run in a container. It is downloaded by the code
# `just fonts ja` runs (`tools/src/vellum_tools/fonts.py`), which caches under
# `$VELLUM_CACHE/fonts` and checks the SHA-256 that `data/fonts.json` pins. A failure prints its
# reason and the step goes on, so one network failure does not stop the session; the check that
# needs the font reports the missing file.
fetch_fonts() {
  local manifest="$REPO/data/fonts.json" name sha
  [ -f "$manifest" ] || return 0
  name=$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["groups"]["ja"]["files"][0]["name"])' "$manifest") || return 0
  sha=$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["groups"]["ja"]["files"][0]["sha256"])' "$manifest") || return 0
  local target="$REPO/data/fonts/ja/$name"
  [ -f "$target" ] && [ "$(sha256sum "$target" | cut -d ' ' -f 1)" = "$sha" ] && return 0
  command -v uv > /dev/null 2>&1 || { log "fonts: uv is missing; skipped"; return 0; }
  if ! (cd "$REPO" && bounded 120 uv run --quiet --project tools vl fonts ja > /dev/null); then
    log "fonts: the ja download failed; the Japanese client checks will report the missing file"
  fi
  return 0
}
fetch_cargo() {
  bounded 60 cargo fetch --quiet --locked --manifest-path "$REPO/engine/Cargo.toml"
}

step "cargo settings" 1 configure_cargo
step "just" 10 install_just
step "uv" 10 install_uv
step "cargo-nextest" 10 install_nextest
step "ignite" 60 build_ignite
step "system packages" 30 install_packages
step "oracles" 20 fetch_oracles
step "gungraun-runner" 10 install_gungraun
step "fonts" 15 fetch_fonts
step "cargo fetch" 15 fetch_cargo
log "done in $(( $(date +%s) - START )) seconds; record in $RECORD"
exit 0

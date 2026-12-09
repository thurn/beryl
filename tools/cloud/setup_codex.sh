#!/usr/bin/env bash
# Provisions a Codex Cloud container for Vellum as an unprivileged user. It is the Codex
# counterpart of `tools/cloud/setup.sh`, which assumes root (it writes `/usr/local/bin` and runs
# `apt-get install`). Run it from the environment's setup phase, the one that has network
# access, with the checkout as the working tree or as an argument: `setup_codex.sh [checkout]`.
#
# Everything lives under one private folder, `VELLUM_CODEX_HOME` (default `$HOME/.vellum-codex`):
#   cargo/, rustup/   the pinned Rust toolchain (`rust-toolchain.toml`)
#   bin/              `just`, `uv`, `cargo-nextest` and a link to the release `ignite`
#   ignite/bin/<sha>/ignite
#                     the release `ignite`, in the layout of Ignite's executable store, so that
#                     `ignite start` can tell which commit it was built from and rebuild it when
#                     it is behind (ignite/crates/ignite_daemon/src/cloud_version.rs)
#   alsa/, pkgconfig/ the image's ALSA development files, extracted without root
#   cache/, uv-cache/, uv-tools/
#                     `VELLUM_CACHE` (including the built oracles) and uv's caches
#   session/, tmp/    Ignite's private claim state and temporary files for the worker
#   env.sh            the variables a worker session needs; `. $VELLUM_CODEX_HOME/env.sh`
#
# Every step returns at once when its result is already in place, so a second run changes
# nothing. A step that cannot continue stops the script with a message that names the missing
# command, package or folder, and a nonzero status. Downloads are checked against a SHA-256
# pinned below.
#
# Test seams (the tests in `tools/tests/test_cloud_setup_codex.py` use them): `CODEX_MIRROR`
# replaces the download hosts with a folder or URL of the same file names, and
# `CODEX_CHECKSUMS` names a file of `<name> <sha256>` lines that replaces the pinned values.
set -eu -o pipefail

die() {
  echo "setup_codex: $*" >&2
  exit 1
}
log() { echo "setup_codex: $*"; }

HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
REPO=$(cd "${1:-$HERE/../..}" && pwd) || die "checkout ${1:-} is not a folder"

STATE=${VELLUM_CODEX_HOME:-${HOME:?HOME is not set}/.vellum-codex}
export CARGO_HOME=${CARGO_HOME:-$STATE/cargo}
export RUSTUP_HOME=${RUSTUP_HOME:-$STATE/rustup}
export IGNITE_HOME=${IGNITE_HOME:-$STATE/ignite}
export IGNITE_CLOUD_DIR=${IGNITE_CLOUD_DIR:-$STATE/session}
export VELLUM_CACHE=${VELLUM_CACHE:-$STATE/cache}
export UV_CACHE_DIR=${UV_CACHE_DIR:-$STATE/uv-cache}
export UV_TOOL_DIR=${UV_TOOL_DIR:-$STATE/uv-tools}
export TMPDIR=$STATE/tmp
BIN=$STATE/bin
ALSA=$STATE/alsa
VALGRIND=$STATE/valgrind
PKGCONFIG=$STATE/pkgconfig
WORK=$STATE/work

case "$(uname -m)" in
  aarch64 | arm64) ARCH=aarch64 ;;
  *) ARCH=x86_64 ;;
esac

# Pinned downloads: name, then the SHA-256 of the file as published.
JUST_VERSION=1.59.0
UV_VERSION=0.13.12
RUSTUP_VERSION=1.28.2
NEXTEST_VERSION=0.9.149
TEMURIN_VERSION=21.0.13.1
TEMURIN_BUILD=2
MAVEN_VERSION=3.9.12
checksum() {
  if [ -n "${CODEX_CHECKSUMS:-}" ]; then
    awk -v n="$1" '$1 == n { print $2 }' "$CODEX_CHECKSUMS"
    return
  fi
  case "$1" in
    just-x86_64) echo 409044617b6f06517c1035e55ca38c8c856ff8b650e41bc2aa1ef82d5903a23e ;;
    just-aarch64) echo 23871b1702bfd550fb5f901778fd4290ecf2ee034a45a889fbe96d89b188086d ;;
    uv-x86_64) echo 0bc2e0afabc7791518b20545e54bc5dec8c401b4063ce4b5060133a73210f8ee ;;
    uv-aarch64) echo 33566e9a9736a658745e843cae59e9d749c46b370ec1a96394a1bbae4cfc64bc ;;
    nextest-x86_64) echo 32d1d8c0567b7a80bee2bad8bb09125c846da96bc009b2de11ec08557290c770 ;;
    nextest-aarch64) echo 6f82e375187cf3a1f3e336879a51940c315a5d0ce7253f7e517ad28295b74189 ;;
    temurin-x86_64) echo bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e ;;
    temurin-aarch64) echo 8c72816a6b308842d5ed1f13e5826b69c567da4784f7238d7e800efa71fe54b1 ;;
    maven) echo fa2c9948729296c23afd18fd01a90f62cdda09a46191b54a8bc3764c2eee812e ;;
    rustup-x86_64) echo 20a06e644b0d9bd2fbdbfd52d42540bdde820ea7df86e92e533c073da0cdd43c ;;
    rustup-aarch64) echo e3853c5a252fca15252d07cb23a1bdd9377a8c6f3efa01531109281ae47f841c ;;
  esac
}

# Registry alias matching `tools/src/vellum_tools/cloud_pack.py` (`PACK_CARGO_HOME`) and
# `tools/cloud/session_start.sh`. Lives under `/workspace/scratch` so it works when `/tmp` is
# read-only in the Codex Cloud sandbox. Pointing this alias at `$CARGO_HOME` lets Cargo reuse
# the prebuilt pack's registry fingerprints without rewriting paths; setup fails if it cannot.
CARGO_ALIAS=${VELLUM_CLOUD_CARGO_ALIAS:-/workspace/scratch/ignite-cloud-cargo-home}

# Prerequisites first, so that a container lacking one fails before it downloads anything.
need() {
  local missing=()
  for tool in "$@"; do
    command -v "$tool" > /dev/null 2>&1 || missing+=("$tool")
  done
  [ "${#missing[@]}" -eq 0 ] || die "missing required command(s): ${missing[*]}"
}
need curl tar git sha256sum awk sed cc pkg-config readlink cmp
if [ -z "${CODEX_MIRROR:-}" ]; then need gzip; fi

# A folder counts as writable when it exists and can be written, or when the nearest existing
# ancestor can be, so that `mkdir -p` will succeed. The message names the folder and the setting
# that moves it.
ensure_dir() {
  local dir=$1 setting=$2 probe=$1
  while [ ! -e "$probe" ]; do probe=$(dirname "$probe"); done
  if [ ! -d "$probe" ] || [ ! -w "$probe" ] || [ ! -x "$probe" ]; then
    die "$dir is not writable (checked $probe); set $setting to a writable folder"
  fi
  mkdir -p "$dir" || die "cannot create $dir; set $setting to a writable folder"
}
ensure_dir "$STATE" VELLUM_CODEX_HOME
ensure_dir "$STATE/home" VELLUM_CODEX_HOME
ensure_dir "$CARGO_HOME" CARGO_HOME
ensure_dir "$RUSTUP_HOME" RUSTUP_HOME
ensure_dir "$IGNITE_HOME/bin" IGNITE_HOME
ensure_dir "$IGNITE_CLOUD_DIR" IGNITE_CLOUD_DIR
chmod 700 "$IGNITE_CLOUD_DIR"
ensure_dir "$VELLUM_CACHE" VELLUM_CACHE
ensure_dir "$UV_CACHE_DIR" UV_CACHE_DIR
ensure_dir "$UV_TOOL_DIR" UV_TOOL_DIR
ensure_dir "$TMPDIR" VELLUM_CODEX_HOME
ensure_dir "$BIN" VELLUM_CODEX_HOME
ensure_dir "$WORK" VELLUM_CODEX_HOME
[ -w "$REPO/.git" ] || [ -w "$REPO/.git/index" ] \
  || log "warning: $REPO/.git is not writable; the setup's fetch of the release ref will fail"

# `fetch <name> <path in the release host's URL> <default host> <destination>`: downloads to a
# temporary file, checks the SHA-256, then moves it into place, so a failed or truncated
# download never leaves a file that the next run would trust.
fetch() {
  local name=$1 path=$2 host=$3 dest=$4 want got tmp
  want=$(checksum "$name")
  [ -n "$want" ] || die "no pinned SHA-256 for $name"
  tmp=$(mktemp "$WORK/download.XXXXXX")
  if [ -n "${CODEX_MIRROR:-}" ]; then
    curl -fsSL -o "$tmp" "${CODEX_MIRROR%/}/$(basename "$path")" \
      || die "cannot download $(basename "$path") from $CODEX_MIRROR"
  else
    curl -fsSL -o "$tmp" "$host/$path" || die "cannot download $host/$path"
  fi
  got=$(sha256sum "$tmp" | awk '{ print $1 }')
  if [ "$got" != "$want" ]; then
    rm -f "$tmp"
    die "$name from $host/$path has SHA-256 $got, expected $want"
  fi
  mv "$tmp" "$dest"
}

# Prints each target listed in `targets = [...]` in `$REPO/rust-toolchain.toml`, one per line.
toolchain_targets() {
  awk '
    /^[[:space:]]*targets[[:space:]]*=[[:space:]]*\[/ { in_targets = 1 }
    in_targets {
      line = $0
      sub(/#.*/, "", line)
      if (match(line, /\]/)) {
        line = substr(line, 1, RSTART)
        in_targets = 0
      }
      while (match(line, /"[^"]+"/)) {
        print substr(line, RSTART + 1, RLENGTH - 2)
        line = substr(line, RSTART + RLENGTH)
      }
    }
  ' "$REPO/rust-toolchain.toml"
}

# A saved image can already have the pinned compiler, components and targets. Link that
# immutable toolchain into a private Rustup home so Cargo's cache and Rustup's settings remain
# writable.
reuse_image_toolchain() {
  local channel=$1 snapshot=${VELLUM_CODEX_TOOLCHAIN_CACHE:-}
  shift
  [ -n "$snapshot" ] || return 1
  local installed=$channel-$ARCH-unknown-linux-gnu
  local source=$snapshot/rustup/toolchains/$installed
  local destination=$RUSTUP_HOME/toolchains/$installed
  local proxies=$snapshot/cargo/bin tool target version
  local tools=(cargo rustc rustdoc rustup cargo-fmt rustfmt cargo-clippy clippy-driver)
  for tool in "${tools[@]}"; do
    [ -x "$proxies/$tool" ] || return 1
    [ "$tool" = rustup ] || [ -x "$source/bin/$tool" ] || return 1
  done
  for target; do
    [ -d "$source/lib/rustlib/$target" ] || return 1
  done
  version=$("$source/bin/rustc" --version) || return 1
  [[ "$version" == "rustc $channel "* ]] || return 1
  if [ "$(readlink "$destination" 2> /dev/null)" != "$source" ]; then
    [ ! -e "$destination" ] && [ ! -L "$destination" ] || return 1
    mkdir -p "$RUSTUP_HOME/toolchains" || return 1
    ln -s "$source" "$destination" || return 1
  fi
  if ! "$proxies/rustup" default "$channel" > "$WORK/rustup-reuse.log" 2>&1; then
    rm -f "$destination"
    return 1
  fi
  mkdir -p "$CARGO_HOME/bin" || return 1
  for tool in "${tools[@]}"; do
    [ -x "$CARGO_HOME/bin/$tool" ] || ln -sfn "$proxies/$tool" "$CARGO_HOME/bin/$tool" || return 1
  done
  log "reusing image Rust $channel"
}

install_toolchain() {
  local channel stamp target targets=() target_args=()
  channel=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$REPO/rust-toolchain.toml" | head -n 1)
  [ -n "$channel" ] || die "no channel in $REPO/rust-toolchain.toml"
  stamp="$STATE/.toolchain-$(sha256sum "$REPO/rust-toolchain.toml" | awk '{ print $1 }')"
  if [ -x "$CARGO_HOME/bin/cargo" ] && [ -f "$stamp" ]; then
    return 0
  fi
  while IFS= read -r target; do
    [ -n "$target" ] && targets+=("$target")
  done < <(toolchain_targets)
  if reuse_image_toolchain "$channel" ${targets[@]+"${targets[@]}"}; then
    touch "$stamp"
    return 0
  fi
  local installed=$channel-$ARCH-unknown-linux-gnu tool
  local destination=$RUSTUP_HOME/toolchains/$installed
  [ -L "$destination" ] && rm -f "$destination"
  for tool in cargo rustc rustdoc rustup cargo-fmt rustfmt cargo-clippy clippy-driver; do
    [ -L "$CARGO_HOME/bin/$tool" ] && rm -f "$CARGO_HOME/bin/$tool"
  done
  if [ "${#targets[@]}" -gt 0 ]; then
    for target in "${targets[@]}"; do
      target_args+=(-t "$target")
    done
  fi
  log "Rust $channel"
  local init=$WORK/rustup-init
  fetch "rustup-$ARCH" "rustup/archive/$RUSTUP_VERSION/$ARCH-unknown-linux-gnu/rustup-init" \
    https://static.rust-lang.org "$init"
  chmod +x "$init"
  "$init" -y --no-modify-path --profile minimal --default-toolchain "$channel" \
    -c rustfmt -c clippy ${target_args[@]+"${target_args[@]}"} > "$WORK/rustup-init.log" 2>&1 \
    || { tail -n 20 "$WORK/rustup-init.log" >&2; die "rustup-init failed (log $WORK/rustup-init.log)"; }
  rm -f "$init"
  [ -x "$CARGO_HOME/bin/cargo" ] || die "rustup-init did not install $CARGO_HOME/bin/cargo"
  touch "$stamp"
}

install_just() {
  [ -x "$BIN/just" ] && return 0
  log "just $JUST_VERSION"
  local archive=$WORK/just.tar.gz
  fetch "just-$ARCH" \
    "casey/just/releases/download/$JUST_VERSION/just-$JUST_VERSION-$ARCH-unknown-linux-musl.tar.gz" \
    https://github.com "$archive"
  tar -xzf "$archive" -C "$BIN" just || die "cannot unpack the just archive into $BIN"
  rm -f "$archive"
}

install_uv() {
  [ -x "$BIN/uv" ] && return 0
  log "uv $UV_VERSION"
  local archive=$WORK/uv.tar.gz
  fetch "uv-$ARCH" \
    "astral-sh/uv/releases/download/$UV_VERSION/uv-$ARCH-unknown-linux-gnu.tar.gz" \
    https://github.com "$archive"
  tar -xzf "$archive" -C "$BIN" --strip-components=1 "uv-$ARCH-unknown-linux-gnu/uv" \
    || die "cannot unpack the uv archive into $BIN"
  rm -f "$archive"
}

install_nextest() {
  [ -x "$BIN/cargo-nextest" ] && return 0
  log "cargo-nextest $NEXTEST_VERSION"
  local archive=$WORK/nextest.tar.gz release=cargo-nextest-$NEXTEST_VERSION
  fetch "nextest-$ARCH" "nextest-rs/nextest/releases/download/$release/$release-$ARCH-unknown-linux-gnu.tar.gz" \
    https://github.com "$archive"
  tar -xzf "$archive" -C "$BIN" cargo-nextest || die "cannot unpack cargo-nextest"
  rm -f "$archive"
}

# Express runs nextest directly, outside Ignite's command supervisor. A timed-out
# action can kill a shell and its children at once. Adopt and reap those children
# while nextest is still running, since Codex Cloud's PID 1 leaves them as zombies.
install_nextest_reaper() {
  [ "$(uname -s)" = Linux ] || return 0
  need python3
  local wrapper=$BIN/nextest-reaper/cargo-nextest
  mkdir -p "$(dirname "$wrapper")"
  cat > "$wrapper.new" <<'PYTHON'
#!/usr/bin/env python3
import ctypes
import os
from pathlib import Path
import signal
import sys

PR_SET_CHILD_SUBREAPER = 36
libc = ctypes.CDLL(None, use_errno=True)
if libc.prctl(PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) != 0:
    sys.exit(f"cargo-nextest: cannot become a child subreaper: {os.strerror(ctypes.get_errno())}")

program = str(Path(__file__).resolve().parents[1] / "cargo-nextest")
leader = os.posix_spawn(program, [program, *sys.argv[1:]], os.environ)


def forward(signum, _frame):
    try:
        os.kill(leader, signum)
    except ProcessLookupError:
        pass


for signum in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
    signal.signal(signum, forward)

while True:
    pid, status = os.waitpid(-1, 0)
    if pid == leader:
        break

# Collect exits already pending when nextest finishes. A running descendant must
# not delay the nextest result.
try:
    while os.waitpid(-1, os.WNOHANG)[0]:
        pass
except ChildProcessError:
    pass

code = os.waitstatus_to_exitcode(status)
sys.exit(code if code >= 0 else 128 - code)
PYTHON
  chmod +x "$wrapper.new"
  if cmp -s "$wrapper.new" "$wrapper"; then rm -f "$wrapper.new"; else mv -f "$wrapper.new" "$wrapper"; fi
}

# The address the hub's public listener serves artifacts at, and the R2 mirror (`[hub.mirror] url`),
# which holds each artifact as parts and an index.
artifacts_url() {
  local url project
  url=$(sed -n '/^\[hub\]/,/^\[/s/^public_url *= *"\(.*\)"/\1/p' "$REPO/ignite.toml" | head -n 1)
  project=$(sed -n '/^\[hub\]/,/^\[/s/^project *= *"\(.*\)"/\1/p' "$REPO/ignite.toml" | head -n 1)
  if [ -n "$url" ] && [ -n "$project" ]; then
    echo "${url%/}/$project/api/artifacts"
  fi
}

mirror_url() {
  sed -n '/^\[hub\.mirror\]/,/^\[/s/^url *= *"\(.*\)"/\1/p' "$REPO/ignite.toml" | head -n 1 || true
}

# Downloads the mirrored artifact `$1` to `$2`: validates the `.parts` index format and each
# part's byte size (matching `ignite/crates/ignite_daemon/src/trees/seed_pack.rs`), fetches all
# parts in parallel, and joins them in index order. Returns 1 when unconfigured or any check fails.
fetch_mirrored() {
  local url name out dir index part bytes got pids pid status=0
  url=$(mirror_url)
  [ -n "$url" ] || return 1
  name=$1
  out=$2
  dir=$(mktemp -d "$WORK/mirror.XXXXXX") || return 1
  index="$dir/index"
  if ! curl -fsS --connect-timeout 15 --max-time 20 -o "$index" "${url%/}/$name.parts"; then
    rm -rf "$dir"
    return 1
  fi
  local parts=() sizes=()
  while IFS= read -r line || [ -n "$line" ]; do
    line=${line#"${line%%[![:space:]]*}"}
    line=${line%"${line##*[![:space:]]}"}
    [ -n "$line" ] || continue
    part=${line%% *}
    bytes=${line#* }
    bytes=${bytes#"${bytes%%[![:space:]]*}"}
    case "$part" in
      "$name".part-*)
        local suffix=${part#"$name".part-}
        if [ -z "$suffix" ] || [[ ! "$suffix" =~ ^[A-Za-z0-9]+$ ]] || [[ ! "$bytes" =~ ^[0-9]+$ ]]; then
          rm -rf "$dir"
          return 1
        fi
        ;;
      *)
        rm -rf "$dir"
        return 1
        ;;
    esac
    parts+=("$part")
    sizes+=("$bytes")
  done < "$index"
  if [ "${#parts[@]}" -eq 0 ]; then
    rm -rf "$dir"
    return 1
  fi
  pids=()
  for part in "${parts[@]}"; do
    curl -fsS --retry 3 --connect-timeout 15 --max-time 600 -o "$dir/$part" "${url%/}/$part" &
    pids+=("$!")
  done
  for pid in "${pids[@]}"; do
    wait "$pid" || status=1
  done
  if [ "$status" -eq 0 ]; then
    local i
    for i in "${!parts[@]}"; do
      got=$(wc -c < "$dir/${parts[$i]}" | tr -d '[:space:]')
      if [ "$got" != "${sizes[$i]}" ]; then
        status=1
        break
      fi
    done
  fi
  if [ "$status" -eq 0 ]; then
    : > "$out.part"
    for part in "${parts[@]}"; do
      cat "$dir/$part" >> "$out.part" || { status=1; break; }
    done
    if [ "$status" -eq 0 ]; then
      mv "$out.part" "$out" || status=1
    else
      rm -f "$out.part"
    fi
  fi
  rm -rf "$dir"
  return "$status"
}

# Cargo settings for cloud containers only, matching `tools/cloud/setup.sh` so the build pack's
# fingerprints match the worker's builds.
CARGO_SETTINGS='# Written by tools/cloud/setup_codex.sh for cloud containers only.
[profile.dev]
debug = "line-tables-only"

[profile.test]
debug = "line-tables-only"

[profile.test.build-override]
debug = "line-tables-only"'

configure_cargo() {
  local config=$CARGO_HOME/config.toml
  if [ -f "$config" ] && grep -qxF '# Written by tools/cloud/setup_codex.sh for cloud containers only.' "$config"; then
    return 0
  fi
  mkdir -p "$(dirname "$config")" && printf '\n%s\n' "$CARGO_SETTINGS" >> "$config"
}

setup_cargo_alias() {
  local real_cargo_home err resolved
  real_cargo_home=$(cd "$CARGO_HOME" && pwd -P) || die "cannot resolve CARGO_HOME ($CARGO_HOME)"
  if [ "$real_cargo_home" != "$CARGO_ALIAS" ]; then
    if [ -e "$CARGO_ALIAS" ] && [ ! -L "$CARGO_ALIAS" ]; then
      die "$CARGO_ALIAS already exists and is not a symlink; cannot link it to $real_cargo_home"
    fi
    if [ "$(readlink "$CARGO_ALIAS" 2> /dev/null || true)" != "$real_cargo_home" ]; then
      if ! err=$(mkdir -p "$(dirname "$CARGO_ALIAS")" 2>&1 && ln -sfn "$real_cargo_home" "$CARGO_ALIAS" 2>&1); then
        die "cannot link $CARGO_ALIAS to $real_cargo_home: $err"
      fi
    fi
  fi
  resolved=$(cd "$CARGO_ALIAS" 2>&1 && pwd -P) \
    || die "$CARGO_ALIAS does not resolve to $real_cargo_home: $resolved"
  if [ "$resolved" != "$real_cargo_home" ]; then
    die "$CARGO_ALIAS resolves to $resolved instead of $real_cargo_home"
  fi
  if [ ! -w "$CARGO_ALIAS" ]; then
    die "$CARGO_ALIAS is not writable"
  fi
}

fetch_cargo() {
  [ -f "$REPO/engine/Cargo.toml" ] || return 0
  local lock_hash stamp
  if [ -f "$REPO/engine/Cargo.lock" ]; then
    lock_hash=$(sha256sum "$REPO/engine/Cargo.lock" | awk '{ print $1 }')
  else
    lock_hash=$(sha256sum "$REPO/engine/Cargo.toml" | awk '{ print $1 }')
  fi
  stamp="$STATE/.cargo-fetch-$lock_hash"
  [ -f "$stamp" ] && return 0
  log "cargo fetch"
  PATH="$CARGO_HOME/bin:$PATH" cargo fetch --quiet --locked --manifest-path "$REPO/engine/Cargo.toml" \
    || die "cargo fetch failed"
  touch "$stamp"
}

# The release `ignite` is downloaded from the R2 mirror (`ignite-linux-<commit>.tar.zst`) when
# available and compatible with the image's dynamic libraries (`ignite --version`), otherwise built
# from `[repository] release` in `ignite.toml` (falling back to `origin/master`).
fetch_ignite() {
  local commit=$1 store=$2 archive=$WORK/ignite-$1.tar.zst unpack=$WORK/ignite-unpack
  command -v zstd > /dev/null 2>&1 || return 1
  fetch_mirrored "ignite-linux-$commit.tar.zst" "$archive" || return 1
  rm -rf "$unpack" && mkdir -p "$unpack"
  if tar --use-compress-program zstd -xf "$archive" -C "$unpack" ignite 2> /dev/null \
    && "$unpack/ignite" --version > /dev/null 2>&1; then
    mkdir -p "$store" || { rm -rf "$archive" "$unpack"; return 1; }
    mv "$unpack/ignite" "$store/ignite.new" && mv "$store/ignite.new" "$store/ignite" \
      || { rm -rf "$archive" "$unpack"; return 1; }
    rm -rf "$archive" "$unpack"
    log "ignite $commit downloaded from the mirror"
    return 0
  fi
  rm -rf "$archive" "$unpack"
  return 1
}

install_ignite() {
  [ -f "$REPO/ignite/Cargo.toml" ] || die "$REPO has no ignite/Cargo.toml"
  local release base=refs/remotes/origin/master commit store source
  release=$(sed -n 's/^release *= *"\(.*\)"/\1/p' "$REPO/ignite.toml" | head -n 1)
  if [ -n "$release" ] && git -C "$REPO" fetch --quiet --no-tags origin \
    "+$release:refs/remotes/origin/ignite-release" 2> "$WORK/fetch.log"; then
    base=refs/remotes/origin/ignite-release
  else
    log "no release ref fetched; building origin/master"
  fi
  commit=$(git -C "$REPO" rev-parse "$base") || die "no commit at $base in $REPO"
  store=$IGNITE_HOME/bin/$commit
  if [ ! -x "$store/ignite" ] && ! fetch_ignite "$commit" "$store"; then
    log "ignite $commit"
    source=$WORK/ignite-source
    rm -rf "$source" && mkdir -p "$source"
    git -C "$REPO" archive "$commit" ignite rust-toolchain.toml | tar -x -C "$source" \
      || die "cannot export ignite/ at $commit from $REPO"
    (cd "$source" && PATH="$CARGO_HOME/bin:$PATH" cargo build --quiet --release \
      --manifest-path ignite/Cargo.toml -p ignite_cli --target-dir "$STATE/ignite-target") \
      || die "building ignite at $commit failed"
    mkdir -p "$store" || die "cannot create $store"
    cp "$STATE/ignite-target/release/ignite" "$store/ignite.new" \
      && mv "$store/ignite.new" "$store/ignite" || die "cannot store ignite in $store"
    rm -rf "$source" "$STATE/ignite-target"
  fi
  [ "$(readlink "$BIN/ignite" 2> /dev/null)" = "$store/ignite" ] || ln -sfn "$store/ignite" "$BIN/ignite"
}

# A slim image may have runtime libraries but no APT package indexes. Keep the image's sources
# and trusted keyrings and refresh into a writable directory when its indexes cannot download
# the package. Both downloads still go through APT's signed metadata and package hash checks.
download_deb() {
  local destination=$1 package=$2 log_file=$3
  local lists=$STATE/apt/lists cache=$STATE/apt/cache
  local apt=(apt-get -o "Dir::State::lists=$lists" -o "Dir::Cache=$cache")
  if (cd "$destination" && apt-get download "$package") > "$log_file" 2>&1; then
    return 0
  fi
  mkdir -p "$lists/partial" "$cache/archives/partial"
  if (cd "$destination" && "${apt[@]}" download "$package") >> "$log_file" 2>&1; then
    return 0
  fi
  log "refreshing signed APT metadata for $package"
  if ! ("${apt[@]}" update && cd "$destination" && "${apt[@]}" download "$package") \
    >> "$log_file" 2>&1; then
    cat "$log_file" >&2
    return 1
  fi
}

# The client's `alsa-sys` finds the ALSA headers through `pkg-config`. Without root, the image's
# `libasound2-dev` is not installable, so the version of the runtime library the image already
# has is downloaded from the image's own APT sources (`apt-get download` checks the signed
# metadata), extracted into `$ALSA`, and described by a `alsa.pc` whose `prefix` is the extracted
# folder. `PKG_CONFIG_PATH` gets that folder in front and keeps the system's own search path, so
# no other library's lookup changes. The development package's `libasound.so` link is relative
# to the folder it was packed for, so it is pointed at the image's runtime library.
install_alsa() {
  if [ -f "$PKGCONFIG/alsa.pc" ] && [ -e "$ALSA/usr/include/alsa/asoundlib.h" ]; then
    return 0
  fi
  need apt-get dpkg-deb dpkg-query
  local runtime version deb lib
  for runtime in libasound2t64 libasound2; do
    version=$(dpkg-query -W -f='${Version}' "$runtime" 2> /dev/null) && [ -n "$version" ] && break
    version=
  done
  [ -n "$version" ] || die "missing package libasound2 (or libasound2t64) in the image"
  log "libasound2-dev $version"
  rm -rf "$WORK/alsa-debs" "$ALSA" && mkdir -p "$WORK/alsa-debs" "$ALSA"
  download_deb "$WORK/alsa-debs" "libasound2-dev=$version" "$WORK/apt-alsa.log" \
    || die "apt-get download libasound2-dev=$version failed"
  deb=$(ls "$WORK"/alsa-debs/libasound2-dev_*.deb 2> /dev/null | head -n 1)
  [ -n "$deb" ] || die "apt-get download left no libasound2-dev package"
  dpkg-deb -x "$deb" "$ALSA" || die "cannot extract $deb into $ALSA"
  # The runtime library the dev link must reach, in the image's own library folders.
  lib=$(ls /usr/lib/*/libasound.so.2 /usr/lib/libasound.so.2 /lib/*/libasound.so.2 2> /dev/null \
    | head -n 1) || true
  if [ -n "$lib" ]; then
    for link in "$ALSA"/usr/lib/*/libasound.so; do
      [ -L "$link" ] && ln -sf "$lib" "$link"
    done
  fi
  mkdir -p "$PKGCONFIG"
  local source
  source=$(ls "$ALSA"/usr/lib/*/pkgconfig/alsa.pc 2> /dev/null | head -n 1)
  [ -n "$source" ] || die "libasound2-dev $version has no alsa.pc"
  # Rewrite every absolute path the entry has into the extracted folder.
  sed -e "s|^prefix=.*|prefix=$ALSA/usr|" \
    -e "s|^libdir=.*|libdir=$(dirname "$(dirname "$source")")|" \
    -e "s|^includedir=.*|includedir=$ALSA/usr/include|" "$source" > "$PKGCONFIG/alsa.pc.new" \
    && mv "$PKGCONFIG/alsa.pc.new" "$PKGCONFIG/alsa.pc"
  PKG_CONFIG_PATH="$PKGCONFIG${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}" pkg-config --exists alsa \
    || die "pkg-config does not resolve alsa from $PKGCONFIG"
  rm -rf "$WORK/alsa-debs"
}

# Without root, `valgrind` cannot be installed system-wide, so download it from the image's signed
# APT sources, extract it into `$VALGRIND`, record its package version for the count preflight,
# and wrap it with `VALGRIND_LIB` so Callgrind finds its tools.
install_valgrind() {
  if command -v valgrind > /dev/null 2>&1; then
    return 0
  fi
  need apt-get dpkg-deb
  local deb callgrind libdir
  rm -rf "$WORK/valgrind-debs" "$VALGRIND" && mkdir -p "$WORK/valgrind-debs" "$VALGRIND" "$BIN"
  download_deb "$WORK/valgrind-debs" valgrind "$WORK/apt-valgrind.log" \
    || die "apt-get download valgrind failed"
  deb=$(ls "$WORK"/valgrind-debs/valgrind_*.deb 2> /dev/null | head -n 1)
  [ -n "$deb" ] || die "apt-get download left no valgrind package"
  dpkg-deb -x "$deb" "$VALGRIND" || die "cannot extract $deb into $VALGRIND"
  dpkg-deb -f "$deb" Version > "$VALGRIND/version" || die "cannot read version from $deb"
  callgrind=$(ls "$VALGRIND"/usr/*/valgrind/callgrind-* "$VALGRIND"/usr/lib/*/valgrind/callgrind-* 2> /dev/null | head -n 1) || true
  [ -n "$callgrind" ] || die "valgrind package has no callgrind tool binary"
  libdir=$(dirname "$callgrind")
  cat > "$BIN/valgrind.new" <<EOF
#!/bin/sh
export VALGRIND_LIB='$libdir'
exec '$VALGRIND/usr/bin/valgrind' "\$@"
EOF
  chmod +x "$BIN/valgrind.new"
  mv "$BIN/valgrind.new" "$BIN/valgrind"
  rm -rf "$WORK/valgrind-debs"
}

# The pack contains the reference engines and their Maven dependencies. The Java harnesses
# still compile and run on the worker, so they need a JDK and Maven even when the pack is warm.
install_oracle_tools() {
  local candidate archive jdk_arch jdk=
  for candidate in "${JAVA_HOME:-}" "$STATE/jdk" /usr/lib/jvm/java-21-openjdk-*; do
    [ -n "$candidate" ] && [ -x "$candidate/bin/javac" ] || continue
    if "$candidate/bin/javac" -version 2>&1 | grep -Eq '^javac 21([. ]|$)'; then
      jdk=$candidate
      break
    fi
  done
  if [ -z "$jdk" ]; then
    log "Temurin $TEMURIN_VERSION+$TEMURIN_BUILD"
    archive=$WORK/jdk.tar.gz
    jdk_arch=$ARCH
    [ "$jdk_arch" != x86_64 ] || jdk_arch=x64
    fetch "temurin-$ARCH" \
      "adoptium/temurin21-binaries/releases/download/jdk-$TEMURIN_VERSION%2B$TEMURIN_BUILD/OpenJDK21U-jdk_${jdk_arch}_linux_hotspot_${TEMURIN_VERSION}_$TEMURIN_BUILD.tar.gz" \
      https://github.com "$archive"
    mkdir -p "$STATE/jdk"
    tar -xzf "$archive" -C "$STATE/jdk" --strip-components=1 || die "cannot unpack Temurin"
    rm -f "$archive"
    jdk=$STATE/jdk
  fi
  export JAVA_HOME=$jdk
  if ! command -v mvn > /dev/null 2>&1 && [ ! -x "$STATE/maven/bin/mvn" ]; then
    log "Maven $MAVEN_VERSION"
    archive=$WORK/maven.tar.gz
    fetch maven "maven2/org/apache/maven/apache-maven/$MAVEN_VERSION/apache-maven-$MAVEN_VERSION-bin.tar.gz" \
      https://repo.maven.apache.org "$archive"
    mkdir -p "$STATE/maven"
    tar -xzf "$archive" -C "$STATE/maven" --strip-components=1 || die "cannot unpack Maven"
    rm -f "$archive"
  fi
}

# Invoke curl again after an interruption so it starts at the current file size. curl's own
# request retries can rewind to the original starting offset and discard the latest bytes.
download_oracle_archive() {
  local url=$1 archive=$2 deadline=$((SECONDS + 900)) attempts=0 resume=- status=28 http before remaining
  while (( SECONDS < deadline && attempts < 3 )); do
    before=0
    if [ -f "$archive" ]; then before=$(wc -c < "$archive"); fi
    remaining=$((deadline - SECONDS))
    if http=$(curl -fsSL --connect-timeout 15 --max-time "$remaining" --continue-at "$resume" \
      --write-out '%{http_code}' -o "$archive" "$url"); then
      return 0
    else
      status=$?
    fi
    case "$status:$http" in
      18:* | 28:* | 55:* | 56:* | 92:* | 22:408 | 22:429 | 22:5??) ;;
      33:* | 36:*)
        # Older listeners still need a complete download when they ignore the resume request.
        rm -f "$archive"
        resume=0
        ;;
      22:416)
        if [ -s "$archive" ] && zstd -tq "$archive"; then return 0; fi
        rm -f "$archive"
        ;;
      *) return "$status" ;;
    esac
    if [ "$resume" = - ] && [ -f "$archive" ] && [ "$(wc -c < "$archive")" -gt "$before" ]; then
      attempts=0
    else
      attempts=$((attempts + 1))
    fi
  done
  return "$status"
}

ensure_zstd() {
  command -v zstd > /dev/null 2>&1 && return 0
  if command -v apt-get > /dev/null 2>&1; then
    need apt-get dpkg-deb
    mkdir -p "$WORK/zstd"
    download_deb "$WORK/zstd" zstd "$WORK/apt-zstd.log" \
      && (cd "$WORK/zstd" && dpkg-deb -x zstd_*.deb .) \
      || die "zstd is missing and could not be extracted from APT"
    cp "$WORK/zstd/usr/bin/zstd" "$BIN/zstd"
    chmod +x "$BIN/zstd"
    rm -rf "$WORK/zstd"
    return 0
  fi
  die "missing required command(s): zstd"
}

fetch_oracles() {
  local url key cache archive
  url=$(artifacts_url)
  key=$(python3 -I "$REPO/tools/src/vellum_tools/oracle_pack.py" key) || die "cannot compute the oracle pack key"
  cache=$VELLUM_CACHE/oracles
  mkdir -p "$cache"
  [ -f "$cache/.oracles-$key" ] && return 0
  log "oracles $key"
  archive=$WORK/oracles-$key.tar.zst
  if ! fetch_mirrored "oracles-$key.tar.zst" "$archive"; then
    rm -f "$archive"
    [ -n "$url" ] || die "configure [hub.mirror] url or [hub] public_url and project to retrieve the oracle pack"
    if [ ! -s "$archive" ] || [ ! -f "$archive.downloaded" ]; then
      download_oracle_archive "$url/oracles-$key.tar.zst" "$archive" \
        || die "cannot download oracles-$key from the Ignite hub"
      touch "$archive.downloaded"
    fi
  fi
  if ! tar --use-compress-program zstd -xf "$archive" -C "$cache"; then
    rm -f "$archive" "$archive.downloaded"
    die "cannot unpack oracles-$key"
  fi
  touch "$cache/.oracles-$key"
  rm -f "$archive" "$archive.downloaded"
}

# What a worker session sources, so that it finds the same tools and writes only to these
# folders. Written through a temporary file so that a reader never sees half of it.
write_env() {
  local env=$STATE/env.sh
  {
    echo "# Written by tools/cloud/setup_codex.sh."
    echo "export VELLUM_CODEX_HOME='$STATE'"
    echo "export RUSTUP_HOME='$RUSTUP_HOME'"
    echo "export IGNITE_HOME='$IGNITE_HOME'"
    echo "export IGNITE_CLOUD_DIR='$IGNITE_CLOUD_DIR'"
    echo "export VELLUM_CACHE='$VELLUM_CACHE'"
    echo "export UV_CACHE_DIR='$UV_CACHE_DIR'"
    echo "export UV_TOOL_DIR='$UV_TOOL_DIR'"
    echo "export TMPDIR='$TMPDIR'"
    cat <<'EOF'
# Keep Maven's settings path if the worker needs a writable HOME for build packs.
export VELLUM_CODEX_MAVEN_USER_SETTINGS="${VELLUM_CODEX_MAVEN_USER_SETTINGS:-$HOME/.m2/settings.xml}"

# Codex Cloud denies setarch -R, and Gungraun clears TMPDIR before running Callgrind.
export GUNGRAUN_ALLOW_ASLR=yes
case ${GUNGRAUN_ENVS:-} in
  TMPDIR | "TMPDIR "*) ;;
  *) GUNGRAUN_ENVS="TMPDIR${GUNGRAUN_ENVS:+ $GUNGRAUN_ENVS}" ;;
esac
export GUNGRAUN_ENVS

# Ignite unpacks the count target under HOME. The setup phase can write directories that
# are read-only when the worker sources this script, so test the target's parent here.
_vellum_targets="$HOME/targets"
if [ ! -e "$_vellum_targets" ]; then _vellum_targets="$HOME"; fi
if [ ! -d "$_vellum_targets" ] || [ ! -w "$_vellum_targets" ] || [ ! -x "$_vellum_targets" ]; then
  export XDG_CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
  export DOCKER_CONFIG="${DOCKER_CONFIG:-$HOME/.docker}"
  if [ -f "$HOME/.gitconfig" ] && [ ! -e "$VELLUM_CODEX_HOME/home/.gitconfig" ]; then
    ln -s "$HOME/.gitconfig" "$VELLUM_CODEX_HOME/home/.gitconfig" || return 1
  fi
  export HOME="$VELLUM_CODEX_HOME/home"
fi
unset _vellum_targets
EOF
    echo "_vellum_cargo_home='$CARGO_HOME'"
    echo "_vellum_cargo_alias='${CARGO_ALIAS}'"
    cat <<'EOF'
if [ ! -d "$_vellum_cargo_home" ]; then
  echo "env.sh: CARGO_HOME directory does not exist: $_vellum_cargo_home" >&2
  unset _vellum_cargo_home _vellum_cargo_alias
  return 1
fi
_vellum_cargo_real=$(cd "$_vellum_cargo_home" && pwd -P) || {
  unset _vellum_cargo_home _vellum_cargo_alias
  return 1
}
if [ "$_vellum_cargo_real" != "$_vellum_cargo_alias" ]; then
  if [ -e "$_vellum_cargo_alias" ] && [ ! -L "$_vellum_cargo_alias" ]; then
    echo "env.sh: $_vellum_cargo_alias already exists and is not a symlink; cannot link it to $_vellum_cargo_real" >&2
    unset _vellum_cargo_home _vellum_cargo_alias _vellum_cargo_real
    return 1
  fi
  if [ "$(cd "$_vellum_cargo_alias" 2> /dev/null && pwd -P)" != "$_vellum_cargo_real" ]; then
    if ! _vellum_cargo_err=$(mkdir -p "$(dirname "$_vellum_cargo_alias")" 2>&1 && ln -sfn "$_vellum_cargo_real" "$_vellum_cargo_alias" 2>&1); then
      echo "env.sh: cannot link $_vellum_cargo_alias to $_vellum_cargo_real: $_vellum_cargo_err" >&2
      unset _vellum_cargo_home _vellum_cargo_alias _vellum_cargo_real _vellum_cargo_err
      return 1
    fi
    unset _vellum_cargo_err
  fi
fi
_vellum_cargo_resolved=$(cd "$_vellum_cargo_alias" 2>&1 && pwd -P) || {
  echo "env.sh: $_vellum_cargo_alias does not resolve to $_vellum_cargo_real: $_vellum_cargo_resolved" >&2
  unset _vellum_cargo_home _vellum_cargo_alias _vellum_cargo_real _vellum_cargo_resolved
  return 1
}
if [ "$_vellum_cargo_resolved" != "$_vellum_cargo_real" ]; then
  echo "env.sh: $_vellum_cargo_alias resolves to $_vellum_cargo_resolved instead of $_vellum_cargo_real" >&2
  unset _vellum_cargo_home _vellum_cargo_alias _vellum_cargo_real _vellum_cargo_resolved
  return 1
fi
if [ ! -w "$_vellum_cargo_alias" ]; then
  echo "env.sh: $_vellum_cargo_alias is not writable" >&2
  unset _vellum_cargo_home _vellum_cargo_alias _vellum_cargo_real _vellum_cargo_resolved
  return 1
fi
export CARGO_HOME="$_vellum_cargo_alias"
unset _vellum_cargo_home _vellum_cargo_alias _vellum_cargo_real _vellum_cargo_resolved
EOF
    if [ -n "${JAVA_HOME:-}" ]; then
      echo "export JAVA_HOME='$JAVA_HOME'"
      cat <<'EOF'
case " ${JDK_JAVA_OPTIONS:-} " in
  *" -Djava.io.tmpdir="*) ;;
  *) export JDK_JAVA_OPTIONS="${JDK_JAVA_OPTIONS:+$JDK_JAVA_OPTIONS }-Djava.io.tmpdir=\"$TMPDIR\"" ;;
esac
EOF
    fi
    # Maven reads the current proxy at invocation, so env.sh never stores its credentials.
    echo 'export VELLUM_CODEX_MAVEN_TRUST_STORE=${VELLUM_CODEX_MAVEN_TRUST_STORE:-/etc/ssl/certs/java/cacerts}'
    echo "export PATH='$BIN/nextest-reaper':'$BIN':'$CARGO_HOME/bin':'$STATE/maven/bin':\"\$PATH\""
    echo 'export CARGO_PROFILE_DEV_DEBUG=${CARGO_PROFILE_DEV_DEBUG:-line-tables-only}'
    echo 'export CARGO_PROFILE_TEST_DEBUG=${CARGO_PROFILE_TEST_DEBUG:-line-tables-only}'
    echo 'export CARGO_PROFILE_TEST_BUILD_OVERRIDE_DEBUG=${CARGO_PROFILE_TEST_BUILD_OVERRIDE_DEBUG:-line-tables-only}'
    echo "export PKG_CONFIG_PATH='$PKGCONFIG'\"\${PKG_CONFIG_PATH:+:\$PKG_CONFIG_PATH}\""
  } > "$env.new"
  if cmp -s "$env.new" "$env"; then rm -f "$env.new"; else mv "$env.new" "$env"; fi
}

install_toolchain
configure_cargo
setup_cargo_alias
fetch_cargo
install_just
install_uv
install_nextest
install_nextest_reaper
export PATH="$BIN:$PATH"
# Only Debian-family images have `apt-get`; the image's other packages are its own concern.
if command -v apt-get > /dev/null 2>&1; then
  install_alsa
  install_valgrind
fi
ensure_zstd
if [ -f "$REPO/tools/src/vellum_tools/oracle_pack.py" ]; then
  need python3
  install_oracle_tools
  fetch_oracles
fi
# The archive can take minutes to download. Fetch and build the release after it is ready, so
# a release that moved during provisioning does not make the first claim build Ignite again.
install_ignite
write_env
# A worker can still run its other checks when its image cannot share the count calibration.
if [ -f "$REPO/tools/src/vellum_tools/cloud_count_setup.py" ]; then
  (
    . "$STATE/env.sh"
    cd "$REPO"
    PYTHONPATH="$REPO/tools/src" python3 -B -m vellum_tools.cloud_count_setup
  ) || log "count preflight incomplete; the worker setup is available"
fi
log "done; source $STATE/env.sh in the worker session"

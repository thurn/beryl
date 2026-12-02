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
# The engine's dependency `openssl-sys` needs the OpenSSL headers and `pkg-config`.
install_packages() {
  command -v apt-get > /dev/null 2>&1 || return 0
  DEBIAN_FRONTEND=noninteractive timeout 90 apt-get install -y -qq pkg-config libssl-dev > /dev/null 2>&1 \
    || { timeout 60 apt-get update -qq > /dev/null 2>&1 \
      && DEBIAN_FRONTEND=noninteractive timeout 90 apt-get install -y -qq pkg-config libssl-dev > /dev/null 2>&1; }
}
# `ignite` is built from `origin/master`, never from the branch the session checked out.
build_ignite() {
  [ -f "$REPO/ignite/Cargo.toml" ] || return 0
  local tree
  tree=$(mktemp -d)/master
  git -C "$REPO" worktree add --detach "$tree" origin/master > /dev/null 2>&1 || return 1
  # Skips quietly while `ignite` does not yet build on Linux.
  if timeout "$(( $(left) - 60 ))" cargo build --release --manifest-path "$tree/ignite/Cargo.toml" \
    -p ignite --target-dir "$tree/ignite/target" > /dev/null 2>&1; then
    ln -sf "$tree/ignite/target/release/ignite" "$BIN/ignite"
  else
    log "ignite does not build here yet; skipped"
  fi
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
step "engine tests build" build_engine
log "done in $(( $(date +%s) - START )) seconds"
exit 0

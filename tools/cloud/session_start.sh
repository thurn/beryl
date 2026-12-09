#!/usr/bin/env bash
# The SessionStart hook in `.claude/settings.json`. In a cloud container (`CLAUDE_CODE_REMOTE`
# is `true`) it runs `tools/cloud/setup.sh` again when the snapshot was not built by the script
# in this checkout, or when one of its steps failed or was skipped; anywhere else it does
# nothing.
#
# The environment rebuilds its snapshot only when its own setup script changes or after about
# seven days, not when `setup.sh` changes in the repository. A snapshot built by an older
# `setup.sh` can lack `ignite` and the packages the checks need: the first cloud trial found no
# `ignite` on PATH and no setup record. `setup.sh` writes the SHA-256 of itself into its record,
# so a record that is missing or names another hash means the snapshot is stale.
#
# What it prints is added to the session's context, so it prints one line: the record's steps,
# each with its outcome and seconds, and whether setup ran again. It prints that line even when
# the snapshot's record is current, because a cloud trial's results (such as how long the `oracles`
# step took to download) are read from the session's transcript, and a session that ran no setup
# printed nothing. It always exits 0, so that a failed setup never stops the session; the record
# says what failed.
set -u -o pipefail

[ "${CLAUDE_CODE_REMOTE:-}" = "true" ] || exit 0
cargo_alias=/workspace/scratch/ignite-cloud-cargo-home
cargo_home=${CARGO_HOME:-$HOME/.cargo}
mkdir -p "$cargo_home" || {
  echo "session_start: cannot create CARGO_HOME ($cargo_home)" >&2
  exit 1
}
cargo_home=$(cd "$cargo_home" && pwd -P) || {
  echo "session_start: cannot resolve CARGO_HOME ($cargo_home)" >&2
  exit 1
}
if [ "$cargo_home" != "$cargo_alias" ]; then
  if [ -e "$cargo_alias" ] && [ ! -L "$cargo_alias" ]; then
    echo "session_start: $cargo_alias already exists and is not a symlink; cannot link it to $cargo_home" >&2
    exit 1
  fi
  if [ "$(cd "$cargo_alias" 2>/dev/null && pwd -P)" != "$cargo_home" ]; then
    mkdir -p "$(dirname "$cargo_alias")" || {
      echo "session_start: cannot create parent directory $(dirname "$cargo_alias") for $cargo_alias" >&2
      exit 1
    }
    temp=$(mktemp -d "$(dirname "$cargo_alias")/ignite-cloud-cargo-home.XXXXXX") || {
      echo "session_start: cannot create temporary directory in $(dirname "$cargo_alias") for $cargo_alias" >&2
      exit 1
    }
    if ! err=$(ln -s "$cargo_home" "$temp/link" 2>&1 && mv -Tf "$temp/link" "$cargo_alias" 2>&1); then
      rmdir "$temp" 2>/dev/null || true
      echo "session_start: cannot link $cargo_alias to $cargo_home: $err" >&2
      exit 1
    fi
    rmdir "$temp"
  fi
fi
resolved=$(cd "$cargo_alias" 2>&1 && pwd -P) || {
  echo "session_start: $cargo_alias does not resolve to $cargo_home: $resolved" >&2
  exit 1
}
if [ "$resolved" != "$cargo_home" ]; then
  echo "session_start: $cargo_alias resolves to $resolved instead of $cargo_home" >&2
  exit 1
fi
if [ ! -w "$cargo_alias" ]; then
  echo "session_start: $cargo_alias is not writable" >&2
  exit 1
fi
if [ -n "${CLAUDE_ENV_FILE:-}" ]; then
  grep -qxF "export CARGO_HOME=$cargo_alias" "$CLAUDE_ENV_FILE" 2>/dev/null || \
    echo "export CARGO_HOME=$cargo_alias" >> "$CLAUDE_ENV_FILE"
fi
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
script="$here/setup.sh"
record=${SETUP_RECORD:-/var/lib/vellum/setup.json}
[ -f "$script" ] || exit 0

# The snapshot's `tools/.venv` holds an editable install of the tools package as it was named
# when the snapshot was taken. After the package was renamed, the venv's Python could not
# import it, and the first `uv run ... python -m <package>` (the cloud preflight's listing of a
# calibrated family) failed before anything synced the venv again. So when the venv cannot
# import the package that `tools/pyproject.toml` names, sync it here, bounded like the steps of
# `setup.sh`, and say so on the hook's one line. The bound is 90 s because a stale snapshot
# also runs `setup.sh` with a 300 s budget below, and the hook's timeout is 420 s.
venv_note=""
tools=$(dirname "$here")
package=$(sed -n 's/^name = "\(.*\)"$/\1/p' "$tools/pyproject.toml" 2> /dev/null | head -n 1 | tr '-' '_')
if [ -n "$package" ] && command -v uv > /dev/null 2>&1 \
  && ! "$tools/.venv/bin/python" -c "import $package" > /dev/null 2>&1; then
  if timeout 90 uv sync --quiet --project "$tools" > /tmp/vellum-session-uv-sync.log 2>&1; then
    venv_note=" tools/.venv could not import $package, so uv sync rebuilt it."
  else
    venv_note=" tools/.venv could not import $package, and uv sync failed"
    venv_note="$venv_note (log /tmp/vellum-session-uv-sync.log)."
  fi
fi

want=$(sha256sum "$script" | cut -d ' ' -f 1)
have=$(sed -n 's/.*"script":"\([0-9a-f]*\)".*/\1/p' "$record" 2> /dev/null)
# A step that failed or was skipped for lack of budget left its tool missing, as the `ignite`
# build did when it needed a few seconds more than the snapshot's budget. Each step skips work
# already done, so running the script again costs only what is left.
unfinished=$(grep -cE '"outcome":"(failed|skipped)"' "$record" 2> /dev/null || true)
steps() { sed -n 's/.*"steps":\(.*\)}$/\1/p' "$record" 2> /dev/null; }
if [ "$want" = "$have" ] && [ "${unfinished:-0}" -eq 0 ]; then
  echo "The container's setup snapshot is current, so tools/cloud/setup.sh did not run again" \
    "(record $record): $(steps)$venv_note"
  exit 0
fi

# The hook's timeout in `.claude/settings.json` is 420 s. The session waits for the hook before
# its first message, so `SETUP_SESSION_START=1` tells `setup.sh` to skip `build_ignite`'s ~200 s
# source build when `ignite` is already on `PATH` (leaving updates to `ignite start`) and to skip
# `install_gungraun`'s `cargo install` fallback (leaving it to `bench.provision_script` on demand).
# When `ignite` is missing, a build from nothing takes about 200 s on a container's 4 cores, so
# the budget is 300 s.
log=/tmp/vellum-session-setup.log
SETUP_SESSION_START=1 SETUP_BUDGET_SECONDS=${SETUP_BUDGET_SECONDS:-300} bash "$script" > "$log" 2>&1
echo "The container's setup snapshot was stale or unfinished, so tools/cloud/setup.sh ran at" \
  "session start" \
  "(log $log, record $record): $(steps)$venv_note"
exit 0

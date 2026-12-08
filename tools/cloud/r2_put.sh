#!/usr/bin/env bash
# Usage: r2_put.sh <file> <name>
#
# The hub's mirror command (`[hub.mirror] command` in `ignite.toml`). It copies one build
# artifact to the R2 bucket that `[hub.mirror] url` serves publicly. Wrangler limits one object
# to about 300 MB, so the file is stored as parts `<name>.part-00`, `<name>.part-01`, ... of
# 256 MiB, in parallel, and then an index object `<name>.parts` with one line per part,
# `<part object name> <bytes>`. The index is written last and only when every part succeeded, so
# a reader that finds the index finds every part. A reader downloads the parts in parallel and
# concatenates them in order (`fetch_oracles` in `tools/cloud/setup.sh`).
# The bucket's lifecycle rules (`tools/cloud/r2_lifecycle.json`) delete old copies.
set -u -o pipefail

BUCKET=beryl-build-cache

[ "$#" -eq 2 ] || { echo "usage: r2_put.sh <file> <name>" >&2; exit 2; }
file=$1
name=$2

# The hub's service may not have Homebrew on its PATH.
npx=$(command -v npx || true)
[ -n "$npx" ] || { [ -x /opt/homebrew/bin/npx ] && npx=/opt/homebrew/bin/npx; }
[ -n "$npx" ] || { echo "r2_put.sh: npx not found" >&2; exit 1; }
# `npx` is a script that runs `node`, which sits beside it.
PATH="$(dirname "$npx"):$PATH"

work=$(mktemp -d) || exit 1
trap 'rm -rf "$work"' EXIT

split -b 256m -d -a 2 "$file" "$work/$name.part-" || exit 1

put() {
  "$npx" --yes wrangler r2 object put "$BUCKET/$1" --file "$2" --remote
}

pids=()
for part in "$work/$name.part-"*; do
  put "$(basename "$part")" "$part" &
  pids+=("$!")
done
failed=0
for pid in "${pids[@]}"; do
  wait "$pid" || failed=1
done
[ "$failed" -eq 0 ] || { echo "r2_put.sh: a part of $name failed to upload" >&2; exit 1; }

index="$work/$name.parts"
for part in "$work/$name.part-"*; do
  printf '%s %s\n' "$(basename "$part")" "$(wc -c < "$part" | tr -d ' ')"
done > "$index"
put "$name.parts" "$index"

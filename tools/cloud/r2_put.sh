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
# The recent target-pack index is published after the pack's part list is publicly readable.
# The bucket's lifecycle rules (`tools/cloud/r2_lifecycle.json`) delete old copies.
set -u -o pipefail

BUCKET=beryl-build-cache
# This is the public address in `[hub.mirror] url`.
MIRROR_URL=https://pub-a45aa68addc943848715f4b056649564.r2.dev
RECENT=cloud-target-recent-v1.txt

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
  local key=$1 source=$2
  shift 2
  "$npx" --yes wrangler r2 object put "$BUCKET/$key" --file "$source" --remote "$@"
}

mirror_status() {
  curl --silent --show-error --max-time 30 --header 'Cache-Control: no-cache' \
    --output "$2" --write-out '%{http_code}' "$MIRROR_URL/$1"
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
put "$name.parts" "$index" || exit $?

[[ "$name" =~ ^cloud-target-([0-9a-f]{40})\.tar\.zst$ ]] || exit 0
commit=${BASH_REMATCH[1]}
status=$(mirror_status "$name.parts" "$work/public.parts") || exit 1
if [ "$status" != 200 ] || ! cmp -s "$index" "$work/public.parts"; then
  echo "r2_put.sh: could not verify $name.parts on the public mirror" >&2
  exit 1
fi

# The hub runs mirror commands serially. Preserve the previous list if its read fails
# so the hub can retry without dropping earlier packs.
previous="$work/previous"
status=$(mirror_status "$RECENT" "$previous") || exit 1
case "$status" in
  200) ;;
  404) : > "$previous" || exit 1 ;;
  *)
    echo "r2_put.sh: could not read $RECENT from the public mirror (HTTP $status)" >&2
    exit 1
    ;;
esac

LC_ALL=C awk -v commit="$commit" '
  BEGIN { print commit; seen[commit] = 1; count = 1 }
  length($0) == 40 && /^[0-9a-f]+$/ && !seen[$0]++ {
    print
    if (++count == 16) exit
  }
' "$previous" > "$work/$RECENT" || exit 1
put "$RECENT" "$work/$RECENT" --content-type text/plain --cache-control no-cache

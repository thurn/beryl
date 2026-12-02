"""The git merge driver for `data/client/levels.json`, which merges its recorded counts.

The file records exact counts of the client's largest crates: the source lines each crate
over the cap may have (`cap_allowances`), and how many web citations, profile words and
protocol literals each crate or file holds. `just client levels --update` lowers a count as
soon as the source shrinks, and the `client-source` checks fail when a count is above or
below what they measure, so every change to `game_hud`, `game_play`, `game_table` or
`app_client` edits one of these lines. Two such changes in flight edit the same line and
git's text merge stops on a conflict.

Seen on 2026-12-01: two finished tickets, one a phone bug fix and one a new chooser, spent
14 and 19 hours landing on a slow machine. Their landings stopped seven times on the counts
in this file: six rebase conflicts, two of them at the end of gates that had run for 1.5
and 4.3 hours, and one count that a clean rebase left stale. Each time the worker
regenerated the counts and gated again.

A clean three-way merge of source files applies each side's hunks to the base, so a count
of lines, or of matches within lines, in the merged source is the base count plus both
sides' changes. This driver merges the three versions as JSON: a value only one side
changed takes that side's value, and a count both sides changed becomes ours + theirs -
base. A `reason` both sides changed keeps ours, followed by each sentence theirs added that
neither the base nor ours has: each sentence says why one change needed the room, so both
changes' sentences belong in it. A cap allowance whose merged count is at or under
`cap_lines` is removed, as `--update` would. Anything else both sides changed differently is a conflict, which falls back to
git's text merge with conflict markers.

The result is a prediction, not a measurement. If the source merge did not add up (both
sides made the same edit, say), the `client-source` checks find the wrong count: `ignite
land` runs them on the replayed commit whenever this file changed on both sides
(`recheck_on_overlap` in ignite.toml), so a wrong merge stops the landing as the conflict
did, and never reaches `staging`.

Git runs it from the worktree's top folder as `python3 <this file> %O %A %B %P`
(`beryl_tools.merge_drivers.install`, which `by` runs before every command, sets that up
in the repository's config, and .gitattributes names the driver). It writes the result
into the `%A` file and exits 0, or 1 on a conflict. Standard library only: git runs this
file alone, not through `by`'s environment.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

# The driver's name in .gitattributes and the repository's config.
NAME = "client-levels"
# This file, from the worktree's top folder, where git runs merge drivers.
SCRIPT = "tools/src/beryl_tools/client/levels_merge.py"
# The sections that map a crate or a file to a count, where a missing key counts zero.
COUNTS = ("web_citations", "profile_words", "protocol_literals")
ALLOWANCES = "cap_allowances"
# Where a `reason` splits into sentences: after a full stop, question or exclamation mark.
SENTENCE_END: re.Pattern[str] = re.compile(r"(?<=[.!?])\s+")


class Conflict(Exception):
    """Both sides changed one value in ways the driver cannot combine."""


class Missing:
    """A key one version of the file does not have."""


MISSING = Missing()


def merge(base: str, ours: str, theirs: str) -> str:
    """The merged text of the file from its three versions' texts, written as
    `just client levels --update` writes it. Raises `Conflict` when both sides changed one
    value in ways that do not combine, and `ValueError` when a version is not a JSON object.
    """
    old, mine, other = (json.loads(text) for text in (base, ours, theirs))
    if not all(isinstance(value, dict) for value in (old, mine, other)):
        raise ValueError("not a JSON object")
    merged = join_objects((), old, mine, other)
    cap = merged.get("cap_lines")
    allowances = merged.get(ALLOWANCES)
    if isinstance(cap, int) and isinstance(allowances, dict):
        for name, allowance in list(allowances.items()):
            lines = allowance.get("lines") if isinstance(allowance, dict) else None
            if isinstance(lines, int) and lines <= cap:
                del allowances[name]
    return json.dumps(merged, indent=2) + "\n"


def join(path: tuple[str, ...], base: object, ours: object, theirs: object) -> object:
    """The merge of one value whose three versions are `base`, `ours` and `theirs`, any of
    which may be `MISSING`. `path` names the value's keys from the top of the file."""
    if ours == theirs:
        return ours
    if ours == base:
        return theirs
    if theirs == base:
        return ours
    where = ".".join(path)
    counted = len(path) == 2 and path[0] in COUNTS
    if counted or (path[:1] == (ALLOWANCES,) and path[2:] == ("lines",)):
        counts = [0 if counted and v is MISSING else v for v in (base, ours, theirs)]
        old, mine, other = counts
        if type(old) is int and type(mine) is int and type(other) is int:
            return mine + other - old
    if path[:1] == (ALLOWANCES,) and path[2:] == ("reason",):
        return sentences(where, base, ours, theirs)
    if isinstance(base, dict) and isinstance(ours, dict) and isinstance(theirs, dict):
        return join_objects(path, base, ours, theirs)
    raise Conflict(where or "the whole file")


def join_objects(
    path: tuple[str, ...],
    base: dict[str, object],
    ours: dict[str, object],
    theirs: dict[str, object],
) -> dict[str, object]:
    """Merges three JSON objects key by key, in ours' key order with theirs' new keys after.
    A count that merges to zero with one side lacking its key is left out."""
    counts = len(path) == 1 and path[0] in COUNTS
    merged: dict[str, object] = {}
    for key in [*ours, *(k for k in theirs if k not in ours)]:
        value = join(
            (*path, key),
            base.get(key, MISSING),
            ours.get(key, MISSING),
            theirs.get(key, MISSING),
        )
        dropped = counts and value == 0 and (key not in ours or key not in theirs)
        if value is not MISSING and not dropped:
            merged[key] = value
    return merged


def sentences(where: str, base: object, ours: object, theirs: object) -> str:
    """Ours, followed by each sentence of theirs that is in neither the base nor ours. A
    `base` that is `MISSING` has no sentences."""
    if base is MISSING:
        base = ""
    texts = (base, ours, theirs)
    if not all(isinstance(text, str) for text in texts):
        raise Conflict(where)
    old, mine, other = (SENTENCE_END.split(str(text).strip()) for text in texts)
    added = [s for s in other if s and s not in old and s not in mine]
    return " ".join([str(ours).strip(), *added])


def main(argv: list[str]) -> int:
    """Git's call: `%O %A %B [%P]`. Writes the merge into the `%A` file and returns 0, or on a
    conflict leaves git's text merge with conflict markers there and returns 1."""
    base, ours, theirs = (Path(a) for a in argv[:3])
    shown = argv[3] if len(argv) > 3 else "levels.json"
    try:
        merged = merge(*(p.read_text(encoding="utf-8") for p in (base, ours, theirs)))
    except Conflict as conflict:
        print(f"{NAME}: both sides changed {conflict} in {shown}", file=sys.stderr)
    except ValueError as error:
        print(
            f"{NAME}: {shown} is not a JSON object on one side: {error}",
            file=sys.stderr,
        )
    else:
        ours.write_text(merged, encoding="utf-8", newline="\n")
        return 0
    labels = [
        "-L",
        f"{shown} (ours)",
        "-L",
        f"{shown} (base)",
        "-L",
        f"{shown} (theirs)",
    ]
    subprocess.run(
        ["git", "merge-file", *labels, str(ours), str(base), str(theirs)], check=False
    )
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

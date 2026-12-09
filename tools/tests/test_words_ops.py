"""The words-ops source check: the client's game and screen crates sort names and change the
case of text only through the formatter (`Words::compare`, `lower` and `upper` in
`engine/crates/vellum_words`), so that a player reading another language gets that language's
order and case. A direct `to_lowercase`, `to_uppercase` or `.cmp(` on a name fails the check
unless `data/words-ops-allowlist.json` lists its file, and that file's counts may only go down.
The allowlist holds uses no player reads, such as lookup tables kept in byte order and the
names of faults."""

from __future__ import annotations

import json
import re
from pathlib import Path

ROOT: Path = Path(__file__).resolve().parents[2]
ALLOWLIST: Path = ROOT / "data" / "words-ops-allowlist.json"

# A case change, or an ordering comparison on a line that names a name.
CASE: re.Pattern[str] = re.compile(r"\bto_(lower|upper)case\b")
CMP: re.Pattern[str] = re.compile(r"\.cmp\(")
NAME: re.Pattern[str] = re.compile(r"name", re.IGNORECASE)


def crate_sources(root: Path) -> list[Path]:
    """The Rust sources of the client crates the check covers: every `game_*` crate and
    `app_screens`, under their `src` folders."""
    crates = root / "client" / "crates"
    dirs = sorted(crates.glob("game_*")) + [crates / "app_screens"]
    return sorted(path for crate in dirs for path in (crate / "src").rglob("*.rs"))


def uses(text: str) -> int:
    """How many lines of `text`, outside comments, change case or compare names."""
    count = 0
    for line in text.splitlines():
        code = line.split("//", 1)[0]
        if CASE.search(code) or (CMP.search(code) and NAME.search(code)):
            count += 1
    return count


def scan(root: Path) -> dict[str, int]:
    """Each covered file with at least one use, by its repository-relative path."""
    found: dict[str, int] = {}
    for path in crate_sources(root):
        count = uses(path.read_text(encoding="utf-8"))
        if count:
            found[path.relative_to(root).as_posix()] = count
    return found


def problems(found: dict[str, int], allowed: dict[str, int]) -> list[str]:
    """What is wrong with `found` against the allowlist's `allowed` counts."""
    out = []
    for path, count in sorted(found.items()):
        limit = allowed.get(path)
        if limit is None:
            out.append(
                f"{path}: {count} case changes or name comparisons, not on the allowlist; "
                "use `Words::lower`, `upper` or `compare`"
            )
        elif count > limit:
            out.append(
                f"{path}: {count} case changes or name comparisons, up from {limit}; "
                "use `Words::lower`, `upper` or `compare`"
            )
        elif count < limit:
            out.append(
                f"{path}: {count}, below the allowlist's {limit}; lower it to {count}"
            )
    for path in sorted(set(allowed) - set(found)):
        out.append(f"{path}: 0 uses; remove the entry from the allowlist")
    return out


def test_lines_that_change_case_or_compare_names_count() -> None:
    text = (
        "let a = name.to_lowercase();\n"
        "// name.to_uppercase() in a comment\n"
        "visible.sort_by(|a, b| a.name.cmp(&b.name));\n"
        "let b = left.band.cmp(&right.band);\n"
        "let c = s.to_uppercase(); // and a comment\n"
    )
    assert uses(text) == 3


def test_the_allowlist_may_only_shrink() -> None:
    assert problems({"a.rs": 2}, {"a.rs": 2}) == []
    assert "up from 1" in problems({"a.rs": 2}, {"a.rs": 1})[0]
    assert "not on the allowlist" in problems({"b.rs": 1}, {})[0]
    assert "lower it to 1" in problems({"a.rs": 1}, {"a.rs": 2})[0]
    assert "remove the entry" in problems({}, {"a.rs": 1})[0]


def test_client_case_and_sorting_go_through_the_formatter() -> None:
    allowed = json.loads(ALLOWLIST.read_text(encoding="utf-8"))["files"]
    assert problems(scan(ROOT), allowed) == []

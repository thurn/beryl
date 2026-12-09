"""Source rule: client code takes text sizes from the design tokens, not from `TypeStyle` literals."""

from __future__ import annotations

import json
import re
from pathlib import Path

from .purity import non_test_lines

ALLOWLIST = "data/client/type-style-literals.json"
TOKENS = "data/design-tokens.json"
# `TypeStyle {` that builds a value, not `struct TypeStyle {`, `-> TypeStyle {` or `impl .. for TypeStyle {`.
LITERAL: re.Pattern[str] = re.compile(r"(?<!struct )(?<!-> )(?<!for )\bTypeStyle\s*\{")
# `..base` at the start of the literal's body or after a comma: a struct update from another style.
SPREAD: re.Pattern[str] = re.compile(r"(?:^|[,{])\s*\.\.[A-Za-z_(]")


def literals(path: Path) -> list[tuple[int, bool]]:
    """Each `TypeStyle { .. }` literal outside tests in `path`: its line, and whether it
    starts from another style with `..base`."""
    lines = non_test_lines(path)
    text = "\n".join(code for _, code, _ in lines)
    numbers = [number for number, _, _ in lines]
    found: list[tuple[int, bool]] = []
    for match in LITERAL.finditer(text):
        depth, end = 1, match.end()
        while end < len(text) and depth:
            depth += {"{": 1, "}": -1}.get(text[end], 0)
            end += 1
        body = text[match.end() : end - 1]
        line = numbers[text.count("\n", 0, match.start())]
        found.append((line, SPREAD.search(body) is not None))
    return found


def type_style_literals(root: Path) -> list[str]:
    """Find `TypeStyle` literals that name every field, outside `kit_base` and the allowlist."""
    allowed = json.loads((root / ALLOWLIST).read_text())["files"]
    found: list[str] = []
    seen: dict[str, int] = {}
    for path in sorted((root / "client/crates").glob("*/src/**/*.rs")):
        rel = path.relative_to(root).as_posix()
        if rel.startswith("client/crates/kit_base/"):
            continue
        bare = [line for line, spread in literals(path) if not spread]
        if rel in allowed:
            seen[rel] = len(bare)
            continue
        for line in bare:
            found.append(
                f"{rel}:{line}: a `TypeStyle` literal names every field; add a type style to "
                f"{TOKENS} under `flat.type_style` and use it, or start the literal from one "
                "(`TypeStyle { size, ..type_style::NAME }`) where a size comes from data"
            )
    for rel, entry in allowed.items():
        if not entry.get("reason"):
            found.append(f"{ALLOWLIST}: `{rel}` has no `reason`")
        if seen.get(rel) != entry["count"]:
            found.append(
                f"{ALLOWLIST}: `{rel}` lists {entry['count']} literals but holds "
                f"{seen.get(rel, 0)}; correct the count, and drop the entry at zero"
            )
    return found

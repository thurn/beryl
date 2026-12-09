"""The literals check: player-visible text is a message id, not a string built in place.

Counts, per file, the constructions of `Msg::Literal` and `Msg::literal(`, `format!` calls
passed straight to `.name(`, `label(`, `tip_label(`, `button(`, `step_banner(`, or `text(`,
and non-empty wording string literals passed to `label(`, `tip_label(`, `button(`,
`step_banner(`, or `text(`, outside tests, build scripts, and comments, in the crates that
produce text for a player. `data/literals-allowlist.json` maps each file still allowed to
construct some to its count and the reason: `{"comment": "...", "files": {"path":
{"count": 2, "reason": "..."}}}`. The reason says why the text is data (a card name, a
player's name), which is the only text that stays a literal. A count may only go down: the
check fails when a file has more than its entry, or has none, and when it has fewer, which
asks the author to lower the entry (`--shrink` does it).
"""

from __future__ import annotations

import json
import re
import sys
from typing import Any
from pathlib import Path

from . import card_names, paths

ALLOWLIST: Path = paths.REPO / "data" / "literals-allowlist.json"

SCOPE: tuple[str, ...] = (
    "engine/crates/vellum_session",
    "engine/crates/vellum_table",
    "engine/crates/vellum_table_session",
    "engine/crates/vellum_protocol",
    "client/crates/game_hud",
    "client/crates/game_manual",
    "client/crates/app_screens",
    "client/crates/app_client",
    "client/crates/game_table",
)
SKIPPED_DIRECTORIES = {"tests", "target"}

# `Msg::Literal(..)` as a value or a pattern is not told apart from a construction: a match
# arm on it is rare outside the formatter, which is not in scope.
LITERAL: re.Pattern[str] = re.compile(r"\bMsg::Literal\b|\bMsg::literal\s*\(")
# A `format!` that is the argument of a call that puts text on screen.
FORMATTED_LABEL: re.Pattern[str] = re.compile(
    r"(?:\.name|\b(?:label|tip_label|button|step_banner|text))\s*\(\s*&?\s*format!\s*\("
)
# A call that puts a plain string literal on screen.
PLAIN_LABEL: re.Pattern[str] = re.compile(
    r"\b(?:label|tip_label|button|step_banner|text)\s*\("
)
_OPT_AMP_WS: re.Pattern[str] = re.compile(r"\s*(?:&\s*)?")
RAW_STRING_START: re.Pattern[str] = re.compile(r'r(#*)"')
_RUST_ESCAPE: re.Pattern[str] = re.compile(
    r"\\(?:u\{([0-9a-fA-F]+)\}|x([0-9a-fA-F]{2})|\n[ \t]*|([nrt0\\'\"])|.)"
)
_SIMPLE_ESCAPES = {
    "n": "\n",
    "r": "\r",
    "t": "\t",
    "0": "\0",
    "\\": "\\",
    "'": "'",
    '"': '"',
}


def exempt(rel: str) -> bool:
    parts = rel.split("/")
    is_build_script = parts[-1] == "build.rs" and "src" not in parts
    return (
        parts[-1] == "tests.rs"
        or is_build_script
        or bool(SKIPPED_DIRECTORIES.intersection(parts[:-1]))
    )


def _unescape_rust_string(raw: str) -> str:
    """Decode Rust escape sequences so glyph-only escapes like `\\u{e907}` are not read as letters."""

    def replace(match: re.Match[str]) -> str:
        if match.group(1) is not None:
            return chr(int(match.group(1), 16))
        if match.group(2) is not None:
            return chr(int(match.group(2), 16))
        if match.group(3) is not None:
            return _SIMPLE_ESCAPES[match.group(3)]
        return ""

    return _RUST_ESCAPE.sub(replace, raw)


def _extract_string_literal(source: str, pos: int) -> tuple[str, bool] | None:
    """Return `(content, is_raw)` if `source[pos:]` starts with a Rust string literal."""
    if source.startswith('"', pos):
        i = pos + 1
        n = len(source)
        while i < n and source[i] != '"':
            i += 2 if source[i] == "\\" else 1
        return (source[pos + 1 : i], False) if i < n else None
    if m := RAW_STRING_START.match(source, pos):
        close = '"' + m.group(1)
        end = source.find(close, m.end())
        return (source[m.end() : end], True) if end >= 0 else None
    return None


def _count_plain_labels(live_code: str, live_skeleton: str) -> int:
    """Count non-empty wording string literals passed directly to UI label helpers."""
    total = 0
    for match in PLAIN_LABEL.finditer(live_skeleton):
        arg = _OPT_AMP_WS.match(live_code, match.end())
        pos = arg.end() if arg else match.end()
        extracted = _extract_string_literal(live_code, pos)
        if extracted is None:
            continue
        raw_content, is_raw = extracted
        decoded = raw_content if is_raw else _unescape_rust_string(raw_content)
        # Ignore empty strings, icon/glyph-only literals (e.g. "\u{e907}"), and non-wording
        # placeholders or numerals (e.g. "?", "1", "{3}").
        if any(ch.isalpha() for ch in decoded):
            total += 1
    return total


def count_in(text: str) -> int:
    """The literal constructions in the Rust source `text`, outside tests and comments."""
    code, skeleton = card_names.lex_c_like(text, rust=True)
    # Strings are blanked in `live_skeleton`, so matches inside strings are never counted.
    live_code = card_names.blank_test_items(code, skeleton)
    live_skeleton = card_names.blank_test_items(skeleton, skeleton)
    return (
        len(LITERAL.findall(live_skeleton))
        + len(FORMATTED_LABEL.findall(live_skeleton))
        + _count_plain_labels(live_code, live_skeleton)
    )


def counts(root: Path) -> dict[str, int]:
    """The count of each in-scope file under `root` that has any, by path."""
    found: dict[str, int] = {}
    for directory in SCOPE:
        base = root / directory
        for path in sorted(base.rglob("*.rs")) if base.is_dir() else []:
            rel = path.relative_to(root).as_posix()
            if path.is_file() and not exempt(rel):
                n = count_in(path.read_text(errors="replace"))
                if n:
                    found[rel] = n
    return found


def problems(found: dict[str, int], allowed: dict[str, dict[str, Any]]) -> list[str]:
    """Why the files and the allowlist disagree, one line each; none when they agree."""
    list_file = ALLOWLIST.relative_to(paths.REPO)
    out = []
    for path, n in sorted(found.items()):
        entry = allowed.get(path)
        if entry is None:
            out.append(
                f"{path}: {n} player-visible literal(s) and not on the allowlist: use a "
                "message id (data/words/en-US) instead of Msg::Literal or format!"
            )
        elif n > entry["count"]:
            out.append(
                f"{path}: {n} literals, up from {entry['count']} on the allowlist: "
                "move the new text to a message id"
            )
    for path, entry in sorted(allowed.items()):
        have = found.get(path, 0)
        if have == 0:
            out.append(
                f"{path}: no literals left (or gone): remove the entry from {list_file}"
            )
        elif have < entry["count"]:
            out.append(
                f"{path}: {have} literals, below the allowlist's {entry['count']}: lower it in {list_file}"
            )
    return out


def check(root: Path, allowlist: Path, shrink: bool = False) -> list[str]:
    """What is wrong with the files under `root` against the `allowlist` file."""
    document = json.loads(allowlist.read_text())
    allowed: dict[str, dict[str, Any]] = document["files"]
    found = counts(root)
    if shrink:
        allowed = {
            p: {**e, "count": min(e["count"], found[p])}
            for p, e in sorted(allowed.items())
            if p in found
        }
        allowlist.write_text(
            json.dumps({**document, "files": allowed}, indent=2) + "\n"
        )
    return problems(found, allowed)


def step(*args: str) -> int:
    found = check(paths.REPO, ALLOWLIST, "--shrink" in args)
    for line in found:
        print(f"literals: {line}")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(step(*sys.argv[1:]))

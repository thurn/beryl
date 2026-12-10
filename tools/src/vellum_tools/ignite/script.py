"""The shared game recording and scenario check adapter, declared in
`ignite/checks/script.toml`.

Run from the repository's root as `python -m vellum_tools.ignite.script <verb> <family> ...`:

- `list <family> [card...]` prints one JSON line per check: `{"check": "script:<card>/<moment>/
  <seat>", "digest": "<hex>"}` for a card's moment, and `{"check": "script:fixtures/<fixture>/
  <seat>", "inputs": [...]}` for a fixture recording, whose inputs are the paths it reads in
  addition to the family's own `inputs` in the manifest. For `script`, naming cards (by name or
  slug; `fixtures` for the fixture recordings) lists only theirs.
- `run <family> <check>...` runs the checks named and writes one JSON line per check that reached
  a verdict to the file named by `IGNITE_RESULTS`: `{"check", "outcome"}` and, for a failure,
  `message`. A check the tool ended without judging gets no line, so Ignite records it as
  `incomplete`.

The families:

- `script`: `vellum_cli script-check`, in a debug build (the `cli` product), where every
  script the session builds is held to the replay check and the rule invariants. One check per
  card, moment and seat, and one per fixture. The moments of a card are what `vellum_cli
  specs-check --digests` lists. Listing them plays every moment from both seats in the same
  debug build the check runs, and prints a digest of each play: every view the seat was shown,
  and the panic or failure that stopped it. Playing is deterministic, so a moment's check can
  only change its verdict when its digest does. The digest is the check's own input in place of
  the engine's files (`digest_inputs` in ignite/checks/script.toml), so an engine edit reruns
  only the checks of the moments whose play it changed. A fixture records a whole game, which
  costs as much as its check, so a fixture check has no digest and reads every card file.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
from collections.abc import Iterable, Sequence
from pathlib import Path
from typing import Any

RESULTS_ENV = "IGNITE_RESULTS"
CARDS = "engine/cards"
FIXTURES = "data/client/fixtures.json"
# What a fixture check reads beyond its definitions, the card files and `engine-bins`' inputs.
FIXTURE_DATA = ("data/table-commands.json", "docs/sample-decks")
# The seats of a card's moment, as `vellum_cli` names them.
SEATS = ("yours", "theirs")
# The longest message a result carries.
MESSAGE_LIMIT = 300


def slug(name: str) -> str:
    """A card name as `vellum_cli` writes it in a check's id (`specs::slug`): ASCII letters and
    digits lower-cased, runs of spaces and hyphens as one hyphen."""
    out = ""
    for c in name:
        if c.isascii() and c.isalnum():
            out += c.lower()
        elif c in " -" and out and not out.endswith("-"):
            out += "-"
    return out.rstrip("-")


def card_name(text: str) -> str | None:
    """The card named by the generated header of a card file: its first `//!` line holds the name
    and then the mana cost."""
    for line in text.splitlines():
        if line.startswith("//! "):
            return line[4:].split(" {", 1)[0].strip()
        if not line.startswith("//"):
            return None
    return None


def card_files(root: Path) -> dict[str, str]:
    """Each card's slug, mapped to the path of its file from `root`."""
    files: dict[str, str] = {}
    modules: dict[str, str] = {}
    for file in sorted((root / CARDS).glob("*/*/*.rs")):
        name = card_name(file.read_text())
        if name:
            path = file.relative_to(root).as_posix()
            files[slug(name)] = path
            # A split card's header starts with its first half. Its module is
            # spelled from the whole card name that the checker uses.
            modules[slug(file.stem.replace("_", " "))] = path
    return modules | files


# How a card's file names another card: a constant of a generated type, `Card`, `Printed` or
# `Token` (`Card::ManaCrypt`); a constant of a names module, `vellum_cards::names` or
# `printed::token` (`names::MANA_CRYPT`); or a string literal that is a card's whole name
# (`"Mana Crypt"`), since a card name is a `&str` a scenario may spell out.
CARD_REFERENCE: re.Pattern[str] = re.compile(
    r"\b(?:Card|Printed|Token)::([A-Z][A-Za-z0-9]*)\b"
    r"|\b(?:names|token)::([A-Z][A-Z0-9_]*)\b"
    r'|"([^"\\\n]{1,80})"'
)

# Where a card file's scenarios start: the generated card list reads them from
# `pub mod scenarios {` (`has_scenarios` in engine/crates/vellum_card_build/src/generate.rs).
SCENARIOS: re.Pattern[str] = re.compile(r"^\s*pub\s+mod\s+scenarios\s*\{", re.MULTILINE)


def letters(name: str) -> str:
    """A card name, a variant or a constant with everything but its letters and digits removed
    and lower-cased, which the three spellings of one card share."""
    return "".join(c.lower() for c in name if c.isascii() and c.isalnum())


# A Rust comment, or a literal that may hold `//` or `/*` without starting one. Block comments
# that nest are taken to their first `*/`.
COMMENT_OR_LITERAL: re.Pattern[str] = re.compile(
    r'\bb?r(#*)"[\s\S]*?"\1'  # a raw string
    r'|"(?:\\.|[^"\\])*"'  # a string
    r"|'(?:\\.|[^'\\])'"  # a character
    r"|//[^\n]*|/\*[\s\S]*?\*/"  # a comment
)


def code_only(text: str) -> str:
    """Rust source without its comments, doc comments included. A card a comment names is not
    one the scenarios play, and Ignite keeps the `recording-references` family's listing across a
    change that edits only comments (`listing_ignores_comments` in
    ignite/checks/recording-references.toml), so the inputs its checks list from `used_files`
    must not depend on them."""
    return COMMENT_OR_LITERAL.sub(
        lambda m: " " if m.group(0).startswith("/") else m.group(0), text
    )


def references(text: str) -> set[str]:
    """Every spelling in `text`'s code that may name a card, as `letters` writes it."""
    found = CARD_REFERENCE.findall(code_only(text))
    return {letters("".join(groups)) for groups in found} - {""}


def definition(text: str) -> str:
    """A card file without its scenarios: the part a scenario of another card plays."""
    found = SCENARIOS.search(text)
    return text[: found.start()] if found else text


def used_files(root: Path, own: str, files: dict[str, str]) -> list[str]:
    """The card files a card's scenarios read: its own, the file of every other card its file
    names (a card it steals, a spell that targets it, a permanent on the battlefield), and, so
    that a card those cards' definitions name is read too, every card their definitions name in
    turn. The scenarios of the cards it uses are not followed, because they are not played.
    """
    by_letters = {letters(slug_): path for slug_, path in files.items()}
    used = {files[own]}
    texts = [(root / files[own]).read_text()]
    while texts:
        for reference in references(texts.pop()):
            path = by_letters.get(reference)
            if path and path not in used:
                used.add(path)
                texts.append(definition((root / path).read_text()))
    return sorted(used)


def binary(root: Path) -> Path:
    """The debug `vellum_cli` the `cli` product builds."""
    target = Path(os.environ.get("CARGO_TARGET_DIR", root / "engine" / "target"))
    return target / "debug" / ("vellum_cli.exe" if os.name == "nt" else "vellum_cli")


# `specs-check --digests` prints a seat's line after its moment's `ok` line:
# `digest <card> / <moment> / <seat> <hex>`.
DIGEST: re.Pattern[str] = re.compile(r"^digest (\S+) / (\S+) / (\S+) ([0-9a-f]+)$")


def digests(output: str) -> dict[str, str]:
    """Each moment and seat's digest from `specs-check --digests` output, by its check id
    without the `script:` prefix (`<card>/<moment>/<seat>`), in the order printed."""
    return {
        f"{m[1]}/{m[2]}/{m[3]}": m[4]
        for line in output.splitlines()
        if (m := DIGEST.match(line))
    }


def moments(root: Path, cards: Sequence[str]) -> dict[str, str]:
    """The digest of each moment and seat `specs-check` lists for `cards`, every card if none,
    by `<card>/<moment>/<seat>`. A failure to run raises, which leaves the family
    `incomplete`."""
    done = subprocess.run(
        [str(binary(root)), "specs-check", "--digests", *cards],
        cwd=root / "engine",
        capture_output=True,
        text=True,
    )
    if done.returncode != 0:
        raise RuntimeError(f"specs-check failed:\n{done.stdout}{done.stderr}")
    return digests(done.stdout)


def fixture_checks(root: Path) -> list[dict[str, Any]]:
    """One check for each fixture's recording, from the seat its human sits in.

    A fixture plays whole decks, so any card file can change what it records: each fixture
    check reads every card file (`CARDS`, a directory whose git tree ID covers them all). It
    also reads the two data files the `engine-bins` build does not: the manual table's commands
    and the sample decks a fixture may deal.
    """
    fixtures = json.loads((root / FIXTURES).read_text())["fixtures"]
    out: list[dict[str, Any]] = []
    for fixture in fixtures:
        # A manual table is seen from seat 0; a game from the seat its `until` stop names.
        seat = re.search(r"seat (\d+)", fixture.get("until") or "")
        view = SEATS[1] if seat and seat[1] != "0" else SEATS[0]
        out.append(
            {
                "check": f"script:fixtures/{fixture['name']}/{view}",
                "inputs": [FIXTURES, CARDS, *FIXTURE_DATA],
            }
        )
    return out


def script_checks(root: Path, cards: Sequence[str]) -> list[dict[str, Any]]:
    files = card_files(root)
    wanted = [slug(c) for c in cards]
    unknown = [c for c in wanted if c != "fixtures" and c not in files]
    if unknown:
        raise ValueError(f"no card file for {', '.join(unknown)}")
    named = [c for c in wanted if c != "fixtures"]
    out: list[dict[str, Any]] = []
    if named or not wanted:
        for check, digest in moments(root, named).items():
            out.append({"check": f"script:{check}", "digest": digest})
    if not wanted or "fixtures" in wanted:
        out += fixture_checks(root)
    return out


def clip(text: str) -> str:
    text = " ".join(text.split())
    return text if len(text) <= MESSAGE_LIMIT else text[: MESSAGE_LIMIT - 1] + "…"


def append(results: Path, lines: Iterable[dict[str, Any]]) -> None:
    with results.open("a") as out:
        for line in lines:
            out.write(json.dumps(line) + "\n")


def failures(output: str) -> dict[str, str]:
    """The panic text of each check `script-check` printed as `FAILED: <check>` followed by
    indented lines."""
    found: dict[str, list[str]] = {}
    current: list[str] | None = None
    for line in output.splitlines():
        if line.startswith("FAILED: "):
            current = found.setdefault(line[len("FAILED: ") :], [])
        elif current is not None and line.startswith("    "):
            current.append(line.strip())
        else:
            current = None
    return {check: clip(" ".join(lines)) for check, lines in found.items()}


def run_script(names: Sequence[str], root: Path, results: Path) -> None:
    """Runs the checks named through `script-check`, which writes its own result lines to a
    scratch file; they are copied on without its `seconds`, a failure with its panic text.
    """
    with tempfile.TemporaryDirectory() as scratch:
        scratch_results = Path(scratch) / "results.jsonl"
        done = subprocess.run(
            [
                str(binary(root)),
                "script-check",
                str(root / FIXTURES),
                *[n.removeprefix("script:") for n in names],
            ],
            cwd=root / "engine",
            env={**os.environ, "VELLUM_CHECK_RESULTS": str(scratch_results)},
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
        )
        panics = failures(done.stdout)
        if not scratch_results.exists():
            return
        lines: list[dict[str, Any]] = []
        for text in scratch_results.read_text().splitlines():
            line = json.loads(text)
            result: dict[str, Any] = {
                "check": line["check"],
                "outcome": line["outcome"],
            }
            if line["outcome"] == "fail":
                result["message"] = panics.get(line["check"], "failed")
            lines.append(result)
        append(results, lines)


def main(argv: Sequence[str]) -> int:
    root = Path.cwd()
    if len(argv) < 2 or argv[0] not in ("list", "run") or argv[1] != "script":
        print(__doc__, file=sys.stderr)
        return 1
    verb, rest = argv[0], list(argv[2:])
    if verb == "list":
        for line in script_checks(root, rest):
            print(json.dumps(line))
        return 0
    results = os.environ.get(RESULTS_ENV)
    if not results:
        print(f"{RESULTS_ENV} is not set", file=sys.stderr)
        return 1
    run_script(rest, root, Path(results))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

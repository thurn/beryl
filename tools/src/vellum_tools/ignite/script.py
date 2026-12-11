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
  specs-check --digests` lists, with each seat of a candidate whose play panicked, which is
  dropped from the moments and fails as a check of its own. Listing them plays every moment from both seats in the same
  debug build the check runs, and prints a digest of each play: every view the seat was shown,
  and the panic or failure that stopped it. Playing is deterministic, so a moment's check can
  only change its verdict when its digest does. The digest is the check's own input in place of
  the engine's files (`digest_inputs` in ignite/checks/script.toml), so an engine edit reruns
  only the checks of the moments whose play it changed. A fixture records a whole game, which
  costs as much as its check, so a fixture check has no digest and reads every card file.

  The listing's play of a moment is the play its check judges: `script-check` generates the
  card's moments with the same function, in the same build. So the listing keeps what each play
  ended in beside the binary (`LISTING`), and `run` answers a moment's check from it when the
  binary and the data files it reads are the ones the listing played with. Without that, each
  moment whose digest changed was played a second time to reach the verdict its listing had
  already seen. Fixture checks, and a moment the kept listing does not hold, still run
  `script-check`.
"""

from __future__ import annotations

import hashlib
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
# The file beside the debug `vellum_cli` where a listing keeps what each moment's play ended in.
LISTING = "script-listing.json"
# The paths in `digest_inputs` of ignite/checks/script.toml that are not crates: the data files
# the program may read at run time, which a kept listing is valid for only while unchanged. The
# crates are in the binary, whose size and modification time the listing also keeps.
RUNTIME_DATA = (
    "data/card-store.tsv",
    "data/catalogs.json",
    "data/deck-printings.csv",
    "data/save-breaks.json",
    "data/set-groups.json",
    "data/table-commands.json",
    "data/ui-conventions.json",
    "data/words",
    "docs/sample-decks",
)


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
# `digest <card> / <moment> / <seat> <hex>`, and for a candidate whose play panicked, which is
# not a moment, a `digest` line and then `panic <card> / <moment> / <seat> <text>`.
DIGEST: re.Pattern[str] = re.compile(r"^digest (\S+) / (\S+) / (\S+) ([0-9a-f]+)$")
PANIC: re.Pattern[str] = re.compile(r"^panic (\S+) / (\S+) / (\S+) (.*)$")


def digests(output: str) -> dict[str, str]:
    """Each moment and seat's digest from `specs-check --digests` output, by its check id
    without the `script:` prefix (`<card>/<moment>/<seat>`), in the order printed."""
    return {
        f"{m[1]}/{m[2]}/{m[3]}": m[4]
        for line in output.splitlines()
        if (m := DIGEST.match(line))
    }


def panics(output: str) -> dict[str, str]:
    """The panic each seat's play stopped at, by check id as in `digests`."""
    return {
        f"{m[1]}/{m[2]}/{m[3]}": clip(m[4])
        for line in output.splitlines()
        if (m := PANIC.match(line))
    }


def played_with(root: Path) -> str | None:
    """What a listing's plays depend on beyond the moments' names: the debug `vellum_cli`'s size
    and modification time, and a hash of every file under `RUNTIME_DATA`. None when there is no
    binary."""
    try:
        built = binary(root).stat()
    except FileNotFoundError:
        return None
    data = hashlib.sha256()
    for entry in RUNTIME_DATA:
        path = root / entry
        files = sorted(path.rglob("*")) if path.is_dir() else [path]
        for file in files:
            if file.is_file():
                data.update(file.relative_to(root).as_posix().encode() + b"\0")
                data.update(file.read_bytes())
    return f"{built.st_size}:{built.st_mtime_ns}:{data.hexdigest()}"


def keep_listing(root: Path, plays: dict[str, dict[str, Any]]) -> None:
    """Keeps `plays` beside the binary for `run`, with the plays of other cards that a listing
    of the same build kept before."""
    key = played_with(root)
    if key is None:
        return
    path = binary(root).with_name(LISTING)
    kept = load_listing(root, key)
    scratch = path.with_name(f"{LISTING}.{os.getpid()}")
    scratch.write_text(json.dumps({"played_with": key, "plays": kept | plays}))
    scratch.replace(path)


def load_listing(root: Path, key: str | None = None) -> dict[str, dict[str, Any]]:
    """The plays a listing kept with this build and data, by check id without `script:`;
    empty when there are none or they were kept with another."""
    key = key or played_with(root)
    try:
        kept = json.loads(binary(root).with_name(LISTING).read_text())
    except (FileNotFoundError, json.JSONDecodeError):
        return {}
    return kept["plays"] if key and kept.get("played_with") == key else {}


def moments(root: Path, cards: Sequence[str]) -> dict[str, str]:
    """The digest of each moment and seat `specs-check` lists for `cards`, every card if none,
    and of each candidate's seat whose play panicked, by `<card>/<moment>/<seat>`. What each
    play ended in is kept for `run`. A failure to run raises, which leaves the family
    `incomplete`."""
    done = subprocess.run(
        [str(binary(root)), "specs-check", "--digests", *cards],
        cwd=root / "engine",
        capture_output=True,
        text=True,
    )
    if done.returncode != 0:
        raise RuntimeError(f"specs-check failed:\n{done.stdout}{done.stderr}")
    found = digests(done.stdout)
    stopped = panics(done.stdout)
    keep_listing(
        root,
        {
            check: {"digest": digest, "panic": stopped.get(check)}
            for check, digest in found.items()
        },
    )
    return found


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


def answered(
    names: Sequence[str], root: Path
) -> tuple[list[dict[str, Any]], list[str]]:
    """The results of the moment checks among `names` that a kept listing played with this
    build, a failure with its panic text, and the checks left to run."""
    plays = load_listing(root)
    lines: list[dict[str, Any]] = []
    rest: list[str] = []
    for name in names:
        play = plays.get(name.removeprefix("script:"))
        if play is None:
            rest.append(name)
        elif play["panic"] is None:
            lines.append({"check": name, "outcome": "pass"})
        else:
            lines.append({"check": name, "outcome": "fail", "message": play["panic"]})
    return lines, rest


def run_script(names: Sequence[str], root: Path, results: Path) -> None:
    """Answers the moment checks a kept listing played (`answered`), and runs the rest through
    `script-check`, which writes its own result lines to a scratch file; they are copied on
    without its `seconds`, a failure with its panic text.
    """
    known, names = answered(names, root)
    append(results, known)
    if not names:
        return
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

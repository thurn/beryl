"""The cards complete from the card store, which need no file.

A pool card is complete from the store when it is a single-faced creature, with a mana cost and
power and toughness the engine can hold, whose Oracle text, with its reminder text removed, is
empty or only keyword abilities the engine has, exalted, battle cry, or "Bushido N". The engine's
keywords are the constants of `Keywords` in `vellum_card`'s `characteristics.rs`, read from that
source as the build scripts read it (`vellum_card_build`'s `complete.rs`), so no second list of
keywords is kept. A set crate's build script writes each such card's definition; a card with a
file is built from its file instead.
"""

from __future__ import annotations

import functools
import re
from pathlib import Path
from typing import cast

from . import card_store, paths

Json = card_store.Json

# Where `Keywords` is defined, from the repository's root.
KEYWORDS_SOURCE_REL = "engine/crates/vellum_card/src/characteristics.rs"
KEYWORDS_SOURCE: Path = paths.REPO / KEYWORDS_SOURCE_REL
# A constant of the `Keywords` bitset: `NAME = bit,`.
CONSTANT: re.Pattern[str] = re.compile(r"^\s*([A-Z][A-Z0-9_]*) = \d+,\s*$")
# A mana symbol `vellum_card::mana` can hold (`mana_notation.rs`): a number, W, U, B, R, G, C or
# X, a two-color hybrid symbol such as W/U, or a Phyrexian symbol such as B/P.
SYMBOL: re.Pattern[str] = re.compile(r"\{(\d+|[WUBRGCX]|[WUBRG]/[WUBRGP])\}")
# The most hybrid symbols of one pair, and the most Phyrexian symbols, a cost holds
# (`mana_notation.rs`'s `MOST_HYBRID` and `MOST_PHYREXIAN`).
MOST_HYBRID = 7
MOST_PHYREXIAN = 3
# A power or toughness the engine can hold: a number, or `*`, which needs rules text anyway.
STRENGTH: re.Pattern[str] = re.compile(r"^-?\d+$")
# A keyword ability with a number, "Bushido 2", which `complete.rs` writes as an ability.
NUMBERED: re.Pattern[str] = re.compile(r"^bushido (\d+)$")
# Keyword abilities that are no bit of `Keywords`, which `complete.rs` writes as abilities
# (`WORD_ABILITIES`), each with the name this module reports for it.
WORD_ABILITIES: dict[str, str] = {"exalted": "EXALTED", "battle cry": "BATTLE_CRY"}
# The largest N of a numbered keyword: `vellum_card`'s `BUSHIDO_MOST`.
NUMBERED_MOST = 15
# Reminder text, in parentheses (CR 207.2a).
REMINDER: re.Pattern[str] = re.compile(r"\([^()]*\)")


@functools.cache
def keywords(source: Path = KEYWORDS_SOURCE) -> dict[str, str]:
    """The engine's keyword abilities, each as Oracle text spells it in lower case, with its
    constant: `FIRST_STRIKE` is "first strike"."""
    text = source.read_text()
    start = text.index("Keywords(u64) {")
    found: dict[str, str] = {}
    for line in text[start:].splitlines()[1:]:
        if line.strip() == "}":
            break
        if match := CONSTANT.match(line):
            found[match[1].lower().replace("_", " ")] = match[1]
    return found


def complete(record: Json, known: dict[str, str] | None = None) -> list[str] | None:
    """The keyword constants of the card of `record` when it is complete from the store, with
    "BUSHIDO_2" for a "Bushido 2" line and "EXALTED" for "Exalted"; None when it needs a file.
    """
    known = keywords() if known is None else known
    faces = cast(list[Json], record.get("faces", []))
    if len(faces) != 1 or not record.get("first_set") or record["layout"] != "normal":
        return None
    face = faces[0]
    card_types = str(face.get("type_line", "")).split(" — ")[0]
    if "Creature" not in card_types.split(" "):
        return None
    if not holds_cost(str(face.get("mana_cost") or "")) or not all(
        STRENGTH.match(str(face.get(s, "0"))) for s in ("power", "toughness")
    ):
        return None
    text = REMINDER.sub("", str(face.get("oracle_text") or ""))
    found: list[str] = []
    for words in re.split(r"[\n,]", text):
        words = words.strip().lower()
        if not words:
            continue
        if (numbered := NUMBERED.match(words)) and 1 <= int(
            numbered[1]
        ) <= NUMBERED_MOST:
            found.append(f"BUSHIDO_{int(numbered[1])}")
            continue
        if words in WORD_ABILITIES:
            found.append(WORD_ABILITIES[words])
            continue
        if words not in known:
            return None
        if known[words] not in found:
            found.append(known[words])
    return found


def holds_cost(cost: str) -> bool:
    """Whether `vellum_card::mana` can hold the mana cost `cost`, as `mana_notation.rs`'s `read`
    decides: two-color hybrid symbols (not monocolored ones such as {2/G}), and up to three
    Phyrexian symbols in a cost whose other colored symbols are all of their color and which
    has no hybrid symbol."""
    symbols = SYMBOL.findall(cost)
    if "".join(f"{{{symbol}}}" for symbol in symbols) != cost:
        return False
    hybrid = [s for s in symbols if "/" in s and not s.endswith("/P")]
    phyrexian = [s for s in symbols if s.endswith("/P")]
    pairs: dict[frozenset[str], int] = {}
    for symbol in hybrid:
        pair = frozenset(symbol.split("/"))
        if len(pair) != 2:
            return False
        pairs[pair] = pairs.get(pair, 0) + 1
    if any(count > MOST_HYBRID for count in pairs.values()):
        return False
    if not phyrexian:
        return True
    colors = {s[0] for s in phyrexian} | {s for s in symbols if s in "WUBRG"}
    return len(phyrexian) <= MOST_PHYREXIAN and len(colors) == 1 and not hybrid


def names(store: Path = card_store.STORE) -> list[str]:
    """Every card complete from the store, by name, files or not."""
    known = keywords()
    with card_store.Store(store) as opened:
        return sorted(
            str(record["name"])
            for kind, record in opened
            if kind == "card"
            and "alias" not in record
            and complete(record, known) is not None
        )

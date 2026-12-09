"""`vl cards`: the card pool from Scryfall's bulk data. Reads `default_cards`, every printing
of every card (scryfall.py downloads it into the cache and reuses it for a week, or until
`--refresh`), in one pass with no per-card request, and writes data/card-store.tsv, the card
store (card_store.py specifies it): a record for every card in the pool and every token or
emblem a pool card makes (its `all_parts`). The app serves the UI the records it asks for by
name (engine/crates/vellum_session/src/card_records.rs) and downloads the images themselves on
demand (engine/crates/vellum_art/src/lib.rs). Beside the store it writes set-groups.json, the
crates card files go in by first-printing set (set_groups.py), and catalogs.json, Scryfall's
type and keyword catalogs and the pool's counter kinds (catalogs.py).

The pool is every card in Scryfall's Oracle data except un-set, dexterity and Alchemy cards: a
card whose Vintage legality is anything but not_legal (which drops un-cards, Alchemy and other
digital-only cards, tokens, art cards and oversized cards in one test), less the cards
data/card-pool-exclusions.json names with its reason, plus the dungeon cards, which no format
holds but venturing puts into the command zone (`is_dungeon`). A run prints how many it kept and how
many it dropped for each reason.

Each card shows one printing. data/card-printings.csv pins some (name, set, collector_number).
Any other card shows its original art, the illustration of its first printing, in the newest
printing of that art that looks like an ordinary card of it: a reprint's scan or render is
cleaner than the early scans, and its text closer to the oracle's (Alpha's Counterspell, an
"Interrupt" dark with age, takes Dominaria Remastered's retro-frame reprint). The basic lands
are John Avon's full-art lands from Unstable. An English printing with a name of its own, such
as a Through the Omenpaths card that Arena names differently from Scryfall's oracle, takes its
printed name and text, so it is keyed by the name the engine knows.

A deck's cards may show several printings, as the Secret Lair Dandân deck's Islands do:
data/deck-printings.csv lists them (`deck,name,set,collector_number,copies`), and each row
becomes a `printing:<set>/<collector_number>` record in the store, beside the card records. A
row that names no English printing of that card in the bulk file fails the run.

`--sample FILE NAME...` writes the printings of the decks' cards (`m1_names`) and the pinned
ones, and every printing of each NAME, in the bulk file's shape: the tests' fixture.
"""

from __future__ import annotations

import argparse
import csv
import json
import re
import sys
from collections import Counter, defaultdict
from collections.abc import Iterable
from dataclasses import dataclass, field
from pathlib import Path
from typing import cast

from . import card_images, card_store, catalogs, paths, scryfall, set_groups
from .deck_printings import DeckPrinting, deck_printings

# Scryfall's card back images: /<size>/<id[0]>/<id[1]>/<card_back_id>.jpg.
DATA: Path = paths.REPO / "data"
# The Milestone 1 mirror deck.
DECK: Path = (
    paths.REPO / "docs" / "sample-decks" / "2025-11-18-17lands-cb8d5d5f-wu-control.txt"
)
# The mirror before it, whose implemented cards the UI fixtures still play.
VINTAGE_DECK: Path = (
    paths.REPO / "docs" / "sample-decks" / "2026-10-17-PrinceJools-wu-control.txt"
)
# The basic lands, which any deck may play.
BASICS = ("Plains", "Island", "Swamp", "Mountain", "Forest")
# The basics' printings: John Avon's full-art lands from Unstable.
BASIC_PRINTINGS: dict[str, tuple[str, str]] = {
    "Plains": ("ust", "212"),
    "Island": ("ust", "213"),
    "Swamp": ("ust", "214"),
    "Mountain": ("ust", "215"),
    "Forest": ("ust", "216"),
}
# Kinds of sets whose printings are not a card's first real one: collectors' and joke sets,
# tokens, and Arena's rebalanced cards.
NOT_FIRST: frozenset[str] = frozenset(
    {"memorabilia", "funny", "token", "minigame", "alchemy", "treasure_chest"}
)
# Nor do a card's printings in promo sets show its art as an ordinary card would: they carry
# foil glare, watermarks and stamps (a judge gift, a Friday Night Magic promo); nor do the
# all-foil sets', whose scans catch the glare.
NOT_REPRINT: frozenset[str] = NOT_FIRST | {"promo", "from_the_vault", "premium_deck"}
# The List's reprints, each stamped with a planeswalker symbol.
STAMPED_SETS: frozenset[str] = frozenset({"plst", "ulst"})
# Promos stamped or marked as other than the card.
STAMPED_PROMOS: frozenset[str] = frozenset(
    {
        "prerelease",
        "datestamped",
        "stamped",
        "promopack",
        "playtest",
        "thick",
        "serialized",
    }
)
# Frame treatments that change a card's look from its ordinary frame.
TREATMENTS: frozenset[str] = frozenset(
    {"showcase", "extendedart", "etched", "inverted", "shatteredglass", "fullart"}
)
PRINTINGS: Path = DATA / "card-printings.csv"
EXCLUSIONS: Path = DATA / "card-pool-exclusions.json"
IMAGE_VERSIONS = ("art_crop", "normal", "large")
# The characteristics a store record's face keeps (CR 109.3), less name, colors and color
# indicator, which follow.
STORE_FACE_FIELDS: tuple[str, ...] = (
    "mana_cost",
    "type_line",
    "oracle_text",
    "power",
    "toughness",
    "loyalty",
    "defense",
)
NOT_LEGAL = "not legal in Vintage"
# Scryfall's set type for the un-sets (Unglued to Unfinity). The pool leaves out a card
# printed only there, tournament-legal ones included;
# an un-set printing of a card printed elsewhere stays, and so do the un-sets' basic lands.
UN_SET = "funny"
IN_UN_SETS_ONLY = "printed only in un-sets"

# Prefer the Double Masters Copy illustration over the generic token Scryfall links.
TOKEN_PRINTINGS = {
    "2115c141-f2fb-4bfd-a8b5-2943bad9f418": "6870a2af-80e1-4813-a332-2b1bd789f1c1",
}

Json = dict[str, object]

# Tokens that were never printed, so Scryfall has no record of them, by the name of the card
# that makes them. Each is the record a printing would give, read from the maker's Oracle
# text, under fixed ids of its own (uuid5 of its name), which name no Scryfall image, so the
# app draws it without art.
UNPRINTED_TOKENS: dict[str, list[Json]] = {
    "Master of the Hunt": [
        {
            "name": "Wolves of the Hunt",
            "oracle_id": "3b9bc0a5-3cb7-54f1-b5eb-dbc73164d8e8",
            "scryfall_id": "dc63a476-da19-5dbb-a22b-abdbefa52afb",
            "set": "leg",
            "collector_number": "",
            "layout": "token",
            "artist": "",
            "keywords": [],
            "faces": [
                {
                    "name": "Wolves of the Hunt",
                    "mana_cost": "",
                    "type_line": "Token Creature — Wolf",
                    "oracle_text": "Bands with other creatures named Wolves of the Hunt.",
                    "power": "1",
                    "toughness": "1",
                    "colors": ["G"],
                    "side": "front",
                }
            ],
        }
    ],
}

# Designations no card makes as a token, drawn from the Scryfall token printing of the same
# name less "The": the engine's definition of the designation (CR 702.131c) is named
# "The City's Blessing", and the store must answer that name.
DESIGNATION_TOKENS: dict[str, str] = {"City's Blessing": "The City's Blessing"}

# A pinned printing: set code and collector number.
Printing = tuple[str, str]


def deck_names(path: Path) -> list[str]:
    """The main deck of a decklist: `<count> <name>` lines up to the first blank line (the
    sideboard follows it)."""
    names: list[str] = []
    for line in path.read_text().splitlines():
        if not line.strip():
            break
        names.append(line.split(" ", 1)[1].strip())
    return names


def m1_names() -> list[str]:
    """The cards of the Vintage and mirror decks and the basic lands, each once."""
    return list(
        dict.fromkeys(deck_names(VINTAGE_DECK) + deck_names(DECK) + list(BASICS))
    )


def listed(
    path: Path = card_store.STORE, also: Iterable[str] = ()
) -> tuple[list[Json], list[Json]]:
    """The store's records for `m1_names`' cards, each once, and for the tokens and emblems
    they make: the cards the tools work on. `also` adds the cards of those names that the
    store has, such as a card in no deck that a scenario names; other names (a token's, a
    prop's role) are passed over.
    """
    with card_store.Store(path) as store:
        found = {str(r["scryfall_id"]): r for r in store.cards(m1_names())}
        for name in also:
            record = store.card(name)
            if record is not None:
                found.setdefault(str(record["scryfall_id"]), record)
        tokens = {
            str(t["scryfall_id"]): t for r in found.values() for t in store.made_by(r)
        }
    return list(found.values()), list(tokens.values())


def printings(path: Path) -> dict[str, Printing]:
    """Pinned printings by card name, the basics' among them."""
    pins = dict(BASIC_PRINTINGS)
    if path.exists():
        with path.open(newline="") as f:
            for row in csv.DictReader(f):
                pins[row["name"]] = (row["set"], row["collector_number"])
    return pins


def exclusions(path: Path) -> dict[str, str]:
    """Cards out of the pool though legal in Vintage, by name, with the reason."""
    return cast(dict[str, str], json.loads(path.read_text()))


def first_of(found: list[Json]) -> Json:
    """A card's first printing, which has its original art, of its printings oldest first: the
    earliest English one sold in paper that is no promo, oversized card or printing of the
    kinds `NOT_FIRST` names; failing that, the earliest in paper (a card printed only in joke
    sets), else the earliest at all (one printed only on Arena)."""
    paper = [
        p
        for p in found
        if not p.get("digital")
        and not p.get("promo")
        and not p.get("oversized")
        and p.get("lang", "en") == "en"
    ]
    real = [p for p in paper if p.get("set_type") not in NOT_FIRST]
    return (real or paper or found)[0]


def shows_original_art(p: Json, first: Json) -> bool:
    """Whether printing `p` shows `first`'s illustration as an ordinary card of it would: in
    English, with the same border and a frame no older (never a modern card in a retro frame,
    nor the Future Sight frame), at full size, and with no treatment, stamp or alternate
    look. It is sold in paper, or else only on Magic Online, whose renders are clean: Scryfall
    renders a digital card Arena has as Arena draws it, dropping the flavor text and changing
    the type. It has a high-resolution image."""
    illustration = first.get("illustration_id")
    games = cast(list[str], p.get("games", []))
    frame = str(p.get("frame", ""))
    return (
        illustration is not None
        and p.get("illustration_id") == illustration
        and p.get("lang") == "en"
        and p.get("border_color") == first.get("border_color")
        # The frames are named by the year they began: "1993", "1997", "2003", "2015".
        and frame != "future"
        and frame >= str(first.get("frame", ""))
        and not p.get("oversized")
        and not p.get("full_art")
        and not p.get("textless")
        and not TREATMENTS & set(cast(list[str], p.get("frame_effects", [])))
        and not STAMPED_PROMOS & set(cast(list[str], p.get("promo_types", [])))
        and p.get("set_type") not in NOT_REPRINT
        and p.get("set") not in STAMPED_SETS
        and ("paper" in games or games == ["mtgo"])
        and p.get("image_status") == "highres_scan"
    )


def released(p: Json) -> tuple[str, str, int, str]:
    """Orders printings oldest first, as Scryfall's searches by release date do."""
    number = str(p["collector_number"])
    digits = "".join(c for c in number if c.isdigit())
    return (str(p.get("released_at", "")), str(p["set"]), int(digits or 0), number)


def choose(found: list[Json]) -> Json:
    """The printing a card shows, of its printings oldest first: the newest that
    `shows_original_art`, else its first (`first_of`)."""
    first = first_of(found)
    matching = [p for p in found if shows_original_art(p, first)]
    return matching[-1] if matching else first


def oracle_id(card: Json) -> str:
    """A card's oracle id; a reversible card's faces each carry their own, and the first
    names the card."""
    faces = cast(list[Json], card.get("card_faces", [{}]))
    return str(card.get("oracle_id") or faces[0].get("oracle_id"))


def is_dungeon(card: Json) -> bool:
    """Whether a record is a dungeon card (CR 309), whose first face's type line begins with
    "Dungeon". No dungeon is legal in Vintage: each is a card outside the game that a player
    puts into the command zone as they venture; Undercity's back is the initiative."""
    faces = cast(list[Json], card.get("card_faces", [card]))
    return str(faces[0].get("type_line", "")).startswith("Dungeon")


# Designation cards (CR 726) are kept like dungeons; the initiative's is Undercity's back.
DESIGNATION_CARDS: frozenset[str] = frozenset({"The Monarch"})


def drop_reason(card: Json, excluded: dict[str, str]) -> str | None:
    """Why a card is out of the pool, or None; dungeon and designation cards stay."""
    legalities = cast(Json, card.get("legalities", {}))
    kept = is_dungeon(card) or card["name"] in DESIGNATION_CARDS
    if legalities.get("vintage", "not_legal") == "not_legal" and not kept:
        return NOT_LEGAL
    return excluded.get(str(card["name"]))


# The fields the pool, the printing rule and the records read, so a run keeps only these of
# each printing, and so does the tests' sample.
BULK_FIELDS: tuple[str, ...] = (
    "id",
    "oracle_id",
    "name",
    "lang",
    "released_at",
    "set",
    "set_type",
    "collector_number",
    "layout",
    "artist",
    "rarity",
    "digital",
    "promo",
    "promo_types",
    "oversized",
    "full_art",
    "textless",
    "frame",
    "frame_effects",
    "border_color",
    "illustration_id",
    "games",
    "image_status",
    "image_uris",
    "card_back_id",
    "colors",
    "color_indicator",
    "keywords",
    "legalities",
    "all_parts",
    "card_faces",
    "printed_name",
    "printed_text",
    *STORE_FACE_FIELDS,
)
FACE_KEYS: tuple[str, ...] = (
    "name",
    "oracle_id",
    "printed_name",
    "printed_text",
    "colors",
    "color_indicator",
    "image_uris",
    *STORE_FACE_FIELDS,
)
PART_FIELDS = ("id", "component", "type_line")


def pruned(card: Json) -> Json:
    out = {k: card[k] for k in BULK_FIELDS if k in card}
    if "legalities" in out:
        out["legalities"] = {"vintage": cast(Json, card["legalities"]).get("vintage")}
    if "image_uris" in out:
        images = cast(Json, card["image_uris"])
        out["image_uris"] = {v: images[v] for v in IMAGE_VERSIONS}
    if "card_faces" in out:
        out["card_faces"] = [
            pruned_face(f) for f in cast(list[Json], card["card_faces"])
        ]
    if "all_parts" in out:
        # A token lists every card making it. Keep links to tokens and among meld cards.
        parts: list[Json] = []
        for part in cast(list[Json], card["all_parts"]):
            fields: tuple[str, ...]
            if is_meld_part(part):
                fields = (*PART_FIELDS, "name")
            elif makes(part):
                fields = PART_FIELDS
            else:
                continue
            parts.append({key: part[key] for key in fields if key in part})
        out["all_parts"] = parts
    return out


def pruned_face(face: Json) -> Json:
    out = {k: face[k] for k in FACE_KEYS if k in face}
    if "image_uris" in out:
        images = cast(Json, face["image_uris"])
        out["image_uris"] = {v: images[v] for v in IMAGE_VERSIONS}
    return out


@dataclass
class Pool:
    """The pool read from a bulk file: each card's printing, by oracle id, and every printing
    by Scryfall id (tokens are found there)."""

    shown: dict[str, Json] = field(default_factory=dict)
    # Each card's first printing (`first_of`), by oracle id.
    first: dict[str, Json] = field(default_factory=dict)
    by_id: dict[str, Json] = field(default_factory=dict)
    # The printings of data/deck-printings.csv, by set and collector number.
    deck: dict[Printing, Json] = field(default_factory=dict)
    # Cards (oracle ids) out of the pool, per reason.
    dropped: Counter[str] = field(default_factory=Counter)
    # Cards out of the pool for not being legal in Vintage, per set type.
    not_legal: Counter[str] = field(default_factory=Counter)


def read_pool(
    printings: Iterable[Json],
    pins: dict[str, Printing],
    excluded: dict[str, str],
    deck: Iterable[DeckPrinting] = (),
) -> Pool:
    pool = Pool()
    wanted = {row.where for row in deck}
    groups: defaultdict[str, list[Json]] = defaultdict(list)
    out: dict[str, tuple[str, str]] = {}
    pinned = {printing: name for name, printing in pins.items()}
    chosen: dict[str, Json] = {}
    for raw in printings:
        card = pruned(raw)
        pool.by_id[str(card["id"])] = card
        where = (str(card["set"]), str(card["collector_number"]))
        if where in wanted and is_printed(card):
            pool.deck[where] = card
        oracle = oracle_id(card)
        reason = drop_reason(card, excluded)
        if reason is not None:
            out.setdefault(oracle, (reason, str(card.get("set_type"))))
            continue
        groups[oracle].append(card)
        if (str(card["set"]), str(card["collector_number"])) in pinned:
            if oracle in chosen:
                raise LookupError(f"two pinned printings of {card['name']}")
            chosen[oracle] = card
    for oracle, found in list(groups.items()):
        basic = str(found[0].get("type_line", "")).startswith("Basic")
        if not basic and all(c.get("set_type") == UN_SET for c in found):
            del groups[oracle]
            chosen.pop(oracle, None)
            out[oracle] = (IN_UN_SETS_ONLY, UN_SET)
    for oracle, (reason, set_type) in out.items():
        if oracle not in groups:
            pool.dropped[reason] += 1
            if reason == NOT_LEGAL:
                pool.not_legal[set_type] += 1
    for oracle, found in sorted(groups.items()):
        ordered = sorted(found, key=released)
        pool.first[oracle] = first_of(ordered)
        pool.shown[oracle] = chosen.get(oracle) or choose(ordered)
    for row in deck:
        found = pool.deck.get(row.where)
        if found is None or display_name(found) != row.name:
            raise LookupError(
                f"deck printing {tuple(row)} matches no printing in the bulk data"
            )
        if row.name not in {display_name(c) for c in pool.shown.values()}:
            raise LookupError(
                f"deck printing {tuple(row)} is of a card not in the pool"
            )
    missing = set(pinned) - {
        (str(c["set"]), str(c["collector_number"])) for c in chosen.values()
    }
    if missing:
        raise LookupError(
            f"no pool card has the pinned printings of {[pinned[m] for m in missing]}"
        )
    return pool


def is_printed(card: Json) -> bool:
    """Whether a printing's own name and text, where Scryfall gives them, replace the
    oracle's: an English printing named otherwise (a non-English printing's are a
    translation)."""
    return card.get("lang", "en") == "en"


def raw_faces(card: Json) -> list[Json]:
    return cast(list[Json], card.get("card_faces") or [card])


def face_name(face: Json, printed: bool) -> str:
    return str(face.get("printed_name", face["name"]) if printed else face["name"])


def has_own_name(card: Json) -> bool:
    return is_printed(card) and any("printed_name" in f for f in raw_faces(card))


def display_name(card: Json) -> str:
    """The card's name as the engine knows it: its printed name where it has one, else
    Scryfall's."""
    if has_own_name(card):
        return " // ".join(face_name(f, True) for f in raw_faces(card))
    return str(card["name"])


def makes(part: Json) -> bool:
    """Whether a related card is a token or emblem. Scryfall lists a token as a "token" part,
    and an emblem as a "combo_piece" whose type is Emblem."""
    return part["component"] == "token" or str(part["type_line"]).startswith("Emblem")


def is_meld_part(part: Json) -> bool:
    return part["component"] in ("meld_part", "meld_result")


def meld_links(card: Json) -> Json | None:
    """The partner and result for a meld component. A meld result has its own face."""
    if card["layout"] != "meld":
        return None
    parts = [p for p in cast(list[Json], card.get("all_parts", [])) if is_meld_part(p)]
    if len(parts) != 3:
        raise ValueError(f"{card['name']}: expected three related meld records")
    result = next(p for p in parts if p["component"] == "meld_result")
    # Reprints can link to a different printing of the same meld component or result.
    if result["name"] == card["name"]:
        return None
    partner = next(
        p for p in parts if p["component"] == "meld_part" and p["name"] != card["name"]
    )
    return {"with": partner["name"], "into": result["name"]}


def made(card: Json) -> list[str]:
    """The Scryfall ids of the tokens and emblems a card makes."""
    out: list[str] = []
    for part in cast(list[Json], card.get("all_parts", [])):
        if makes(part) and part["id"] != card["id"]:
            linked = str(part["id"])
            out.append(TOKEN_PRINTINGS.get(linked, linked))
    return list(dict.fromkeys(out))


def token_parts(cards: Iterable[Json]) -> dict[str, list[str]]:
    """The tokens and emblems these cards make, by Scryfall id, with the cards making each."""
    makers: dict[str, list[str]] = {}
    for card in cards:
        for token in made(card):
            names = makers.setdefault(token, [])
            if card["name"] not in names:
                names.append(str(card["name"]))
    return makers


def engine_name(name: str, type_line: str) -> str:
    """A token's name as the engine and the rules have it: a token whose name is its subtypes
    is named for them "plus the word 'Token'" (CR 111.4), which Scryfall leaves off ("Samurai"
    for a Samurai Token). A token with a name of its own, or none, keeps it."""
    _, dash, subtypes = type_line.partition(" — ")
    if type_line.startswith("Token") and dash and subtypes == name:
        return f"{name} Token"
    return name


def split_face_colors(mana_cost: str) -> list[str]:
    """The colors in one half's mana cost, including both colors in a hybrid symbol."""
    symbols = {
        part
        for symbol in re.findall(r"\{([^}]+)\}", mana_cost)
        for part in symbol.split("/")
    }
    return [color for color in "WUBRG" if color in symbols]


def store_faces(card: Json, token: bool) -> list[Json]:
    """A record's faces: each one's characteristics (CR 109.3) and the side its image is on."""
    printed = is_printed(card)
    out: list[Json] = []
    for index, face in enumerate(raw_faces(card)):
        name = face_name(face, printed)
        record: Json = {
            "name": engine_name(name, str(face.get("type_line", ""))) if token else name
        }
        for key in STORE_FACE_FIELDS:
            if key in face:
                record[key] = face[key]
        if printed and "printed_text" in face:
            record["oracle_text"] = face["printed_text"]
        # Scryfall can list combined colors on a split card without listing each half's.
        # A spell on the stack uses the chosen half's mana symbols (CR 709.3b, 202.2).
        if card.get("layout") == "split" and "colors" not in face:
            record["colors"] = split_face_colors(str(face.get("mana_cost", "")))
        else:
            record["colors"] = face.get("colors", card.get("colors", []))
        if "color_indicator" in face:
            record["color_indicator"] = face["color_indicator"]
        # A double-faced card's back face has an image of its own; other faces share the
        # card's.
        own = index > 0 and "image_uris" in face
        record["side"] = "back" if own else "front"
        out.append(record)
    return out


def store_record(
    card: Json,
    token: bool,
    tokens: list[Json] | None = None,
    first: Json | None = None,
) -> Json:
    """A card's or token's record; a card's names its `first` printing's set and date."""
    faces = store_faces(card, token)
    name = display_name(card)
    if token and len(faces) == 1:
        name = str(faces[0]["name"])
    record: Json = {
        "name": name,
        "oracle_id": oracle_id(card),
        "scryfall_id": card["id"],
        "set": card["set"],
        "collector_number": card["collector_number"],
    }
    if first is not None:
        record["first_set"] = first["set"]
        record["first_released"] = first.get("released_at", "")
    record |= {
        "layout": card["layout"],
        "rarity": card.get("rarity", ""),
        "artist": card.get("artist", ""),
    }
    if "card_back_id" in card:
        record["card_back_id"] = card["card_back_id"]
    record["keywords"] = card.get("keywords", [])
    if tokens:
        record["tokens"] = tokens
    if (meld := meld_links(card)) is not None:
        record["meld"] = meld
    record["faces"] = faces
    return record


def aliases(card: Json, record: Json) -> list[str]:
    """The other names a record answers to: each face's, and the oracle's where the printing
    has a name of its own."""
    names = [str(f["name"]) for f in cast(list[Json], record["faces"])]
    if has_own_name(card):
        names += [str(card["name"]), *(str(f["name"]) for f in raw_faces(card))]
    return [n for n in dict.fromkeys(names) if n != record["name"]]


@dataclass
class Built:
    """The store's lines, its card records and token records, each card's printing by every
    name it answers to, and counts."""

    lines: list[bytes] = field(default_factory=list)
    records: list[Json] = field(default_factory=list)
    tokens: list[Json] = field(default_factory=list)
    by_name: dict[str, Json] = field(default_factory=dict)
    counts: Counter[str] = field(default_factory=Counter)


def build_store(pool: Pool) -> Built:
    built = Built()
    tokens: dict[str, Json] = {}
    named: dict[str, list[tuple[Json, Json]]] = {}
    for oracle, card in pool.shown.items():
        links: list[Json] = []
        for linked in made(card):
            if linked not in pool.by_id:
                built.counts["token links to no printing"] += 1
                continue
            token = tokens.setdefault(
                linked, store_record(pool.by_id[linked], token=True)
            )
            links.append({"name": token["name"], "scryfall_id": linked})
        for unprinted in UNPRINTED_TOKENS.get(str(card["name"]), []):
            linked = str(unprinted["scryfall_id"])
            tokens.setdefault(linked, unprinted)
            links.append({"name": unprinted["name"], "scryfall_id": linked})
        record = store_record(card, False, links, pool.first[oracle])
        named.setdefault(str(record["name"]), []).append((card, record))
    for name, found in named.items():
        if len(found) > 1:
            raise LookupError(f"two cards named {name}")
        card, record = found[0]
        built.lines.append(card_store.line("card", name, record))
        built.records.append(record)
        built.by_name[name] = card
    for name, found in named.items():
        card, record = found[0]
        for alias in aliases(card, record):
            if alias in named:
                built.counts["aliases shadowing a card"] += 1
                continue
            value: Json = {"alias": name, "scryfall_id": record["scryfall_id"]}
            built.lines.append(card_store.line("card", alias, value))
            built.by_name.setdefault(alias, card)
    for scryfall_name, engine_named in DESIGNATION_TOKENS.items():
        printing = min(
            (
                c
                for c in pool.by_id.values()
                if c["name"] == scryfall_name and c["layout"] == "token"
            ),
            key=lambda c: (str(c["released_at"]), str(c["id"])),
        )
        record = store_record(printing, token=True)
        record["name"] = engine_named
        for face in cast(list[Json], record["faces"]):
            face["name"] = engine_named
        tokens.setdefault(str(printing["id"]), record)
    for linked, record in tokens.items():
        name = str(record["name"])
        built.lines.append(card_store.line("token", name, record))
        built.tokens.append(record)
        # An unprinted token has one face and no printing, so no other name.
        printing = pool.by_id.get(linked)
        for alias in aliases(printing, record) if printing else []:
            token_alias: Json = {"alias": name, "scryfall_id": linked}
            built.lines.append(card_store.line("token", alias, token_alias))
    for where, card in pool.deck.items():
        record = store_record(card, False)
        name = card_store.printing_name(*where)
        built.lines.append(card_store.line("printing", name, record))
    built.counts["cards"] = len(named)
    built.counts["tokens"] = len(tokens)
    return built


def sample(path: Path, bulk: Path, built: Built, pool: Pool, names: list[str]) -> None:
    """Writes the tests' fixture: the printings of the decks' cards and the pinned ones, with
    their first printings, and every printing of each of `names`, pruned, one per line.
    """
    pinned = [n for n in printings(PRINTINGS) if n in built.by_name]
    decked = [row.name for row in deck_printings()]
    shown = [built.by_name[n] for n in dict.fromkeys(m1_names() + pinned + decked)]
    firsts = {str(pool.first[oracle_id(c)]["id"]) for c in shown}
    ids = {str(c["id"]) for c in shown} | firsts | set(token_parts(shown))
    ids |= {str(c["id"]) for c in pool.deck.values()}
    wanted = set(names)
    with path.open("w", encoding="utf-8", newline="\n") as out:
        for raw in scryfall.objects(bulk):
            if raw["id"] in ids or raw["name"] in wanted:
                out.write(json.dumps(pruned(raw), ensure_ascii=False) + "\n")


def report(pool: Pool, built: Built) -> None:
    def say(text: str) -> None:
        print(f"cards: {text}", file=sys.stderr)

    say(f"kept {built.counts['cards']} cards and {built.counts['tokens']} tokens")
    for reason, count in sorted(pool.dropped.items()):
        say(f"dropped {count} cards: {reason}")
    detail = ", ".join(f"{t} {n}" for t, n in pool.not_legal.most_common())
    say(f"  {NOT_LEGAL}, by set type: {detail}")
    for what in ("aliases shadowing a card", "token links to no printing"):
        if built.counts[what]:
            say(f"{what}: {built.counts[what]}")


def cards(args: argparse.Namespace) -> int:
    store = Path(args.store)
    if args.languages:
        card_images.build_from_cli(store, args.all_bulk, args.refresh)
        return 0
    bulk = (
        Path(args.bulk)
        if args.bulk
        else scryfall.bulk_file("default_cards", args.refresh)
    )
    pool = read_pool(
        scryfall.objects(bulk),
        printings(PRINTINGS),
        exclusions(EXCLUSIONS),
        deck_printings(),
    )
    built = build_store(pool)
    report(pool, built)
    if args.sample:
        sample(Path(args.sample), bulk, built, pool, args.names)
        print(f"cards: wrote {args.sample}", file=sys.stderr)
        return 0
    card_store.write(store, built.lines)
    groups = set_groups.update(store.parent / set_groups.GROUPS.name, built.records)
    card_faces = [f for r in built.records for f in cast(list[Json], r["faces"])]
    token_faces = [f for r in built.tokens for f in cast(list[Json], r["faces"])]
    texts = [str(f.get("oracle_text", "")) for f in card_faces]
    type_lines = [str(f.get("type_line", "")) for f in card_faces + token_faces]
    found = catalogs.fetch(args.refresh)
    catalogs.write(store.parent / catalogs.CATALOGS.name, found, texts, type_lines)
    msg = f"cards: wrote {store} and, beside it, {len(groups)} set groups"
    print(msg, file=sys.stderr)
    if args.all_bulk or not args.bulk:
        card_images.build_from_cli(store, args.all_bulk, args.refresh)
    return 0


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser("cards", help="build the card store from Scryfall's bulk data")
    p.add_argument(
        "--store",
        default=str(card_store.STORE),
        help="the card store; set-groups.json, catalogs.json and cards-<lang>.bin go beside it",
    )
    source = p.add_mutually_exclusive_group()
    source.add_argument(
        "--refresh", action="store_true", help="download new bulk files"
    )
    source.add_argument("--bulk", metavar="FILE", help="read this bulk file instead")
    p.add_argument(
        "--all-bulk", metavar="FILE", help="read this all_cards file instead"
    )
    p.add_argument(
        "--languages", action="store_true", help="rebuild only language tables"
    )
    p.add_argument("--sample", metavar="FILE", help="write the tests' fixture instead")
    p.add_argument("names", nargs="*", metavar="NAME")
    p.set_defaults(func=cards)

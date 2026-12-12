"""What the oracle exporters need to know of a face's casting options, read from the
description `vellum_scenario dump` gives of each card (each face's `casting`): which option
each bit of a `Cast`'s `costs` names, and the facts about each keyword the exporters read.

Each option's `keyword` is the name of Vellum's `OptionKind` for it.
"""

from __future__ import annotations

from typing import cast

Json = dict[str, object]

# Bits in a Cast's `costs` for a rule that waives its mana cost or grants escape. Both are
# alternative costs, so no cast has both, and both together are the retrace an effect grants.
FREE = 1 << 6
ESCAPE = 1 << 7
GRANTED_RETRACE: int = FREE | ESCAPE

# The scenario wire value of Vellum's FaceIx::DOWN.
FACE_DOWN = 255
# Face down with ward {2}: a cloaked permanent, or a spell cast with disguise.
FACE_DOWN_WARD = 254

# Every keyword a casting option's description may have, in the order of `OptionKind`.
OPTION_KEYWORDS: tuple[str, ...] = (
    "Kicker",
    "Offspring",
    "Impending",
    "Overload",
    "Evoke",
    "Alternative",
    "Escape",
    "Mutate",
    "Morph",
    "Fuse",
    "Prototype",
    "Dash",
    "Warp",
    "Miracle",
    "Flashback",
    "Replicate",
    "Madness",
    "Foretell",
    "Blitz",
    "Emerge",
    "Bestow",
    "Disturb",
    "Retrace",
    "Bargain",
    "Casualty",
    "Buyback",
    "Entwine",
    "Multikicker",
    "Aftermath",
    "Gift",
    "Megamorph",
    "Disguise",
)

# The options that cast a card from its owner's graveyard (`CastingOption::from_graveyard`).
GRAVEYARD_KEYWORDS: frozenset[str] = frozenset(
    {"Escape", "Flashback", "Disturb", "Retrace", "Aftermath"}
)

# The options that cast a card face down, each turned face up for its cost.
FACE_DOWN_KEYWORDS = ("Morph", "Megamorph", "Disguise")

# The options paid any number of times, whose count the cast asks after choosing them.
REPEATED_KEYWORDS: frozenset[str] = frozenset({"Replicate", "Multikicker"})

# The options whose mechanisms Vellum declares but does not play yet: no game offers them, so
# no scenario casts with one, and an exporter refuses a card that lists one.
UNBUILT_KEYWORDS: frozenset[str] = frozenset(
    {
        "Emerge",
        "Bargain",
        "Casualty",
    }
)


# The keywords of the special actions a scenario takes from the hand by activating an ability
# (an ability description's `special_action`): plot exiles the card, and foretell exiles it
# face down for {2}. The card is then cast from exile on a later turn, plotted for free or
# foretold for its `Foretell` casting option. Suspend exiles the card with time counters,
# which come off one each upkeep of its owner's; as the last comes off, its owner may cast it
# without paying its mana cost.
SPECIAL_ACTION_KEYWORDS: frozenset[str] = frozenset({"Plot", "Foretell", "Suspend"})


def casting_options(faces: list[Json], face: int = 0) -> list[Json]:
    """The casting options of `faces[face]`, in the order of Vellum's `costs` bits. A morph
    spell uses the option its printed front face grants."""
    index = 0 if face == FACE_DOWN else face
    options = (
        cast(list[Json], faces[index].get("casting", []))
        if 0 <= index < len(faces)
        else []
    )
    return sorted(options, key=lambda c: cast(int, c["bit"]))


def casting_bit(options: list[Json], keyword: str) -> int | None:
    """The bit of the first of `options` with `keyword`, or None."""
    return next(
        (cast(int, o["bit"]) for o in options if o["keyword"] == keyword),
        None,
    )


def face_down_keyword(options: list[Json]) -> str:
    """The keyword of `options` that casts the card face down: morph, megamorph or disguise."""
    for option in options:
        if option["keyword"] in FACE_DOWN_KEYWORDS:
            return cast(str, option["keyword"])
    return "Morph"

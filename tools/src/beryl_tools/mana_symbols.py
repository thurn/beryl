"""Mana symbols and activated ability cost text for the oracle exporters."""

from __future__ import annotations

import re
from typing import cast

Json = dict[str, object]

# A card's reference to itself in Oracle text, as "this land": XMage writes the card's name.
SELF_REFERENCE: re.Pattern[str] = re.compile(r" [Tt]his \w+")

# Beryl's colors of mana as XMage's mana symbols.
SYMBOLS: dict[str, str] = {
    "White": "{W}",
    "Blue": "{U}",
    "Black": "{B}",
    "Red": "{R}",
    "Green": "{G}",
    "Colorless": "{C}",
}


def tap_text(ability: Json) -> str | None:
    """The text of a mana ability that costs only tapping its source and makes one kind of
    mana, `{T}: Add` and what it makes, as XMage writes it; None for any other."""
    if ability.get("cost", {}) != {"parts": [{"action": "Tap", "of": "This"}]}:
        return None
    produces = cast(Json, ability["produces"])
    colors = cast(list[str], produces["colors"])
    if len(colors) != 1:
        return None
    return "{T}: Add " + SYMBOLS[colors[0]] * cast(int, produces["amount"])


def has_priced_mana(abilities: list[Json]) -> bool:
    """Whether any mana ability in `abilities` has a mana cost, such as a Signet."""
    return any(
        a["kind"] == "Mana" and bool(cast(Json, a.get("cost", {})).get("mana"))
        for a in abilities
    )


def priced_mana_text(abilities: list[Json], paragraphs: list[str]) -> str | None:
    """The Oracle text prefix of a card's single priced or multi-term mana ability, for XMage's `tapSource`."""
    mana = [a for a in abilities if a["kind"] == "Mana"]
    if len(mana) != 1:
        return None
    produces = cast(Json, mana[0].get("produces", {}))
    has_mana_cost = bool(cast(Json, mana[0].get("cost", {})).get("mana"))
    is_multi_term = cast(int, produces.get("amount", 0)) == 0
    if not (has_mana_cost or is_multi_term):
        return None
    for p in paragraphs:
        if ": Add " in p:
            # XMage writes a card's reference to itself ("this land") as the card's name, so
            # the text that selects the ability stops before it.
            return SELF_REFERENCE.split(p, maxsplit=1)[0].rstrip(".")
    return None


# Counter kinds as their name in a cost's text, where it is not the kind in lower case.
_COUNTER_WORDS: dict[str, str] = {"PlusOne": "+1/+1", "MinusOne": "-1/-1"}


def cost_text(ability: Json, cost: Json, parts: list[Json]) -> str | None:
    """XMage's activation cost prefix, including a colon for a complete cost."""
    keyword = keyword_cost(ability, cost, parts)
    discards_this = [p["action"] for p in parts] == ["Discard"] and parts[0].get(
        "of"
    ) == "This"
    if keyword is not None or discards_this:
        return keyword
    words: list[str] = []
    if "mana" in cost:
        words.append(cast(str, cost["mana"]))
    if {"action": "Tap", "of": "This"} in parts:
        words.append("{T}")
    for part in parts:
        if part["action"] == "Life":
            # CR 119.4: paying life is a cost of its own, written "Pay N life".
            words.append(f"Pay {part['amount']} life")
            continue
        if part["action"] == "ReturnToHand" and part.get("of") == "Chosen":
            return ", ".join([*words, "Return "])
        if part.get("of") != "This":
            return None
        action = part["action"]
        if action == "Tap":
            continue
        if action == "Sacrifice":
            return ", ".join([*words, "Sacrifice"])
        if action == "RemoveCounter":
            kind = cast(str, part["counter"])
            counter = _COUNTER_WORDS.get(kind, kind.lower())
            return ", ".join([*words, f"Remove a {counter} counter"])
        return None
    return ", ".join(words) + ":" if words else None


def keyword_cost(ability: Json, cost: Json, parts: list[Json]) -> str | None:
    """An activated ability's keyword and its cost where its cost is a keyword's (cycling,
    crew, waterbend) or the ability is a keyword's (equip, level up), as its text starts; None for any
    other."""
    if ability.get("channel"):
        return "Channel"
    if ability.get("level_up"):
        # CR 702.87a: "Level up [cost]" means "[Cost]: Put a level counter on this permanent.
        # Activate only as a sorcery."
        return f"Level up {cost.get('mana', '')}"
    actions = [p["action"] for p in parts]
    instructions = cast(list[Json], ability.get("instructions", []))
    if ability.get("cycling") or (
        actions == ["Discard"] and parts[0].get("of") == "This"
    ):
        # CR 702.29a: "Cycling [cost]" means "[Cost], Discard this card: Draw a card."
        draws = [i["kind"] for i in instructions] == ["Draw"]
        return "Cycling" if draws and instructions[0].get("count") == 1 else None
    if len(parts) == 1 and "total_power" in parts[0]:
        # CR 702.122a: "Crew N" means "Tap any number of other untapped creatures you control
        # with total power N or greater: This permanent becomes an artifact creature until end
        # of turn."
        return f"Crew {parts[0]['total_power']}"
    kinds = [i["kind"] for i in instructions]
    if not parts and kinds == ["Attach"] and instructions[0].get("objects") == "This":
        # CR 702.6a: "Equip [cost]" means "[Cost]: Attach this permanent to target creature
        # you control. Activate only as a sorcery."
        return f"Equip {cost.get('mana', '')}"
    if any("for_generic" in p for p in parts):
        # Waterbend {N}: each permanent tapped for it pays for {1}.
        return f"waterbend {cost.get('mana', '')}"
    return None

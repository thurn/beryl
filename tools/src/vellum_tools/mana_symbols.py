"""Mana symbols and activated ability cost text for the oracle exporters."""

from __future__ import annotations

import re
from typing import cast

Json = dict[str, object]

# A card's reference to itself in Oracle text, as "this land": XMage writes the card's name.
SELF_REFERENCE: re.Pattern[str] = re.compile(r" [Tt]his \w+")

# Vellum's colors of mana as XMage's mana symbols.
SYMBOLS: dict[str, str] = {
    "White": "{W}",
    "Blue": "{U}",
    "Black": "{B}",
    "Red": "{R}",
    "Green": "{G}",
    "Colorless": "{C}",
}

COUNTED_MANA: re.Pattern[str] = re.compile(r"(\{[WUBRGC]\}) for each .+")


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


#: The keyword a boast, exhaust or power-up ability is written with before its cost in Oracle
#: text, by the ability's `limit` fact.
LIMIT_KEYWORDS = {"Boast": "Boast", "Exhaust": "Exhaust", "PowerUp": "Power-up"}


def limit_prefix(ability: Json) -> str:
    """The keyword and dash before an ability's cost in its Oracle paragraph, as "Boast — ",
    or nothing for an ability without one."""
    keyword = LIMIT_KEYWORDS.get(cast(str, ability.get("limit", "")))
    return f"{keyword} \u2014 " if keyword else ""


#: A flavor word or ability word and its dash at the start of an Oracle paragraph, as
#: "Search the Room — " (CR 207.2c): words without a mana symbol or colon.
WORD_PREFIX: re.Pattern[str] = re.compile(r"[^{}:\u2014]+ \u2014 ")


def word_prefix(paragraph: str, start: str) -> str | None:
    """The flavor or ability word, without its dash, written before `start` at the start of
    `paragraph`, as "Search the Room" in "Search the Room — {5}{U}: Roll a d20.", or None
    where `paragraph` does not start so."""
    prefix = WORD_PREFIX.match(paragraph)
    if prefix is None or not paragraph[prefix.end() :].startswith(start):
        return None
    return prefix.group()[: -len(" \u2014 ")]


def removes_counter(cost: Json) -> bool:
    """Whether a mana ability's `cost` is removing a counter from its source, with or without
    {T}, and no mana."""
    parts = cast(list[Json], cost.get("parts", []))
    actions = sorted(cast(str, p["action"]) for p in parts if p.get("of") == "This")
    return (
        not cost.get("mana")
        and len(actions) == len(parts)
        and actions in (["RemoveCounter"], ["RemoveCounter", "Tap"])
    )


def untapped_counter_mana(abilities: list[Json]) -> bool:
    """Whether a mana ability costs only removing a counter from its source, as Pentad Prism's
    does, so the trace records its mana but no tap of it."""
    tap = {"action": "Tap", "of": "This"}
    return any(
        a["kind"] == "Mana"
        and removes_counter(cast(Json, a.get("cost", {})))
        and tap not in cast(list[Json], cast(Json, a.get("cost", {})).get("parts", []))
        for a in abilities
    )


def priced_ability_text(ability: Json, paragraphs: list[str]) -> str | None:
    if ability["kind"] != "Mana":
        return None
    cost = cast(Json, ability.get("cost", {}))
    parts = cast(list[Json], cost.get("parts", []))
    tap = {"action": "Tap", "of": "This"}
    sacrifice = {"action": "Sacrifice", "of": "This"}
    # "{T}, Remove a mining counter from this land:" has no mana, but each activation spends a
    # counter, so XMage is told which ability to activate as for a mana price.
    removes = removes_counter(cost)
    if not cost.get("mana") and not removes:
        return None
    if not removes and parts not in ([tap], [tap, sacrifice]):
        return None
    prefix = cost_text(ability, cost, parts)
    if prefix is None:
        return None
    pattern = re.escape(prefix)
    if sacrifice in parts or removes:
        pattern += r" (from )?this \w+:"
    produces = cast(Json, ability["produces"])
    colors = cast(list[str], produces["colors"])
    amount = cast(int, produces["amount"])
    start = " Add "
    if amount and len(colors) == 1:
        start += SYMBOLS[colors[0]] * amount
    elif amount == 1 and set(colors) == set(SYMBOLS) - {"Colorless"}:
        start += "one mana of any color"
    keyword = limit_prefix(ability)
    matches = [
        p[len(keyword) :]
        for p in paragraphs
        if p.startswith(keyword)
        and re.match(pattern + re.escape(start), p[len(keyword) :])
    ]
    if len(matches) != 1:
        return None
    return matches[0].split(".")[0]


def priced_made_text(
    abilities: list[Json], paragraphs: list[str], made: list[Json]
) -> str | None:
    """Select a priced ability whose Oracle production matches the recorded mana."""
    if not made or any(m["restricted"] for m in made):
        return None
    symbols = sorted(
        SYMBOLS[cast(str, m["color"])]
        for m in made
        for _ in range(cast(int, m.get("amount", 1)))
    )
    matches = []
    for ability in abilities:
        text = priced_ability_text(ability, paragraphs)
        if text is None:
            continue
        production = text.partition(": Add ")[2]
        counted = COUNTED_MANA.fullmatch(production)
        if counted:
            # The oracle calculates the amount when the ability resolves.
            if set(symbols) == {counted[1]}:
                matches.append(text)
        elif production == "one mana of any color":
            if len(symbols) == 1 and symbols[0] != "{C}":
                matches.append(text)
        else:
            options = production.replace(" or ", ",").split(",")
            if any(
                sorted(re.findall(r"\{[^{}]+\}", option)) == symbols
                for option in options
            ):
                matches.append(text)
    return matches[0] if len(matches) == 1 else None


def made_for_taps(taps: list[str], mana: list[Json]) -> list[list[Json]]:
    """Group production by tap. For repeated names, each earlier tap takes one entry."""
    remaining = list(mana)
    result: list[list[Json]] = []
    for i, source in enumerate(taps):
        matching = [m for m in remaining if m["source"] == source]
        if source in taps[i + 1 :]:
            matching = matching[:1]
        for made in matching:
            remaining.remove(made)
        result.append(matching)
    return result


# Counter kinds as their name in a cost's text, where it is not the kind in lower case.
_COUNTER_WORDS: dict[str, str] = {"PlusOne": "+1/+1", "MinusOne": "-1/-1"}

# How many counters a cost removes, as Oracle text spells the number.
_NUMBER_WORDS: tuple[str, ...] = tuple(
    "zero one two three four five six seven eight nine ten eleven twelve".split()
)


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
        if part["action"] == "Sacrifice" and part.get("of") == "Chosen":
            # "Sacrifice a creature", whose noun the text goes on with.
            return ", ".join([*words, "Sacrifice "])
        if part.get("of") != "This":
            return None
        action = part["action"]
        if action == "Tap":
            continue
        if action == "Sacrifice":
            return ", ".join([*words, "Sacrifice"])
        if action == "Exile":
            # "Exile this card from your graveyard", as the card's text goes on.
            return ", ".join([*words, "Exile"])
        if action == "RemoveCounter":
            kind = cast(str, part["counter"])
            counter = _COUNTER_WORDS.get(kind, kind.lower())
            return ", ".join([*words, f"Remove a {counter} counter"])
        if action == "RemoveCounters":
            # "Remove two +1/+1 counters from this creature", the count spelled out.
            kind = cast(str, part["counter"])
            counter = _COUNTER_WORDS.get(kind, kind.lower())
            count = _NUMBER_WORDS[cast(int, part["count"])]
            return ", ".join([*words, f"Remove {count} {counter} counters"])
        return None
    return ", ".join(words) + ":" if words else None


def keyword_cost(ability: Json, cost: Json, parts: list[Json]) -> str | None:
    """An activated ability's keyword and its cost where its cost is a keyword's (cycling,
    crew, waterbend) or the ability is a keyword's (equip, reconfigure, level up, encore), as its text starts; None for any
    other."""
    if ability.get("channel"):
        return "Channel"
    if ability.get("special_action") == "Plot":
        # CR 702.170a: "Plot [cost]" is the special action of exiling this card for its cost.
        return f"Plot {cost.get('mana', '')}"
    if ability.get("special_action"):
        # CR 702.143a: foretell's special action costs {2}, which its line doesn't print: the
        # line's cost is the foretold card's, so only the keyword names it.
        return cast(str, ability["special_action"])
    if ability.get("graveyard_keyword"):
        # CR 702.84a, 702.128a, 702.129a: "Unearth [cost]", "Embalm [cost]" and "Eternalize
        # [cost]" are activated abilities of a graveyard card, named by the keyword.
        return f"{ability['graveyard_keyword']} {cost.get('mana', '')}"
    if ability.get("reconfigure"):
        # CR 702.151a: "Reconfigure [cost]" represents two activated abilities, "[Cost]:
        # Attach this permanent to another target creature you control" and "[Cost]: Unattach
        # this permanent", which name the keyword, not equip.
        return f"Reconfigure {cost.get('mana', '')}"
    if ability.get("craft"):
        # CR 702.167a: "Craft with [materials] [cost]" means "[Cost], Exile this permanent,
        # Exile [materials] ...: Return this card to the battlefield transformed".
        return f"Craft {cost.get('mana', '')}"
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
    if ability.get("tap_keyword"):
        # CR 702.171a and CR 702.184a: "Saddle N" taps creatures as crew's cost does, and
        # "Station" taps one creature; each line is named by its keyword.
        return cast(str, ability["tap_keyword"])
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
    if (
        actions == ["Exile"]
        and parts[0].get("of") == "This"
        and kinds == ["CreateCopies", "Modify", "ChangeRule", "Delay"]
    ):
        # CR 702.141a: "Encore [cost]" means "[Cost], Exile this card from your graveyard: For
        # each opponent, create a token that's a copy of this card ..."
        return f"Encore {cost.get('mana', '')}"
    if any("for_generic" in p for p in parts):
        # Waterbend {N}: each permanent tapped for it pays for {1}.
        return f"waterbend {cost.get('mana', '')}"
    return None

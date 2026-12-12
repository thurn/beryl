"""Which of a card's abilities the Forge harness activates: the text that picks it out of
Forge's descriptions of the card's abilities."""

from __future__ import annotations

import re
from typing import cast

from .card_facts import Cards, Unsupported
from .mana_symbols import cost_text, keyword_cost, limit_prefix, word_prefix

JsonObject = dict[str, object]

# How many words of an ability's effect pick it out of Forge's description, which Forge builds
# from the card's text: enough to tell a card's abilities apart.
EFFECT_WORDS = 3

# Where an effect's words stop: at the end of its first clause, or at the card's reference to
# itself, which Forge writes as the card's name.
EFFECT_END: re.Pattern[str] = re.compile(r"[.,(]| this \w+")


def ability_selector(cards: Cards, card: str, how: str, index: int) -> str:
    """Text that picks the ability a scenario activates out of Forge's descriptions of the
    card's abilities, which the harness matches by containment: a loyalty ability's loyalty
    change (CR 606.4), a keyword ability's keyword, and any other activated ability the first
    words of its effect in its paragraph of Oracle text, from which Forge builds its
    description."""
    ability = cards.ability(card, how, index)
    if ability is None:
        raise Unsupported("an ability the scenario's card descriptions do not list")
    cost = cast(JsonObject, ability.get("cost", {}))
    parts = cast(list[JsonObject], cost.get("parts", []))
    if ability["kind"] == "Loyalty":
        amount = cast(int, parts[0]["amount"])
        return f"+{amount}:" if amount > 0 else f"{amount}:"
    if ability["kind"] == "Mana":
        # One only activated at priority, by its first cost part, or a land's, "{T}: Add {G}".
        text = (
            cards.instant_mana_text(card, how, index)
            or cards.tap_mana_text(card, how, index)
            or cards.priced_activation_text(card, how, index)
        )
        if text is None:
            raise Unsupported("a mana ability the exporter cannot select")
        return text
    if ability["kind"] != "Activated":
        raise Unsupported("activating an ability that is not an activated ability")
    keyword = keyword_cost(ability, cost, parts)
    if keyword is not None and keyword.startswith("Encore"):
        # Forge activates encore, but its declaration of attackers never completes once the
        # copy must attack: the harness loops until Java runs out of memory.
        raise Unsupported("an encore copy's requirement to attack, which hangs Forge")
    if ability.get("reconfigure"):
        # Forge describes reconfigure's two abilities as "Reconfigure {2}: Attach" and
        # "Reconfigure {2}: Unattach".
        return f": {ability['reconfigure']}"
    if keyword is not None:
        # Forge's description of a keyword ability names the keyword.
        return keyword.split(" ")[0].capitalize()
    text = cost_text(ability, cost, parts)
    if text is None:
        raise Unsupported("an activated ability of a cost the exporter cannot write")
    # A boast, exhaust or power-up ability's paragraph starts with its keyword.
    keyword = limit_prefix(ability)
    written = [
        p[len(keyword) :]
        for p in cards.paragraphs(cards.written_on(card, how))
        if p.startswith(keyword + text)
    ] + [
        # A flavor or ability word before the cost, as "Search the Room — {5}{U}:".
        p[len(word) + len(" \u2014 ") :]
        for p in cards.paragraphs(cards.written_on(card, how))
        if not keyword and (word := word_prefix(p, text))
    ]
    if len(written) != 1:
        raise Unsupported("an activated ability not found by its cost in Oracle text")
    effect = written[0].partition(": ")[2]
    if effect.startswith("This "):
        # Forge writes the card's name where the effect starts "This land becomes ...", and
        # its description starts with the cost, which only this paragraph has.
        return text
    words = EFFECT_END.split(effect, maxsplit=1)[0].split()[:EFFECT_WORDS]
    if not words:
        raise Unsupported("an activated ability whose effect starts with its card")
    return " ".join(words)

"""Oracle scenarios that choose at random among several cards, as Crabomination's "a card at
random from their graveyard". Vellum, XMage and Forge each draw from their own random source, so
the card each exiles differs, and no command replays Vellum's draw. Both exporters refuse such a
scenario, and play the ones where every zone has at most one card to choose among."""

from __future__ import annotations

from typing import cast

from .card_facts import Cards, Json, Unsupported


def refuse_random_choices(cards: Cards, setup: Json) -> None:
    """Refuses a scenario with a card that chooses at random when a player starts with two or
    more cards in their hand or in their graveyard (the zones such a choice is made from).
    """
    players = cast(list[Json], setup["players"])
    named = {
        cast(str, card)
        for player in players
        for zone in ("hand", "battlefield", "library", "graveyard", "exile")
        for entry in cast(list[object], player.get(zone, []))
        for card in [entry["card"] if isinstance(entry, dict) else entry]
    }
    if not any(cards.instruction(name, "ChooseAtRandom") for name in named):
        return
    if any(
        len(cast(list[object], player.get(zone, []))) >= 2
        for player in players
        for zone in ("hand", "graveyard")
    ):
        raise Unsupported("a random choice among several cards")

"""Casts the XMage exporter makes with an ability of the card itself, from the graveyard or
exile: flashback and a foretold card's "Foretell {cost}"."""

from __future__ import annotations

import re
from typing import TYPE_CHECKING, cast

from .card_facts import Json, Unsupported
from .xmage_java import java_string

if TYPE_CHECKING:
    from .xmage import Exporter
    from .xmage_trace import Position


def foretold(ex: Exporter, action: Json, p: Position) -> None:
    """Casts a foretold card from exile for its foretell cost, which XMage activates as the
    card's "Foretell {cost}" ability (it is a spell ability that works from exile once the
    card is foretold). Its targets follow in the target queue."""
    who = ex.player(action["player"])
    card = cast(str, action["card"])
    found = re.search(r"Foretell (\{[^\s(]*)", ex.faces.oracle.get(card, ""))
    if found is None or p.stack:
        raise Unsupported(f"foretold cast of {card} without a foretell cost")
    ex.prepare(who, p, starts=True)
    ex.pay(who, p, None)
    text = java_string(f"Foretell {found.group(1)}")
    ex.emit(f"activateAbility({ex.at(p)}, {who}, {text});")


def flashback(ex: Exporter, action: Json, p: Position, face: str) -> None:
    """Casts a card with flashback for its mana cost (Snapcaster Mage) from its owner's
    graveyard, which XMage activates as the card's "Flashback {cost}" ability. A split card's
    `face` is the half cast, whose own cost names the ability. Its targets follow in the
    target queue. Onto a stack, it is unsupported: the ability that granted flashback
    resolved in the same Vellum action as what put it there, where XMage's commands resolve
    one object at a time."""
    who = ex.player(action["player"])
    card = cast(str, action["card"])
    if action["costs"]:
        raise Unsupported(f"flashback of {card} with a casting option")
    if p.stack:
        raise Unsupported(f"flashback of {card} onto a stack")
    text = java_string(f"Flashback {ex.faces.mana_cost[face]}")
    ex.prepare(who, p, starts=True)
    ex.pay(who, p, None)
    ex.emit(f"activateAbility({ex.at(p)}, {who}, {text});")

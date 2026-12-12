"""The XMage exporter's answers to a choice of costs that XMage asks and Vellum settles
itself, as "blight 2 or pay {1}" where only blight can be paid."""

from __future__ import annotations

from typing import TYPE_CHECKING, cast

from .card_facts import Json

if TYPE_CHECKING:
    from .xmage import Exporter
    from .xmage_trace import Position


def settled_blight(exporter: Exporter, action: Json, p: Position) -> None:
    """XMage's `OrCost` asks "Blight N or pay {M}?" wherever a creature can be blighted, and
    Vellum asks only where both can be paid: where it did not ask, it blighted, so answer yes.
    Its own answer, where it asked, follows the cast."""
    card, face = cast(str, action["card"]), cast(int, action["face"])
    if (
        not exporter.cards.blight_first(card, face)
        or p.creatures[cast(int, action["player"])] == 0
    ):
        return
    who = exporter.player(action["player"])
    at = exporter.index + 1
    while at < len(exporter.actions) and exporter.actions[at]["action"] == "Answer":
        if exporter.trace[at].kind == "Priority":
            break
        if exporter.trace[at].purpose == "cost-choice":
            return
        at += 1
    exporter.emit(f"setChoice({who}, true);")

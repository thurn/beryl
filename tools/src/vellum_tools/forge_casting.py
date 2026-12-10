"""How the Forge exporter names the casting options a cast pays."""

from __future__ import annotations

from typing import cast

from .casting_facts import GRANTED_RETRACE
from .card_facts import Cards, ESCAPE, FREE, Unsupported


def casting_option(cards: Cards, card: str, costs: int, face: int = 0) -> str:
    """The casting option(s) a Cast's `costs` pays, as the text that names them in Forge:
    its keyword, which is an alternative cost's name and an optional cost's type there.
    Multiple distinct kickers are named `Kicker1`, `Kicker2`, or `Kicker1,Kicker2` in face
    order."""
    if costs == FREE:
        # A rule grants this payment independently of the cast face's options.
        return "WithoutManaCost"
    if costs == ESCAPE:
        return "Escape"
    if costs == GRANTED_RETRACE:
        # Forge names the retrace an effect grants as it names a printed one.
        return "Retrace"
    all_options = cards.casting(card, face)
    selected = [o for o in all_options if costs & (1 << cast(int, o["bit"]))]
    known_mask = sum(1 << cast(int, o["bit"]) for o in selected)
    if not selected or known_mask != costs:
        raise Unsupported("paying more than one casting option, or one not described")
    if len(selected) > 1 and any(o["alternative"] for o in selected):
        raise Unsupported("paying more than one casting option, or one not described")
    kicker_bits = [cast(int, o["bit"]) for o in all_options if o["keyword"] == "Kicker"]
    names: list[str] = []
    for o in selected:
        keyword = cast(str, o["keyword"])
        if keyword == "Kicker" and len(kicker_bits) > 1:
            index = kicker_bits.index(cast(int, o["bit"])) + 1
            names.append(f"Kicker{index}")
        elif o.get("conditional", False):
            names.append("ConditionalAlternative")
        else:
            names.append(keyword)
    return ",".join(names)

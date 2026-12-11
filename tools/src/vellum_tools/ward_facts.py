"""Facts about ward-like triggered abilities, apart from `card_facts` to keep it short."""

from __future__ import annotations

from typing import cast

Json = dict[str, object]


def counters_unless_mana(ability: Json, instruction: Json) -> bool:
    """Whether `instruction` is the "unless its controller pays {N}" of a triggered ability
    that counters what targeted its source: ward's effect written out, as Frost Titan's.
    """
    return (
        ability["kind"] == "Triggered"
        and instruction["kind"] == "Unless"
        and "mana" in cast(Json, instruction.get("cost", {}))
        and cast(str, instruction.get("player", "")).startswith(
            "ControllerOf TriggeredOn"
        )
    )

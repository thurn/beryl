"""The XMage commands for a spell or ability whose target an effect changes (CR 115.7):
the new target of one that must change, and the old target where no other was legal."""

from __future__ import annotations

from typing import TYPE_CHECKING, cast

from .card_facts import Json, Unsupported
from .xmage_java import java_string
from .xmage_trace import Position, cast_targets

if TYPE_CHECKING:
    from .xmage import Exporter


def target_command(who: str, pick: Json, p: Position, exporter: Exporter) -> str:
    """The `addTarget` that names `pick`, a card or a player."""
    if pick["pick"] == "Player":
        return f"addTarget({who}, {exporter.player(cast(int, pick['player']))});"
    if pick["pick"] != "Card":
        raise Unsupported(f"a new target {pick['pick']} XMage has no name for")
    return f"addTarget({who}, {java_string(p.object_name(cast(str, pick['card'])))});"


def retargets(
    exporter: Exporter, action: Json, p: Position, source: str, who: str
) -> bool:
    """Queues the new target of a spell whose target `source`, resolving, must change
    ("change the target of", a `ChangeTargets` instruction of `ChangeTheTarget`), and says whether it did. XMage's
    `ChooseNewTargetsTargetEffect` with its change forced asks for the new target alone,
    with no question whether to change it."""
    if action.get("purpose", p.purpose) != "change-target" or not exporter.changers:
        return False
    exporter.changers.pop()
    exporter.emit(target_command(who, cast(Json, action["pick"]), p, exporter))
    return True


def unchanged_targets(exporter: Exporter, p: Position) -> None:
    """For each spell that must change a target ("change the target of") and left the stack
    without Vellum asking for the new one, because no other target was legal (CR 115.7a), the
    old target, which XMage asks for and then keeps."""
    names = [cast(str, item["name"]) for item in p.stack if item["spell"]]
    for changer, who in list(exporter.changers):
        if changer in names:
            continue
        exporter.changers.remove((changer, who))
        changed = exporter.targeted.get(changer)
        old = (
            exporter.targeted.get(cast(str, changed["card"]))
            if changed is not None and changed["pick"] == "Card"
            else None
        )
        if old is None:
            raise Unsupported(
                "a target change whose old target the trace does not show"
            )
        exporter.emit(target_command(who, old, p, exporter))


def cast_changer(exporter: Exporter, card: str, who: str) -> None:
    """Notes `card`, cast by `who`, if it must change the target of the spell it targets
    (a `ChangeTargets` instruction of `ChangeTheTarget`), with that spell, for `retargets` and `unchanged_targets`.
    """
    instruction = exporter.cards.instruction(card, "ChangeTargets")
    if instruction is None or instruction.get("change") != "ChangeTheTarget":
        return
    answers = cast_targets(exporter.actions, exporter.trace, exporter.index)
    if answers:
        exporter.targeted[card] = cast(Json, answers[0]["pick"])
    exporter.changers.append((card, who))

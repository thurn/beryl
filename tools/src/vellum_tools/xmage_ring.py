"""The XMage test lines for the Ring tempting a player (CR 701.54): each player's emblem named
The Ring and Ring-bearer as a scenario starts, and the assertions that read them."""

from __future__ import annotations

from collections.abc import Callable
from typing import cast

from .xmage_java import STEPS, Json, java_string


def ring_setup(
    setup: Json, first_turn: int, player: Callable[[object], str]
) -> list[str]:
    """The lines that give each player their Ring emblem of the setup's level and their
    Ring-bearer as the start step begins. Each level is the emblem's next ability and one
    temptation counted, as XMage counts them, without asking for a Ring-bearer.
    """
    turn = cast(int, setup["turn"]) - first_turn + 1
    step = STEPS[cast(str, setup["step"])]
    lines: list[str] = []
    for seat, p in enumerate(cast(list[Json], setup["players"])):
        level = cast(int, p.get("ring_level", 0))
        bearer = cast("str | None", p.get("ring_bearer"))
        if not level and bearer is None:
            continue
        who = player(seat)
        body = [
            "mage.game.command.emblems.TheRingEmblem ring = "
            f"new mage.game.command.emblems.TheRingEmblem({who}.getId());",
            "game.getState().addCommandObject(ring);",
            f"for (int i = 0; i < {level}; i++) {{",
            "ring.addNextAbility(game);",
            "game.fireEvent(mage.game.events.GameEvent.getEvent("
            "mage.game.events.GameEvent.EventType.TEMPTED_BY_RING, null, null, "
            f"{who}.getId()));",
            "}",
        ]
        if bearer is not None:
            body.append(
                f"game.getBattlefield().getAllActivePermanents({who}.getId()).stream()"
                f".filter(p -> p.getName().equals({java_string(bearer)})).findFirst()"
                ".orElseThrow().setRingBearer(game, true);"
            )
        lines.append(
            f'runCode("give the Ring", {turn}, PhaseStep.{step}, {who}, '
            f"(info, player, game) -> {{ {' '.join(body)} }});"
        )
    return lines


def ring_assertion(a: Json, who: str, name: str | None) -> str:
    """The XMage assertion of a `RingLevel` or `RingBearer` assertion about the player `who`.
    `name` is the expected Ring-bearer's name as a Java string, or None for no Ring-bearer.
    """
    if a["assert"] == "RingLevel":
        # XMage counts every temptation; the emblem stops gaining abilities at four.
        count_of = f"mage.watchers.common.TemptedByTheRingWatcher.getCount({who}.getId(), game)"
        return f'org.junit.Assert.assertEquals("ring level", {a["level"]}, Math.min(4, {count_of}))'
    bearer = f"java.util.Optional.ofNullable({who}.getRingBearer(game))"
    expected = name if name is not None else '"none"'
    return (
        f'org.junit.Assert.assertEquals("ring-bearer", {expected}, '
        f'{bearer}.map(p -> p.getName()).orElse("none"))'
    )

"""The XMage test lines that set the setup's day or night and each player's speed as the
start step begins (`xmage_java.at_start`)."""

from __future__ import annotations

from collections.abc import Callable
from typing import cast

from .xmage_java import STEPS, Json


def day_night_setup(setup: Json, first_turn: int) -> list[str]:
    """The line that gives XMage the setup's day or night, if it has one. XMage plays the turns
    before the start, which may change day and night, so it is set as the start step begins.
    """
    day_night = setup.get("day_night")
    if day_night is None:
        return []
    turn = cast(int, setup["turn"]) - first_turn + 1
    daytime = "true" if day_night == "day" else "false"
    return [
        f'runCode("make it {day_night}", {turn}, PhaseStep.{STEPS[cast(str, setup["step"])]}, '
        f"playerA, (info, player, game) -> game.setDaytime({daytime}));"
    ]


def speed_setup(
    setup: Json, first_turn: int, player: Callable[[int], str]
) -> list[str]:
    """The lines that give each player of the setup their speed, if one has any. XMage has no
    way to set a speed: a player's first speed is 1 (`initSpeed`) and each increase adds one.
    XMage plays the turns before the start, in which a start your engines! permanent may
    already have given its controller speed 1, so it is set as the start step begins.
    """
    lines = []
    turn = cast(int, setup["turn"]) - first_turn + 1
    step = STEPS[cast(str, setup["step"])]
    for seat, each in enumerate(cast(list[Json], setup["players"])):
        speed = cast(int, each.get("speed", 0))
        if speed == 0:
            continue
        who = player(seat)
        lines.append(
            f'runCode("{who} has speed {speed}", {turn}, PhaseStep.{step}, playerA, '
            f"(info, player, game) -> {{ mage.players.Player p = game.getPlayer({who}.getId()); "
            f"p.initSpeed(game); while (p.getSpeed() < {speed}) {{ p.increaseSpeed(game); }} }});"
        )
    return lines

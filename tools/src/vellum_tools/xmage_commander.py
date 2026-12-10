"""XMage's side of N-seat and Commander scenarios (docs/engine-architecture.md, section 17.2).

A scenario of 2 to 6 seats is played as XMage's `CommanderFreeForAll` game type when its format is
`Commander`, and as a free-for-all otherwise. XMage names its players `playerA` to `playerF`, and
the setup's active seat is `playerA` because XMage's turn 1 is the setup's turn. The seats after
it keep their turn order, which XMage plays from `playerA` back through the last player
it created (`player_name`).

`VellumScenarioTest` reads the number of seats and the format from the `@Seats` annotation on a
generated test method (`seats_annotation`)."""

from __future__ import annotations

from collections.abc import Callable
from typing import cast

from .card_facts import Json, Unsupported

PLAYERS = ("playerA", "playerB", "playerC", "playerD", "playerE", "playerF")
# The life total each player starts a Commander game with (CR 903.7), which XMage's
# `CommanderFreeForAll` also starts them at.
COMMANDER_LIFE = 40
STANDARD_LIFE = 20
# The purpose of the question whether to put a commander into the command zone from a graveyard
# or exile (CR 903.9a), which XMage asks as a yes/no question when the commander would move.
COMMAND_ZONE = "command-zone"


def seat_count(setup: Json) -> int:
    return max(2, len(cast(list[Json], setup.get("players", []))))


def is_commander(setup: Json) -> bool:
    return setup.get("format") == "Commander"


def player_name(seat: int, active: int, seats: int) -> str:
    """The XMage player of `seat`: the active seat is `playerA`, and the others follow in turn
    order. XMage plays its players in the order A, then the last one it created, and so on back
    to B ("Player order: A -> D -> C -> B" in its own multiplayer test bases), so the seat that
    plays after the active one is the last player, not `playerB`."""
    return PLAYERS[(active - seat) % seats]


def opponent(setup: Json, player: Callable[[object], str], seat: int) -> str:
    """The XMage player of `seat`'s one opponent: only a two-player game has one."""
    if seat_count(setup) != 2:
        raise Unsupported("a decision about the opponent among more than two players")
    return player(1 - seat)


def names(setup: Json) -> list[str]:
    """Every XMage player of the scenario, in turn order starting at the active seat."""
    return list(PLAYERS[: seat_count(setup)])


def start_life(setup: Json) -> int:
    return COMMANDER_LIFE if is_commander(setup) else STANDARD_LIFE


def seats_annotation(setup: Json) -> str | None:
    """The annotation `VellumScenarioTest` reads to build the game: None for the two-player
    game it builds without one."""
    seats = seat_count(setup)
    commander = is_commander(setup)
    if seats == 2 and not commander:
        return None
    return f"@Seats(value = {seats}, commander = {str(commander).lower()})"


def first_draw_lines(setup: Json) -> list[str]:
    """The command that skips the active player's draw in XMage's first turn, where XMage must
    skip it. XMage's free-for-all games don't skip it (CR 103.8c: "In all other multiplayer
    games, no player skips the draw step of their first turn"), while a Vellum setup that starts
    after the draw step has already passed it. XMage's duel skips that draw itself (CR
    103.8a)."""
    if seats_annotation(setup) is None or setup["step"] in ("Untap", "Upkeep", "Draw"):
        return []
    return [
        'runCode("skip the setup turn\'s draw", 1, PhaseStep.UPKEEP, playerA, '
        "(info, player, game) -> game.getState().getTurnMods().add("
        "new mage.game.turn.TurnMod(player.getId()).withSkipStep(PhaseStep.DRAW)));"
    ]


def setup_lines(
    setup: Json, who: Callable[[int], str], quote: Callable[[str], str]
) -> list[str]:
    """The commands that place each player's command zone and Commander facts. XMage's test API
    can put a commander in the command zone, and nothing else: a commander that starts in
    another zone, a commander's tax and the damage a player has taken from one have no setup
    command, so those scenarios are unsupported (data/oracle-exporter-gaps.json)."""
    if not is_commander(setup):
        return []
    lines: list[str] = []
    for seat, p in enumerate(cast(list[Json], setup["players"])):
        command = cast(list[str], p.get("command", []))
        commander = cast("str | None", p.get("commander"))
        if commander is not None and commander not in command:
            raise Unsupported(
                f"a commander that starts outside the command zone ({commander})"
            )
        if p.get("commander_casts"):
            raise Unsupported("a commander that has already been cast")
        if p.get("commander_damage"):
            raise Unsupported("a player who starts with commander damage")
        lines += [
            f"addCard(Zone.COMMAND, {who(seat)}, {quote(card)});" for card in command
        ]
    return lines


def command_zone_answer(who: str, pick: Json) -> str:
    """The answer to the question of a commander in a graveyard or exile: XMage asks the owner
    "Move commander to command zone instead?" as a yes/no choice (CR 903.9a)."""
    what = pick["pick"]
    if what not in ("Yes", "No"):
        raise Unsupported(f"answering the command zone question with {what}")
    return f"setChoice({who}, {'true' if what == 'Yes' else 'false'});"


def attack_target(
    action: Json,
    player: Callable[[object], str],
    quote: Callable[[str], str],
    object_name: Callable[[str], str],
    seats: int,
) -> str:
    """The defender XMage's `TargetDefender` question is answered with, for Vellum's answer to
    an attack target question: the named player, the named permanent, or in a two-player game
    the defending player, the only opponent."""
    pick = cast(Json, action["pick"])
    what = pick["pick"]
    if what == "Player":
        return player(pick["player"])
    if what == "Card":
        return quote(object_name(cast(str, pick["card"])))
    if what == "DefendingPlayer" and seats == 2:
        return player(1 - cast(int, action["player"]))
    raise Unsupported(f"an attack target answered with {what} among {seats} players")


def commander_assertion(
    a: Json, player: Callable[[object], str], quote: Callable[[str], str]
) -> str | None:
    """The XMage assertion of a Commander fact of the final state, or None for another one:
    how many cards a player's command zone holds, the damage a player took from a seat's
    commander, and whether the player has left the game (CR 800.4)."""
    what = cast(str, a["assert"])
    if what == "Count" and a["zone"] == "Command":
        card = cast("str | None", a.get("card"))
        name = "null" if card is None else quote(card)
        return f"assertCommandCount({player(a['player'])}, {name}, {a['count']})"
    if what == "CommanderDamage":
        victim, owner = player(a["victim"]), player(a["commander"])
        return f"assertCommanderDamage({victim}, {owner}, {a['damage']})"
    if what == "Left":
        return f"assertLeftGame({player(a['player'])}, {str(a['left']).lower()})"
    return None

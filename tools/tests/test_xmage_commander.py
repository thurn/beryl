"""The XMage exporter on N-seat Commander scenarios, as `vellum_scenario dump` writes them."""

import copy
from typing import cast

import pytest

from vellum_tools import (
    card_facts,
    card_store,
    xmage_commander,
    xmage_export,
    xmage_java,
)

COMMANDER = "Adeline, Resplendent Cathar"
KNOWN: set[str] = {COMMANDER, "Plains"}
Json = dict[str, object]


def player(*, command: tuple[str, ...] = (), life: int = 40) -> Json:
    entry: Json = {
        "life": life,
        "hand": [],
        "battlefield": [],
        "graveyard": [],
        "exile": [],
        "library": ["Plains"],
    }
    if command:
        entry["commander"] = command[0]
        entry["command"] = list(command)
    return entry


def position(turn: int = 1, step: str = "PrecombatMain") -> Json:
    return {
        "turn": turn,
        "step": step,
        "active": 2,
        "decider": 2,
        "kind": "Priority",
        "stack": [],
        "flips": [],
        "taps": [],
        "forced": [],
    }


def assertion(**fields: object) -> Json:
    return {"action": "Assert", "assertion": fields}


def pod() -> Json:
    """A four-seat Commander game in which seat 2 is active, with each seat's commander in the
    command zone, and the final facts a snapshot of it holds."""
    actions = [
        assertion(**{"assert": "Life", "player": 0, "life": 21}),
        assertion(
            **{
                "assert": "Count",
                "player": 1,
                "zone": "Command",
                "card": COMMANDER,
                "count": 1,
            }
        ),
        assertion(
            **{"assert": "CommanderDamage", "victim": 0, "commander": 2, "damage": 19}
        ),
        assertion(**{"assert": "Left", "player": 3, "left": True}),
    ]
    return {
        "card": COMMANDER,
        "name": "A four-seat Commander game",
        "setup": {
            "seed": 0,
            "turn": 3,
            "active": 2,
            "step": "PrecombatMain",
            "format": "Commander",
            "players": [player(command=(COMMANDER,)) for _ in range(4)],
        },
        "actions": actions,
        "trace": [position(turn=3) for _ in actions],
        "cards": {},
    }


def export(entry: Json) -> xmage_java.Export:
    faces = xmage_java.Faces.load(card_store.STORE)
    (result,) = xmage_export.export_all([entry], faces, KNOWN)
    return result


def test_seats_are_xmage_players_in_xmages_turn_order_from_the_active_seat() -> None:
    names = [xmage_commander.player_name(seat, 2, 4) for seat in range(4)]
    assert names == ["playerC", "playerB", "playerA", "playerD"]


def test_a_four_seat_commander_game_is_set_up_and_its_final_state_asserted() -> None:
    result = export(pod())
    assert result.unsupported is None, result.unsupported
    lines = result.body
    for name in xmage_commander.PLAYERS[:4]:
        assert f"removeAllCardsFromLibrary({name});" in lines
        assert f'addCard(Zone.COMMAND, {name}, "{COMMANDER}");' in lines
    # XMage's Commander game starts every player at 40 life, as Vellum's does.
    assert not any(line.startswith("setLife") for line in lines)
    joined = "\n".join(lines)
    assert "assertLife(playerC, 21)" in joined
    assert f'assertCommandCount(playerB, "{COMMANDER}", 1)' in joined
    assert "assertCommanderDamage(playerC, playerA, 19)" in joined
    assert "assertLeftGame(playerD, true)" in joined
    assert result.seats == "@Seats(value = 4, commander = true)"
    java = xmage_java.render_class(COMMANDER, [result])
    assert "    @Seats(value = 4, commander = true)\n" in java


@pytest.mark.parametrize(
    ("step", "skipped"), [("PrecombatMain", True), ("Upkeep", False)]
)
def test_a_free_for_all_skips_the_draw_its_setup_has_already_passed(
    step: str, skipped: bool
) -> None:
    """XMage's free-for-all games draw on the first turn (CR 103.8c), so a setup that starts
    after the draw step skips XMage's draw, and one that starts before it keeps it."""
    entry = pod()
    setup = cast(Json, entry["setup"])
    setup["step"] = step
    entry["trace"] = [
        position(turn=3, step=step) for _ in cast(list[Json], entry["actions"])
    ]
    joined = "\n".join(export(entry).body)
    assert ("withSkipStep(PhaseStep.DRAW)" in joined) == skipped


def test_a_two_seat_game_has_no_seats_annotation() -> None:
    setup: Json = {"format": "Constructed", "players": [player(), player()]}
    assert xmage_commander.seats_annotation(setup) is None


@pytest.mark.parametrize(
    ("field", "value", "reason"),
    [
        ("commander_casts", 2, "already been cast"),
        ("commander_damage", [{"commander": 1, "damage": 3}], "commander damage"),
    ],
)
def test_what_xmages_setup_cannot_place_is_unsupported(
    field: str, value: object, reason: str
) -> None:
    entry = copy.deepcopy(pod())
    cast(list[Json], cast(Json, entry["setup"])["players"])[1][field] = value
    assert reason in (export(entry).unsupported or "")


def test_a_commander_outside_the_command_zone_is_unsupported() -> None:
    entry = copy.deepcopy(pod())
    seat = cast(list[Json], cast(Json, entry["setup"])["players"])[0]
    seat["command"] = []
    assert "outside the command zone" in (export(entry).unsupported or "")


def test_the_command_zone_question_is_answered_as_xmages_yes_no_choice() -> None:
    assert (
        xmage_commander.command_zone_answer("playerB", {"pick": "Yes"})
        == "setChoice(playerB, true);"
    )
    assert (
        xmage_commander.command_zone_answer("playerB", {"pick": "No"})
        == "setChoice(playerB, false);"
    )


def test_an_attack_on_a_named_player_targets_that_players_xmage_seat() -> None:
    def who(seat: object) -> str:
        return xmage_commander.player_name(cast(int, seat), 2, 4)

    named: Json = {"player": 2, "pick": {"pick": "Player", "player": 0}}
    assert xmage_commander.attack_target(named, who, str, str, 4) == "playerC"
    # "The defending player" names no one among four players.
    ambiguous: Json = {"player": 2, "pick": {"pick": "DefendingPlayer"}}
    with pytest.raises(card_facts.Unsupported, match="among 4 players"):
        xmage_commander.attack_target(ambiguous, who, str, str, 4)

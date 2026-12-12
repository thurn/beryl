import json
import re
from pathlib import Path
from typing import cast

import pytest

from vellum_tools import card_store, forge, oracle_summary, paths
from vellum_tools.card_facts import Cards, ESCAPE, FREE, Unsupported
from vellum_tools.forge_payment import resolve_after_cast, taps

Json = dict[str, object]

FIXTURE: Path = Path(__file__).parent / "fixtures" / "scenarios-forge.json"

Json = dict[str, object]


COMMANDER_FIXTURE: Path = (
    Path(__file__).parent / "fixtures" / "scenarios-forge-commander.json"
)


def commander_pod() -> Json:
    """The four-seat Commander scenario of `COMMANDER_FIXTURE`, exported for Forge."""
    scenarios, skipped = forge.export(
        json.loads(COMMANDER_FIXTURE.read_text()), card_store.STORE
    )
    assert skipped == []
    return scenarios[0]


def dumped() -> list[dict[str, object]]:
    """Three scenarios as `vellum_scenario dump` writes them."""
    return json.loads(FIXTURE.read_text())


def steps(scenario: Json) -> list[Json]:
    return cast(list[Json], scenario["steps"])


def exported() -> dict[str, Json]:
    scenarios, skipped = forge.export(dumped(), card_store.STORE)
    assert skipped == []
    return {str(s["card"]): s for s in scenarios}


def lines(state: object) -> dict[str, str]:
    return dict(line.split("=", 1) for line in str(state).splitlines())


def test_setup_is_a_game_state_with_loyalty_spelled_out() -> None:
    state = lines(exported()["Jace, Vryn's Prodigy"]["state"])
    assert state["turn"] == "1"
    assert state["activeplayer"] == "p0"
    assert state["activephase"] == "MAIN1"
    # Transformed, so its loyalty is Jace, Telepath Unbound's printed 5: GameState gives a
    # permanent only the counters it lists.
    assert (
        state["p0battlefield"]
        == "Jace, Vryn's Prodigy|NoETBTrigs|Transformed|Counters:LOYALTY=5"
    )
    assert state["p1battlefield"] == "Jace, Vryn's Prodigy|NoETBTrigs"
    # Zones are top first in both formats.
    assert state["p0library"] == "Island;Island"
    assert state["p0hand"] == ""


@pytest.mark.parametrize(
    ("kind", "oracle_kind"), [("Burden", "BURDEN"), ("Flying", "Flying")]
)
def test_counter_assertion_is_exported(kind: str, oracle_kind: str) -> None:
    entry = dumped()[2]
    actions = cast(list[Json], entry["actions"])
    assertion = next(
        cast(Json, a["assertion"])
        for a in actions
        if cast(Json, a.get("assertion", {})).get("assert") == "Counters"
    )
    assertion.update(kind=kind, count=2)
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    assert any(
        cast(Json, s.get("assertion", {})).get("kind") == oracle_kind
        and cast(Json, s["assertion"])["count"] == 2
        for s in steps(scenarios[0])
    )


def test_player_counters_are_set_up_and_asserted_for_the_correct_seat() -> None:
    entry = dumped()[2]
    player = cast(list[Json], cast(Json, entry["setup"])["players"])[1]
    player["counters"] = [
        {"kind": "Energy", "count": 3},
        {"kind": "Experience", "count": 2},
    ]
    actions = cast(list[Json], entry["actions"])
    action = next(
        a
        for a in actions
        if cast(Json, a.get("assertion", {})).get("assert") == "Counters"
    )
    action["assertion"] = {
        "assert": "PlayerCounters",
        "player": 1,
        "kind": "Energy",
        "count": 3,
    }
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    state = lines(scenarios[0]["state"])
    assert state["p1counters"] == "ENERGY=3,EXPERIENCE=2"
    assert "p0counters" not in state
    assert {
        "op": "assert",
        "assertion": {
            "assert": "PlayerCounters",
            "player": 1,
            "kind": "ENERGY",
            "count": 3,
        },
    } in steps(scenarios[0])


def test_steps_carry_forge_names() -> None:
    skydiver = steps(exported()["Thieving Skydiver"])
    assert skydiver[0] == {
        "op": "cast",
        "player": 0,
        "card": "Thieving Skydiver",
        "cost": "Kicker",
    }
    ops = [s["op"] for s in skydiver]
    assert ops == ["cast", "answer", "resolve", "assert", "assert", "advance", "assert"]
    assert skydiver[5] == {"op": "advance", "turn": 1, "phase": "END_OF_TURN"}
    # The decision assert, about Vellum's own decision surface, is left out and counted.
    assert exported()["Thieving Skydiver"]["unchecked"] == 1


@pytest.mark.parametrize("stop_early", [True, False])
def test_distinct_type_picks_are_separate_from_ordinary_card_picks(
    stop_early: bool,
) -> None:
    entry = dumped()[0]
    entry.pop("snapshot", None)
    picks = [
        {"pick": "Card", "card": "Gold Myr"},
        {"pick": "Card", "card": "Wetland Sambar"},
    ]
    if stop_early:
        picks.append({"pick": "Done"})
    limit = 3 if stop_early else 2
    entry["actions"] = [
        {"action": "Answer", "kind": "ChooseUpTo", "player": 0, "pick": pick}
        for pick in [{"pick": "Done"}, *picks]
    ]
    entry["trace"] = [
        {"purpose": "search", "flips": []},
        *[
            {"purpose": "take-by-type", "take_by_type_limit": limit, "flips": []}
            for _ in picks
        ],
    ]
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    ordinary, *by_type = steps(scenarios[0])
    assert ordinary["kind"] == "ChooseUpTo"
    assert "limit" not in ordinary
    assert by_type == [
        {
            "op": "answer",
            "kind": "TakeByType",
            "player": 0,
            "purpose": "take-by-type",
            "pick": pick,
            "limit": limit,
        }
        for pick in picks
    ]


def test_spell_resolved_after_its_last_target_before_the_next_assertion() -> None:
    entry = dumped()[0]
    entry["actions"] = [
        {
            "action": "Cast",
            "player": 1,
            "card": "Sink into Stupor",
            "face": 0,
            "costs": 0,
        },
        {
            "action": "Answer",
            "player": 1,
            "kind": "Target",
            "pick": {"pick": "Card", "card": "Ornithopter"},
        },
        {
            "action": "Assert",
            "assertion": {
                "assert": "Controls",
                "player": 0,
                "card": "Ornithopter",
                "count": 0,
            },
        },
        {"action": "Resolve"},
    ]
    trigger = {"name": "Venerated Loxodon", "spell": False, "controller": 0}
    spell = {"name": "Sink into Stupor", "spell": True, "controller": 1}
    priority = {"kind": "Priority", "stack": [trigger], "flips": []}
    entry["trace"] = [
        priority,
        {"kind": "Target", "stack": [trigger, spell], "flips": []},
        priority,
        priority,
    ]
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    replay = steps(scenarios[0])
    assert [action["op"] for action in replay] == [
        "cast",
        "answer",
        "resolve",
        "assert",
        "resolve",
    ]
    assert replay[2] == {"op": "resolve", "stack": 2}
    assert replay[4] == {"op": "resolve"}


def test_spell_resolved_after_its_target_before_a_scripted_resolve() -> None:
    """Vellum resolves a spell cast at a player who could only pass as soon as its target is
    chosen, so the next Resolve resolves what lay under it. Forge still holds the spell, so the
    harness resolves down to the stack Vellum had as the Resolve began."""
    entry = dumped()[0]
    entry["actions"] = [
        {
            "action": "Cast",
            "player": 1,
            "card": "Sink into Stupor",
            "face": 0,
            "costs": 0,
        },
        {
            "action": "Answer",
            "player": 1,
            "kind": "Target",
            "pick": {"pick": "Card", "card": "Ornithopter"},
        },
        {"action": "Resolve"},
    ]
    trigger = {"name": "Venerated Loxodon", "spell": False, "controller": 0}
    spell = {"name": "Sink into Stupor", "spell": True, "controller": 1}
    entry["trace"] = [
        {"kind": "Priority", "stack": [trigger], "flips": []},
        {"kind": "Target", "stack": [trigger, spell], "flips": []},
        {"kind": "Priority", "stack": [trigger], "flips": []},
        {"kind": "Priority", "stack": [], "flips": []},
    ]
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    replay = steps(scenarios[0])
    assert [action["op"] for action in replay] == ["cast", "answer", "resolve"]
    assert replay[2] == {"op": "resolve", "stack": 1}


def test_activations_name_forge_abilities() -> None:
    first = steps(exported()["Jace, Vryn's Prodigy"])[0]
    assert first == {
        "op": "activate",
        "player": 0,
        "card": "Jace, Telepath Unbound",
        "ability": "+1:",
    }


def test_coin_flips_come_from_the_trace() -> None:
    crypt = exported()["Mana Crypt"]
    assert crypt["flips"] == [{"player": 0, "won": False}]
    assert steps(crypt)[2] == {
        "op": "assert",
        "assertion": {"assert": "Life", "player": 0, "life": 17},
    }


def test_die_rolls_come_from_the_trace() -> None:
    entries = dumped()
    crypt = next(e for e in entries if e["card"] == "Mana Crypt")
    trace = cast(list[Json], crypt["trace"])
    roll = {"player": 0, "sides": 20, "result": 15}
    trace[-1]["rolls"] = [roll]
    scenarios, _ = forge.export(entries, card_store.STORE)
    rolls = {str(s["card"]): s.get("rolls") for s in scenarios}
    assert rolls["Mana Crypt"] == [roll]


def test_without_a_trace_flips_are_unknown() -> None:
    entries = [{k: v for k, v in e.items() if k != "trace"} for e in dumped()]
    scenarios, _ = forge.export(entries, card_store.STORE)
    assert all("flips" not in s and "rolls" not in s for s in scenarios)


def test_forge_advances_to_the_snapshot_after_a_silent_turn_change() -> None:
    entry = next(e for e in dumped() if e["card"] == "Thieving Skydiver")
    assertion = {
        "assert": "Count",
        "player": 1,
        "zone": "Hand",
        "card": None,
        "count": 1,
    }
    entry["actions"] = [
        {"action": "Resolve"},
        {"action": "Assert", "assertion": assertion},
    ]
    entry["snapshot"] = 1
    entry["trace"] = [
        {"kind": "Priority", "turn": turn, "step": "PrecombatMain", "flips": []}
        for turn in (1, 2)
    ]
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    assert steps(scenarios[0]) == [
        {"op": "resolve"},
        {"op": "advance", "turn": 2, "phase": "MAIN1"},
        {"op": "assert", "assertion": assertion},
    ]


@pytest.mark.parametrize("remaining", [[], [{"name": "Counterspell"}]])
def test_forge_stops_at_the_recorded_stack_depth_after_a_resolution_choice(
    remaining: list[Json],
) -> None:
    phase: Json = {"turn": 3, "step": "PrecombatMain"}
    actions: list[Json] = [{"action": "Answer"}, {"action": "Assert"}]
    trace: list[Json] = [
        {
            **phase,
            "kind": "ChooseUpTo",
            "stack": [*remaining, {"name": "Flooded Strand"}],
        },
        {**phase, "kind": "Priority", "stack": remaining},
    ]
    assert forge.advance_to_snapshot(phase, actions, trace, 1) == (
        1,
        {"op": "advance", "turn": 3, "phase": "MAIN1", "stack": len(remaining)},
    )


def test_forge_waits_for_resolution_before_explicit_snapshot_assertions() -> None:
    entry = next(e for e in dumped() if e["card"] == "Jace, Vryn's Prodigy")
    activation = cast(list[Json], entry["actions"])[0]
    target_count = {
        "action": "Answer",
        "kind": "TargetCount",
        "player": 0,
        "pick": {"pick": "Number", "n": 1},
    }
    target = {
        "action": "Answer",
        "kind": "Target",
        "player": 0,
        "pick": {"pick": "Card", "card": "Ornithopter"},
        "purpose": "target",
    }
    life = {"assert": "Life", "player": 0, "life": 20}
    assert_life = {"action": "Assert", "assertion": life}
    phase = {"turn": 1, "step": "PrecombatMain", "flips": []}
    priority = {**phase, "kind": "Priority", "stack": []}
    entry["actions"] = [activation, target_count, assert_life, assert_life]
    entry["trace"] = [
        priority,
        {**phase, "kind": "TargetCount", "stack": [{"name": "Jace, Telepath Unbound"}]},
        {**priority, "forced": [target]},
        priority,
    ]
    entry["snapshot"] = 3

    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    replay = steps(scenarios[0])
    assert replay[0]["op"] == "activate"
    assert [step.get("kind") for step in replay[1:3]] == ["TargetCount", "Target"]
    assert replay[3] == {"op": "advance", "turn": 1, "phase": "MAIN1", "stack": 0}
    assert [step["op"] for step in replay[4:]] == ["assert", "assert"]


@pytest.mark.parametrize("stack", [[], [{"name": "Dark Depths"}]])
def test_first_priority_action_records_whether_setup_stack_should_be_empty(
    stack: list[Json],
) -> None:
    entry = dumped()[0]
    entry["trace"] = [{"kind": "Priority", "stack": stack, "flips": [], "forced": []}]
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    assert scenarios[0].get("settle_setup_stack", False) == (not stack)


def test_a_decision_answered_for_a_controlled_player_is_scripted_as_theirs() -> None:
    # While player 1 controls player 0 (CR 724.5), the scenario names player 1 as the one who
    # casts, but Forge gives player 0 a controller of its own, which casts from player 0's hand.
    entry = next(e for e in dumped() if e["card"] == "Thieving Skydiver")
    actions = cast(list[Json], entry["actions"])
    actions[0] = {**actions[0], "player": 1}
    entry["trace"] = [
        {"kind": "Priority", "stack": [], "flips": [], "forced": [], "decides_for": 0}
    ]
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    assert steps(scenarios[0])[0]["player"] == 0


@pytest.mark.parametrize("accept", ["Yes", "No"])
def test_optional_hand_move_answers_the_card_pick_instead_of_the_trigger(
    accept: str,
) -> None:
    entry = dumped()[0]
    source = str(entry["card"])
    entry["cards"] = {
        source: {
            "faces": [
                {
                    "name": source,
                    "abilities": [
                        {
                            "instructions": [
                                {"kind": "Draw"},
                                {
                                    "kind": "Choose",
                                    "objects": "InZoneOf Hand",
                                    "optional": True,
                                },
                                {"kind": "PutOntoBattlefield", "objects": "Those"},
                            ]
                        }
                    ],
                }
            ]
        }
    }
    entry["actions"] = [
        {"action": "Answer", "player": 0, "kind": "YesNo", "pick": {"pick": accept}},
    ]
    entry["trace"] = [
        {
            "kind": "YesNo",
            "purpose": "look",
            "stack": [{"name": source, "spell": False}],
            "flips": [],
        },
    ]
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    assert steps(scenarios[0]) == [
        {
            "op": "answer",
            "player": 0,
            "kind": "ChooseUpTo",
            "purpose": "look",
            "pick": {"pick": accept},
        },
    ]


def test_a_forced_attacker_is_scripted_before_the_next_step() -> None:
    entry = dumped()[0]
    attacker = {
        "action": "Answer",
        "kind": "Attacker",
        "player": 0,
        "pick": {"pick": "Card", "card": "Wetland Sambar"},
    }
    entry["actions"] = [{"action": "AdvanceTo", "turn": 1, "step": "DeclareAttackers"}]
    entry["trace"] = [
        {"kind": "Priority", "stack": [], "flips": [], "forced": [attacker]}
    ]
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    assert steps(scenarios[0])[0]["pick"] == attacker["pick"]


def test_a_forced_defending_player_is_not_scripted_as_a_declaration() -> None:
    entry = dumped()[0]
    target = {
        "action": "Answer",
        "kind": "AttackTarget",
        "player": 0,
        "pick": {"pick": "DefendingPlayer"},
    }
    entry["actions"] = [{"action": "AdvanceTo", "turn": 1, "step": "DeclareAttackers"}]
    entry["trace"] = [
        {"kind": "Priority", "stack": [], "flips": [], "forced": [target]}
    ]
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    assert all(step.get("kind") != "AttackTarget" for step in steps(scenarios[0]))


def test_legend_rule_pick_precedes_the_trigger_target() -> None:
    entry = dumped()[0]
    legend = {
        "action": "Answer",
        "kind": "ChooseObject",
        "player": 0,
        "pick": {"pick": "Card", "card": "Jace, Vryn's Prodigy"},
        "purpose": "legend-rule",
    }
    target = {
        "action": "Answer",
        "kind": "Target",
        "player": 0,
        "pick": {"pick": "Player", "player": 1},
    }
    entry["actions"] = [target]
    entry["trace"] = [
        {"kind": "Target", "stack": [{"spell": False}], "flips": [], "forced": [legend]}
    ]
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    assert scenarios[0]["setup_target"] == 1
    legend_step, target_step = steps(scenarios[0])
    assert legend_step["purpose"] == "legend-rule"
    assert legend_step["pick"] == legend["pick"]
    assert target_step["pick"] == target["pick"]


@pytest.mark.parametrize("exile_purpose", ["exile-cost", "exile-other-cost"])
def test_granted_escape_keeps_delve_and_exile_picks_on_the_cast(
    exile_purpose: str,
) -> None:
    entry = dumped()[0]
    spell = {
        "action": "Cast",
        "player": 0,
        "card": "Gurmag Angler",
        "face": 0,
        "costs": ESCAPE,
    }
    delve = {"pick": "Card", "card": "Swamp"}
    exile = {"pick": "Card", "card": "Island"}
    answer = {"action": "Answer", "kind": "ChooseObject", "player": 0}
    entry["actions"] = [spell, {**answer, "pick": exile}, {"action": "Resolve"}]
    entry["trace"] = [
        {"kind": "Priority", "stack": [], "flips": [], "flashback": [spell["card"]]},
        {
            "kind": "ChooseObject",
            "purpose": exile_purpose,
            "flips": [],
            "forced": [
                {**answer, "kind": "ChooseUpTo", "purpose": "delve", "pick": delve}
            ],
        },
        {
            "kind": "Priority",
            "flips": [],
            "forced": [{**answer, "purpose": exile_purpose, "pick": exile}] * 2,
        },
    ]
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    assert steps(scenarios[0]) == [
        {
            "op": "cast",
            "player": 0,
            "card": "Gurmag Angler",
            "cost": "Escape",
            "delve": [delve],
            "exile-cost": [exile] * 3,
        },
        {"op": "resolve"},
    ]


@pytest.mark.parametrize("forced", [False, True])
def test_unknown_escape_payment_choice_is_not_left_to_forge(forced: bool) -> None:
    entry = dumped()[0]
    spell = {
        "action": "Cast",
        "player": 0,
        "card": "Gurmag Angler",
        "face": 0,
        "costs": ESCAPE,
    }
    answer = {
        "action": "Answer",
        "kind": "ChooseObject",
        "player": 0,
        "pick": {"pick": "Card", "card": "Island"},
    }
    choice = {"kind": "ChooseObject", "purpose": "new-exile-purpose", "flips": []}
    entry["actions"] = [spell, {"action": "Resolve"} if forced else answer]
    entry["trace"] = [
        {"kind": "Priority", "stack": [], "flips": [], "flashback": [spell["card"]]},
        (
            {
                "kind": "Priority",
                "flips": [],
                "forced": [{**answer, "purpose": "new-exile-purpose"}],
            }
            if forced
            else choice
        ),
    ]
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert scenarios == []
    assert "unexported escape payment choice" in str(skipped[0]["reason"])


@pytest.mark.parametrize("purpose", ["convoke", "improvise"])
def test_spell_payment_replays_asked_and_forced_picks(purpose: str) -> None:
    entry = dumped()[0]
    answer = {"action": "Answer", "kind": "ManaPayment", "player": 0}
    pick = {"pick": "Card", "card": "Grizzly Bears"}
    entry["actions"] = [
        {
            "action": "Cast",
            "player": 0,
            "card": "Chord of Calling",
            "face": 0,
            "costs": 0,
        },
        {**answer, "pick": pick},
        {"action": "Resolve"},
    ]
    entry["trace"] = [
        {"kind": "Priority", "stack": [], "flips": []},
        {"kind": "ManaPayment", "purpose": purpose, "flips": []},
        {
            "kind": "Priority",
            "flips": [],
            "forced": [{**answer, "purpose": purpose, "pick": pick}],
        },
    ]
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    assert [s.get("purpose") for s in steps(scenarios[0])] == [
        None,
        purpose,
        purpose,
        None,
    ]


@pytest.mark.parametrize("forced", [False, True])
def test_return_to_hand_pick_is_attached_to_the_alternate_cast(forced: bool) -> None:
    entry = dumped()[0]
    entry["cards"] = {
        "Daze": {
            "faces": [
                {"name": "Daze", "casting": [{"bit": 0, "keyword": "Alternative"}]}
            ]
        }
    }
    spell: Json = {"action": "Cast", "player": 0, "card": "Daze", "face": 0, "costs": 1}
    target: Json = {
        "action": "Answer",
        "player": 0,
        "kind": "Target",
        "pick": {"pick": "Card", "card": "Ornithopter"},
    }
    pick = {"pick": "Card", "card": "Breeding Pool"}
    answer: Json = {
        "action": "Answer",
        "player": 0,
        "kind": "ChooseObject",
        "pick": pick,
    }
    purpose = "return-to-hand-cost"
    actions: list[Json] = [spell, target]
    trace: list[Json] = [{"kind": "Priority"}, {"kind": "Target"}]
    priority: Json = {"kind": "Priority"}
    if forced:
        priority["forced"] = [{**answer, "purpose": purpose}]
    else:
        actions.append(answer)
        trace.append({"kind": "ChooseObject", "purpose": purpose})
    entry["actions"] = [*actions, {"action": "Resolve"}]
    entry["trace"] = [{"flips": [], **position} for position in [*trace, priority]]

    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    assert steps(scenarios[0]) == [
        {
            "op": "cast",
            "player": 0,
            "card": "Daze",
            "cost": "Alternative",
            purpose: [pick],
        },
        {
            "op": "answer",
            "player": 0,
            "kind": "Target",
            "purpose": None,
            "pick": target["pick"],
        },
        {"op": "resolve"},
    ]


@pytest.mark.parametrize("forced", [False, True])
def test_sacrifice_pick_is_attached_to_the_cast(forced: bool) -> None:
    entry = dumped()[0]
    entry["cards"] = {
        "Cabal Therapy": {
            "faces": [
                {
                    "name": "Cabal Therapy",
                    "casting": [{"bit": 0, "keyword": "Flashback"}],
                }
            ]
        }
    }
    spell: Json = {
        "action": "Cast",
        "player": 0,
        "card": "Cabal Therapy",
        "face": 0,
        "costs": 1,
    }
    target: Json = {
        "action": "Answer",
        "player": 0,
        "kind": "Target",
        "pick": {"pick": "Player", "player": 1},
    }
    pick = {"pick": "Card", "card": "Wetland Sambar"}
    answer: Json = {
        "action": "Answer",
        "player": 0,
        "kind": "ChooseObject",
        "pick": pick,
    }
    actions: list[Json] = [spell, target]
    trace: list[Json] = [{"kind": "Priority"}, {"kind": "Target"}]
    priority: Json = {"kind": "Priority"}
    if forced:
        priority["forced"] = [{**answer, "purpose": "sacrifice"}]
    else:
        actions.append(answer)
        trace.append(
            {"kind": "ChooseObject", "purpose": "sacrifice", "paying_objects": True}
        )
    entry["actions"] = [*actions, {"action": "Resolve"}]
    entry["trace"] = [{"flips": [], **position} for position in [*trace, priority]]

    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    assert steps(scenarios[0]) == [
        {
            "op": "cast",
            "player": 0,
            "card": "Cabal Therapy",
            "cost": "Flashback",
            "sacrifice-cost": [pick],
        },
        {
            "op": "answer",
            "player": 0,
            "kind": "Target",
            "purpose": None,
            "pick": target["pick"],
        },
        {"op": "resolve"},
    ]


def test_convoke_does_not_float_the_chosen_mana_source() -> None:
    entry = dumped()[0]
    cards = Cards(cast(Json, entry["cards"]))
    spell: Json = {"action": "Cast", "player": 0, "card": "Thieving Skydiver"}
    actions: list[Json] = [spell, {"action": "Resolve"}]
    trace: list[Json] = [
        {"kind": "Priority", "taps": []},
        {
            "kind": "Priority",
            "taps": ["Island", "Island"],
            "forced": [
                {"purpose": "convoke", "pick": {"pick": "Card", "card": "Island"}}
            ],
        },
    ]
    # One of two identical mana sources convoked; the other was tapped for mana.
    assert taps(spell, actions, trace, 0, cards, {"Island"}) == ["Island"]


def test_a_later_convoke_pick_does_not_remove_an_earlier_mana_tap() -> None:
    entry = dumped()[0]
    cards = Cards(cast(Json, entry["cards"]))
    spell: Json = {"action": "Cast", "player": 0, "card": "Thieving Skydiver"}
    actions: list[Json] = [
        spell,
        {
            "action": "Answer",
            "kind": "ManaPayment",
            "pick": {"pick": "Card", "card": "Island"},
        },
        {"action": "Resolve"},
    ]
    trace: list[Json] = [
        {"kind": "Priority", "taps": []},
        {"kind": "ManaPayment", "purpose": "convoke", "taps": ["Island"]},
        {"kind": "Priority", "taps": ["Island"]},
    ]
    assert taps(spell, actions, trace, 0, cards, {"Island"}) == ["Island"]


def test_scenarios_outside_the_vocabulary_are_unsupported() -> None:
    entry = dumped()[0]
    actions = list(cast(list[Json], entry["actions"]))
    actions.insert(
        0, {"action": "Cast", "player": 0, "card": "Oust", "face": 1, "costs": 0}
    )
    scenarios, skipped = forge.export([{**entry, "actions": actions}], card_store.STORE)
    assert scenarios == []
    assert skipped == [
        {
            "card": entry["card"],
            "name": entry["name"],
            "reason": "no castable face 1 of Oust",
        }
    ]


def test_preparation_requires_support_for_spell_copies_in_exile() -> None:
    entry = dumped()[0]
    entry["cards"] = {
        "Test Preparer": {"shape": "Prepared", "faces": [{"name": "Test Preparer"}]}
    }
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert scenarios == []
    assert skipped == [
        {
            "card": entry["card"],
            "name": entry["name"],
            "reason": "the Forge exporter does not model prepared spell copies",
        }
    ]


def test_summary_applies_the_allowlist() -> None:
    results: list[Json] = [
        {"card": "A", "name": "a", "status": "pass", "failures": []},
        {"card": "B", "name": "b", "status": "fail", "failures": ["life 3"]},
        {"card": "C", "name": "c", "status": "fail", "failures": ["life 4"]},
        {"card": "D", "name": "d", "status": "pass", "failures": []},
        {"card": "F", "name": "f", "status": "unsupported", "reason": "a coin flip"},
    ]
    allowed = {
        key: oracle_summary.Divergence(
            "forge", card, name, "CR 704.5a", "Forge is wrong"
        )
        for key, card, name in (("C / c", "C", "c"), ("D / d", "D", "d"))
    }
    skipped: list[Json] = [{"card": "E", "name": "e", "reason": "casting face 1 of E"}]
    summary = oracle_summary.summarize(results, skipped, allowed)
    assert (summary["pass"], summary["fail"]) == (2, 1)
    assert (summary["allowlisted"], summary["unsupported"]) == (1, 2)
    # D passes now, so its allowlist entry is stale.
    assert summary["stale_allowlist"] == 1
    scenarios = cast(list[Json], summary["scenarios"])
    statuses = {s["card"]: s["status"] for s in scenarios}
    assert statuses == {
        "A": "pass",
        "B": "fail",
        "C": "allowlisted",
        "D": "pass",
        "E": "unsupported",
        "F": "unsupported",
    }


def test_the_allowlist_parses() -> None:
    oracle_summary.divergences(paths.REPO / "data" / "oracle-divergences.json", "forge")


# A made-up card's description, as the dump gives it, with each kind of ability the rules read.
TAP: Json = {"action": "Tap", "of": "This"}
SAMPLE: Json = {
    "Made-Up Relic": {
        "faces": [
            {
                "name": "Made-Up Relic",
                "abilities": [
                    {"index": "Own 0", "kind": "Mana", "cost": {"parts": [TAP]}},
                    {
                        "index": "Own 1",
                        "kind": "Activated",
                        "cost": {"mana": "{2}", "parts": [TAP]},
                    },
                    {
                        "index": "Own 2",
                        "kind": "Activated",
                        "cost": {"parts": [TAP, {"action": "Sacrifice", "of": "This"}]},
                    },
                    {
                        "index": "Own 3",
                        "kind": "Activated",
                        "cost": {
                            "mana": "{1}",
                            "parts": [{"action": "Discard", "of": "This"}],
                        },
                        "instructions": [{"kind": "Draw", "count": 1}],
                    },
                    {
                        "index": "Own 6",
                        "kind": "Activated",
                        "cost": {"parts": [{"action": "Sacrifice", "of": "This"}]},
                    },
                    {
                        "index": "Own 4",
                        "kind": "Loyalty",
                        "cost": {"parts": [{"action": "Loyalty", "amount": -2}]},
                    },
                    {
                        "index": "Own 5",
                        "kind": "Loyalty",
                        "cost": {"parts": [{"action": "Loyalty", "amount": 0}]},
                    },
                ],
                "casting": [
                    {"bit": 1, "keyword": "Kicker", "alternative": False, "cost": {}},
                    {"bit": 0, "keyword": "Evoke", "alternative": True, "cost": {}},
                ],
            }
        ]
    }
}
ORACLE = {
    "Made-Up Relic": "{T}: Add {C}.\n{2}, {T}: Draw a card, then discard a card.\n"
    "{T}, Sacrifice this artifact: Exile target card from a graveyard.\nCycling {1}\n"
    "Sacrifice this artifact: You gain 2 life."
}


def selector(index: int) -> str:
    return forge.ability_selector(Cards(SAMPLE, ORACLE), "Made-Up Relic", "Own", index)


def test_a_loyalty_ability_is_picked_by_its_loyalty_change() -> None:
    assert selector(4) == "-2:"
    assert selector(5) == "0:"


def test_a_keyword_ability_is_picked_by_its_keyword() -> None:
    assert selector(3) == "Cycling"


def test_an_activated_ability_is_picked_by_its_effect_in_oracle_text() -> None:
    # Found by its cost, not the mana ability's "{T}:"; the effect stops at its first clause.
    assert selector(1) == "Draw a card"
    assert selector(2) == "Exile target card"
    # A cost of words alone is no keyword's.
    assert selector(6) == "You gain 2"


def test_an_effect_that_starts_with_its_card_is_picked_by_its_cost() -> None:
    # Forge writes the card's name for "This artifact", and its description starts with the
    # cost, which only this paragraph has.
    oracle = {
        "Made-Up Relic": ORACLE["Made-Up Relic"].replace("Draw a card", "This artifact")
    }
    cards = Cards(SAMPLE, oracle)
    assert forge.ability_selector(cards, "Made-Up Relic", "Own", 1) == "{2}, {T}:"


def test_an_ability_without_a_paragraph_is_unsupported() -> None:
    with pytest.raises(Unsupported):
        forge.ability_selector(Cards(SAMPLE, {}), "Made-Up Relic", "Own", 1)
    with pytest.raises(Unsupported):
        selector(9)


def test_a_casting_option_is_named_by_its_keyword() -> None:
    cards = Cards(SAMPLE, ORACLE)
    assert forge.casting_option(cards, "Made-Up Relic", 0b01) == "Evoke"
    assert forge.casting_option(cards, "Made-Up Relic", 0b10) == "Kicker"
    with pytest.raises(Unsupported):
        forge.casting_option(cards, "Made-Up Relic", 0b11)


def test_external_free_cast_keeps_the_mana_spending_restriction() -> None:
    name = "Hogaak, Arisen Necropolis"
    cards = Cards(
        {
            name: {
                "faces": [
                    {
                        "name": name,
                        "abilities": [{"forbids_spending_mana": True}],
                    }
                ]
            }
        }
    )
    action: Json = {"action": "Cast", "player": 0, "card": name, "face": 0}

    assert forge.step({**action, "costs": FREE}, cards) == {
        "op": "cast",
        "player": 0,
        "card": name,
        "cost": "WithoutManaCost",
        "forbids_spending_mana": True,
    }


def test_dual_kicker_casting_options_are_indexed_and_combinable() -> None:
    dual: Json = {
        "Dual Battlemage": {
            "faces": [
                {
                    "name": "Dual Battlemage",
                    "casting": [
                        {
                            "bit": 0,
                            "keyword": "Kicker",
                            "alternative": False,
                            "cost": {},
                        },
                        {
                            "bit": 1,
                            "keyword": "Kicker",
                            "alternative": False,
                            "cost": {},
                        },
                    ],
                }
            ]
        }
    }
    cards = Cards(dual, {})
    assert forge.casting_option(cards, "Dual Battlemage", 0b01) == "Kicker1"
    assert forge.casting_option(cards, "Dual Battlemage", 0b10) == "Kicker2"
    assert forge.casting_option(cards, "Dual Battlemage", 0b11) == "Kicker1,Kicker2"
    with pytest.raises(Unsupported):
        forge.casting_option(cards, "Dual Battlemage", 0b100)


def test_the_aftermath_half_is_cast_by_name_from_the_graveyard() -> None:
    name = "Cut // Ribbons"
    cards = Cards(
        {
            name: {
                "faces": [
                    {"name": "Cut"},
                    {
                        "name": "Ribbons",
                        "casting": [
                            {
                                "bit": 0,
                                "keyword": "Aftermath",
                                "alternative": False,
                                "cost": {},
                            }
                        ],
                    },
                ]
            }
        }
    )
    action: Json = {"action": "Cast", "player": 0, "card": name, "face": 1, "costs": 1}
    out = forge.step(action, cards)
    assert out is not None
    assert out["spell"] == "Ribbons"
    assert out["from_graveyard"] is True
    assert "cost" not in out


def test_a_payment_names_the_mana_sources_vellum_tapped() -> None:
    # The harness taps these for mana before Forge's AI pays, so it cannot spend another
    # source. A source of several colors is tapped for a color the cost needs, one that
    # makes two mana is left to the AI, and an activated card's own tap is its cost.
    # A land with no printed mana ability can tap to pay after gaining a basic land type.
    tap: Json = {"parts": [{"action": "Tap", "of": "This"}]}

    def source(*colors: str, amount: int = 1) -> Json:
        abilities = [
            {
                "index": f"Own {i}",
                "kind": "Mana",
                "instructions": [],
                "cost": tap,
                "produces": {"colors": [color], "amount": amount},
            }
            for i, color in enumerate(colors)
        ]
        return {"faces": [{"name": "", "abilities": abilities}]}

    cards = Cards(
        {
            "Swamp": source("Black"),
            "Coast": source("White", "Blue"),
            "Mine": source("Colorless"),
            "Crypt": source("Colorless", amount=2),
            "Land Type Grant": {
                "faces": [
                    {
                        "name": "Land Type Grant",
                        "abilities": [{"kind": "Static", "changes_land_types": True}],
                    }
                ]
            },
        }
    )
    activate: Json = {"action": "Activate", "player": 0, "card": "Mine"}
    target: Json = {"action": "Answer", "kind": "Target"}
    actions: list[Json] = [activate, target, {"action": "Resolve"}]
    trace: list[Json] = [
        {"taps": []},
        {"taps": []},
        {"taps": ["Mine", "Swamp", "Coast", "Crypt", "Land Type Grant"]},
    ]
    assert forge.taps(activate, actions, trace, 0, cards, {"Land Type Grant"}) == [
        "Swamp",
        "Coast",
        "Land Type Grant",
    ]
    # A land can tap for mana to pay its own ability when that ability has no tap cost.
    trace[2] = {
        "taps": ["Mine"],
        "mana": [
            {"source": "Mine", "color": "Colorless", "amount": 1, "restricted": False}
        ],
    }
    assert forge.taps(activate, actions, trace, 0, cards, set()) == ["Mine"]


def test_a_source_of_restricted_mana_is_tapped_for_the_mana_vellum_made() -> None:
    # A land like Cavern of Souls makes {C}, or restricted mana of any color: the trace
    # says which it made, so the harness activates the same ability for the same color, and
    # the payment-plan answer that chose it needs no answer of its own.
    tap: Json = {"parts": [{"action": "Tap", "of": "This"}]}
    cavern: Json = {
        "faces": [
            {
                "name": "Cavern",
                "abilities": [
                    {
                        "kind": "Mana",
                        "cost": tap,
                        "produces": {"colors": ["Colorless"], "amount": 1},
                    },
                    {
                        "kind": "Mana",
                        "cost": tap,
                        "restricted": True,
                        "produces": {
                            "colors": ["White", "Blue", "Black", "Red", "Green"],
                            "amount": 1,
                        },
                    },
                ],
            }
        ]
    }
    cards = Cards({"Cavern": cavern})
    cast: Json = {"action": "Cast", "player": 0, "card": "Elk", "costs": 0}
    plan: Json = {"action": "Answer", "kind": "PaymentPlan", "pick": {"pick": "Plan"}}
    actions: list[Json] = [cast, plan, {"action": "Resolve"}]
    made = {"source": "Cavern", "color": "Blue", "restricted": True}
    trace: list[Json] = [
        {"taps": []},
        {"taps": []},
        {"taps": ["Cavern"], "mana": [made]},
    ]
    tapped = forge.taps(cast, actions, trace, 0, cards, set())
    assert tapped == [{"card": "Cavern", "color": "U", "restricted": True}]
    assert forge.replays_plan(plan, paid_as_made=True)
    assert not forge.replays_plan(plan, paid_as_made=False)
    # A trace with no mana of the source can't say which ability it activated.
    trace[2]["mana"] = []
    with pytest.raises(Unsupported):
        forge.taps(cast, actions, trace, 0, cards, set())


def test_forge_replays_the_tap_and_sacrifice_that_paid_for_a_spell() -> None:
    # A land like Svyelunite Temple has {T}: Add {U} and {T}, Sacrifice: Add {U}{U}.
    # Both abilities produce blue mana. The amount identifies the sacrifice.
    tap: Json = {"parts": [{"action": "Tap", "of": "This"}]}
    sac: Json = {
        "parts": [
            {"action": "Tap", "of": "This"},
            {"action": "Sacrifice", "of": "This"},
        ]
    }
    temple: Json = {
        "faces": [
            {
                "name": "Temple",
                "abilities": [
                    {
                        "kind": "Mana",
                        "cost": tap,
                        "produces": {"colors": ["Blue"], "amount": 1},
                    },
                    {
                        "kind": "Mana",
                        "cost": sac,
                        "produces": {"colors": ["Blue"], "amount": 2},
                    },
                ],
            }
        ]
    }
    cards = Cards({"Temple": temple})
    cast: Json = {"action": "Cast", "player": 0, "card": "Elk", "costs": 0}
    actions: list[Json] = [cast, {"action": "Resolve"}]
    trace_one: list[Json] = [
        {"taps": []},
        {
            "taps": ["Temple"],
            "mana": [
                {"source": "Temple", "color": "Blue", "amount": 1, "restricted": False}
            ],
        },
    ]
    assert forge.taps(cast, actions, trace_one, 0, cards, set()) == [
        {"card": "Temple", "color": "U", "restricted": False}
    ]
    trace_two: list[Json] = [
        {"taps": []},
        {
            "taps": ["Temple"],
            "mana": [
                {"source": "Temple", "color": "Blue", "amount": 2, "restricted": False}
            ],
        },
    ]
    assert forge.taps(cast, actions, trace_two, 0, cards, set()) == [
        {
            "card": "Temple",
            "color": "U",
            "restricted": False,
            "amount": 2,
            "sacrifice": True,
        }
    ]


def test_exact_mana_values_reach_the_harness_with_both_snapshot_references() -> None:
    entry = next(e for e in dumped() if e["card"] == "Jace, Vryn's Prodigy")
    facts = [
        {
            "assert": "ManaValue",
            "object": {
                "zone": "Battlefield",
                "player": seat,
                "name": "Jace, Telepath Unbound",
                "index": 0,
            },
            "value": value,
        }
        for seat, value in [(1, 2), (0, 0)]
    ]
    entry["actions"] = [{"action": "Assert", "assertion": a} for a in facts]
    entry.pop("trace", None)
    entry.pop("snapshot", None)
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    assert steps(scenarios[0]) == [{"op": "assert", "assertion": a} for a in facts]

    cast(Json, facts[0]["object"])["zone"] = "Graveyard"
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert scenarios == []
    assert skipped[0]["reason"] == "a mana value assertion outside the battlefield"


def test_shared_scenario_is_unsupported() -> None:
    entry: Json = {
        "card": "Island",
        "name": "shared",
        "setup": {"shared": {"library": ["Island"], "graveyard": []}},
    }
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert scenarios == []
    assert skipped[0]["reason"] == "no oracle plays a shared library"


@pytest.mark.parametrize(
    ("cost", "production", "made", "symbols"),
    [
        ("{W/U}", "{W}{W}, {W}{U}, or {U}{U}", (("White", 1), ("Blue", 1)), "W U"),
        ("{1}", "{B} for each Swamp you control", (("Black", 4),), "B B B B"),
    ],
)
def test_priced_payment_keeps_prerequisite_taps_in_trace_order(
    cost: str, production: str, made: tuple[tuple[str, int], ...], symbols: str
) -> None:
    tap = [{"action": "Tap", "of": "This"}]
    selector = f"{cost}, {{T}}: Add {production}"
    cards = Cards(
        {
            "Filter": {
                "faces": [
                    {
                        "name": "Filter",
                        "abilities": [
                            {
                                "kind": "Mana",
                                "cost": {"parts": tap},
                                "produces": {"colors": ["Colorless"], "amount": 1},
                            },
                            {
                                "kind": "Mana",
                                "cost": {"mana": cost, "parts": tap},
                                "produces": {"colors": [], "amount": 0},
                            },
                        ],
                    }
                ],
            },
            "Prerequisite": {
                "faces": [
                    {
                        "name": "Prerequisite",
                        "abilities": [
                            {
                                "kind": "Mana",
                                "cost": {"parts": tap},
                                "produces": {"colors": ["White"], "amount": 1},
                            },
                        ],
                    }
                ],
            },
        },
        {"Filter": f"{{T}}: Add {{C}}.\n{selector}."},
    )
    cast: Json = {"action": "Cast", "player": 0, "card": "Spell", "costs": 0}
    actions: list[Json] = [cast, {"action": "Resolve"}]
    trace: list[Json] = [
        {},
        {
            "taps": ["Prerequisite", "Filter", "Filter"],
            "tap_payments": [{"tap": 1, "spent": [1, 0, 0, 0, 0, 0]}],
            "mana": [
                {
                    "source": "Prerequisite",
                    "tap": 0,
                    "color": "White",
                    "amount": 1,
                    "restricted": False,
                },
                *[
                    {
                        "source": "Filter",
                        "tap": 1,
                        "color": color,
                        "amount": amount,
                        "restricted": False,
                    }
                    for color, amount in made
                ],
                {
                    "source": "Filter",
                    "tap": 2,
                    "color": "Colorless",
                    "amount": 1,
                    "restricted": False,
                },
            ],
        },
    ]
    assert forge.taps(cast, actions, trace, 0, cards, set()) == [
        {"card": "Prerequisite", "color": "W", "restricted": False},
        {
            "card": "Filter",
            "ability": selector,
            "colors": symbols,
            "spent": [1, 0, 0, 0, 0, 0],
        },
        {"card": "Filter", "color": "C", "restricted": False},
    ]


def test_a_four_seat_commander_game_seats_every_player_with_their_commander() -> None:
    scenario = commander_pod()
    assert scenario["players"] == 4
    state = lines(scenario["state"])
    assert [state[f"p{seat}life"] for seat in range(4)] == ["40"] * 4
    # A commander that starts in the command zone, and one that starts on the battlefield,
    # are flagged for GameState; the library holds neither.
    assert state["p1command"] == "Runeclaw Bear|IsCommander"
    assert "p0command" not in state
    assert state["p0battlefield"] == "Grizzly Bears|NoETBTrigs|IsCommander"
    assert state["p3library"] == "Island;Island"


def test_commander_tax_and_commander_damage_are_set_up_outside_game_state() -> None:
    scenario = commander_pod()
    # Seat 1 has cast its commander twice, and seat 2 has taken 20 damage from seat 0's.
    assert scenario["commander"] == {"casts": [0, 2, 0, 0], "damage": [[2, 0, 20]]}


def test_a_two_player_game_has_no_commander_setup() -> None:
    assert "commander" not in exported()["Jace, Vryn's Prodigy"]
    assert exported()["Jace, Vryn's Prodigy"]["players"] == 2


def test_each_attacker_names_its_target_in_a_multiplayer_game() -> None:
    attackers = [
        s
        for s in steps(commander_pod())
        if s.get("kind") in ("Attacker", "AttackTarget")
    ]
    assert [s["kind"] for s in attackers] == ["Attacker", "AttackTarget"]
    assert attackers[1]["pick"] == {"pick": "Player", "player": 2}


def test_a_defending_player_pick_is_kept_with_more_than_one_opponent() -> None:
    entry = json.loads(COMMANDER_FIXTURE.read_text())[0]
    entry["trace"][0]["forced"][1]["pick"] = {"pick": "DefendingPlayer"}
    scenarios, skipped = forge.export([entry], card_store.STORE)
    assert skipped == []
    assert [s["kind"] for s in steps(scenarios[0]) if s["op"] == "answer"] == [
        "Attacker",
        "AttackTarget",
    ]


def test_the_final_state_vellum_reached_is_passed_to_the_harness() -> None:
    final = cast(Json, commander_pod()["final"])
    seats = cast(list[Json], final["players"])
    assert [s["left"] for s in seats] == [False, False, True, False]
    assert seats[2]["commander_damage"] == [{"commander": 0, "damage": 22}]


def test_a_spell_resolving_into_the_command_zone_question_is_resolved_first() -> None:
    """Vellum goes from a cast straight to the question whether to move a commander to the
    command zone (CR 903.9b) when no player could do anything but pass, so Forge, still holding
    the spell, resolves it first. Another question after a cast, such as the order of the cast
    triggers, resolves nothing."""
    before: Json = {"turn": 1, "step": "PrecombatMain", "kind": "Priority", "stack": []}
    spell = {"name": "Unsubstantiate", "spell": True, "controller": 1}
    asked: Json = {
        **before,
        "kind": "YesNo",
        "purpose": "command-zone",
        "stack": [spell],
        "taps": ["Island", "Island"],
    }
    assert resolve_after_cast(before, asked) == {"op": "resolve", "stack": 1}
    assert resolve_after_cast(before, {**asked, "purpose": "trigger-order"}) is None
    assert resolve_after_cast(before, {**asked, "taps": []}) is None

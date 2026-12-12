"""The XMage exporter on scenarios from `vellum_scenario dump`, and `oracle`'s summary."""

import argparse
import json
from dataclasses import replace
from pathlib import Path
from typing import cast

import pytest

from vellum_tools import (
    card_store,
    deps,
    mana_symbols,
    oracles,
    oracle_exports,
    oracle_pack,
    oracle_runner,
    xmage,
    card_facts,
    xmage_export,
    xmage_java,
    xmage_payment,
)

FIXTURE: Path = Path(__file__).parent / "fixtures" / "scenarios-xmage.json"
XMAGE_CARDS = {
    "Adeline, Resplendent Cathar",
    "Elite Spellbinder",
    "Get Lost",
    "Island",
    "Mana Crypt",
    "Mana Drain",
    "Mana Tithe",
    "Plains",
    "Strip Mine",
    "Teferi, Time Raveler",
    "Timetwister",
}


def exports(known: set[str] = XMAGE_CARDS) -> dict[str, xmage_java.Export]:
    dump = json.loads(FIXTURE.read_text())
    faces = xmage_java.Faces.load(card_store.STORE)
    return {e.scenario: e for e in xmage_export.export_all(dump, faces, known)}


def body(name: str) -> list[str]:
    export = exports()[name]
    assert export.unsupported is None, export.unsupported
    return export.body


def test_external_free_cast_preserves_the_spell_and_its_own_alternative() -> None:
    name = "Cyclonic Rift"
    cards = card_facts.Cards(
        {
            name: {
                "faces": [
                    {
                        "name": name,
                        "casting": [
                            {"bit": 0, "keyword": "Overload", "alternative": True}
                        ],
                    }
                ]
            }
        }
    )
    normal = xmage_java.spell_cast(cards, name, 0, 0)
    overload = xmage_java.spell_cast(cards, name, 0, 1)
    free = xmage_java.spell_cast(cards, name, 0, card_facts.FREE)

    assert normal.command == free.command == name
    assert overload.command == f"{name} with overload"
    assert xmage_payment.cast_choices(
        cards, "playerA", name, free.costs, 0, at="", asks_replicate=False
    ) == ['setCastCost(playerA, "Cast without paying its mana cost");']


@pytest.mark.parametrize(
    ("kind", "oracle_kind"), [("Burden", "BURDEN"), ("Flying", "FLYING")]
)
def test_counter_assertion_is_exported(kind: str, oracle_kind: str) -> None:
    entry = json.loads(FIXTURE.read_text())[0]
    assertion = next(
        a["assertion"]
        for a in entry["actions"]
        if a.get("assertion", {}).get("assert") == "Counters"
    )
    assertion.update(kind=kind, count=2)
    faces = xmage_java.Faces.load(card_store.STORE)
    (export,) = xmage_export.export_all([entry], faces, XMAGE_CARDS)
    assert export.unsupported is None
    assert any(f"CounterType.{oracle_kind}, 2)" in line for line in export.body)


def test_player_counters_are_set_up_and_asserted_for_the_correct_seat() -> None:
    entry = json.loads(FIXTURE.read_text())[0]
    entry["setup"]["players"][1]["counters"] = [{"kind": "Energy", "count": 3}]
    action = next(
        a
        for a in entry["actions"]
        if a.get("assertion", {}).get("assert") == "Counters"
    )
    action["assertion"] = {
        "assert": "PlayerCounters",
        "player": 1,
        "kind": "Energy",
        "count": 3,
    }
    faces = xmage_java.Faces.load(card_store.STORE)
    (export,) = xmage_export.export_all([entry], faces, XMAGE_CARDS)
    assert export.unsupported is None
    assert "setStartingCounters(playerA, CounterType.ENERGY, 3);" in export.body
    # Seat 1 is the active player of the setup, which XMage calls playerA.
    assert any(
        "assertPlayerCounters(playerA, CounterType.ENERGY, 3L)" in line
        for line in export.body
    )


def test_the_setups_active_player_is_player_a_on_turn_1() -> None:
    # Vellum's turn 2 with player 1 active: Timetwister's caster is playerA, Mana Drain's
    # playerB, and Vellum's turn 3 is XMage's turn 2.
    lines = body(
        "Mana Drain: the countered spell's mana value at the caster's next main phase"
    )
    assert "removeAllCardsFromLibrary(playerA);" in lines
    assert 'addCard(Zone.HAND, playerA, "Timetwister");' in lines
    cast = 'castSpell(1, PhaseStep.PRECOMBAT_MAIN, playerA, "Timetwister");'
    # The response waits for the spell it targets; its only target was chosen silently.
    drain = (
        'castSpell(1, PhaseStep.PRECOMBAT_MAIN, playerB, "Mana Drain", '
        'TestPlayer.NO_TARGET, "Timetwister");'
    )
    target = 'addTarget(playerB, "Timetwister");'
    assert lines.index(cast) < lines.index(drain) < lines.index(target)
    mana = (
        'runCode("Mana", 2, PhaseStep.PRECOMBAT_MAIN, playerB, (info, player, game) -> '
        "assertManaPool(playerB, ManaType.COLORLESS, 3));"
    )
    assert mana in lines
    assert lines[-2:] == ["setStopAt(2, PhaseStep.BEGIN_COMBAT);", "execute();"]


@pytest.mark.parametrize(
    ("turn", "step", "restores_draw"),
    [(1, "Upkeep", False), (2, "Upkeep", True), (2, "Draw", False)],
)
def test_xmage_restores_the_draw_only_after_a_later_upkeep_setup(
    turn: int, step: str, restores_draw: bool
) -> None:
    entry = next(
        e for e in json.loads(FIXTURE.read_text()) if e["card"] == "Mana Drain"
    )
    entry["setup"].update(turn=turn, step=step)
    faces = xmage_java.Faces.load(card_store.STORE)
    export = xmage_java.Export(entry["card"], entry["name"], "upkeep")
    xmage.Exporter(entry, faces, export).arrange()
    assert any("useNextSkipStep" in line for line in export.body) is restores_draw


@pytest.mark.parametrize(
    ("step", "skips_lore"),
    [("Draw", False), ("PrecombatMain", True), ("BeginningOfCombat", True)],
)
def test_xmage_skips_opening_main_lore_only_when_the_setup_has_reached_main(
    step: str, skips_lore: bool
) -> None:
    entry = next(
        e for e in json.loads(FIXTURE.read_text()) if e["card"] == "Mana Drain"
    )
    entry["setup"]["step"] = step
    faces = xmage_java.Faces.load(card_store.STORE)
    export = xmage_java.Export(entry["card"], entry["name"], "opening_main")
    xmage.Exporter(entry, faces, export).arrange()
    assert ("skipOpeningMainLore();" in export.body) is skips_lore


def test_a_command_after_the_opponents_spell_passes_priority_first() -> None:
    # Player 0 (playerB) casts Get Lost in player 1's (playerA's) main phase, then playerA
    # sacrifices a Map: without the pass, playerA would sacrifice before Get Lost was cast.
    lines = body("Get Lost on a creature gives two Maps; one explores a land into hand")
    get_lost = 'castSpell(1, PhaseStep.PRECOMBAT_MAIN, playerB, "Get Lost");'
    passing = "passPriority(1, PhaseStep.PRECOMBAT_MAIN, playerA);"
    sacrifice = 'activateAbility(1, PhaseStep.PRECOMBAT_MAIN, playerA, "Map Token\\t{1}, {T}, Sacrifice");'
    assert lines.index(get_lost) < lines.index(passing) < lines.index(sacrifice)
    assert lines.count(passing) == 1


def test_xmage_cannot_start_the_main_phase_with_a_setup_trigger_pending() -> None:
    name = "Get Lost on a creature gives two Maps; one explores a land into hand"
    entry = next(e for e in json.loads(FIXTURE.read_text()) if e["name"] == name)
    entry["trace"][0]["stack"] = [
        {"name": "Elite Spellbinder", "spell": False, "controller": 0}
    ]
    faces = xmage_java.Faces.load(card_store.STORE)
    export = xmage_export.export_one(entry, 1, faces, XMAGE_CARDS)
    assert export.unsupported == "a setup trigger pending at the first main phase"
    assert export.body == []


def test_xmage_rejects_a_repeated_combat_in_the_same_turn() -> None:
    entry = next(
        e for e in json.loads(FIXTURE.read_text()) if e["card"] == "Mana Drain"
    )
    turn = entry["trace"][0]["turn"]
    entry["trace"][0].update(turn=turn, step="PostcombatMain")
    entry["trace"][1].update(turn=turn, step="BeginningOfCombat")
    faces = xmage_java.Faces.load(card_store.STORE)

    export = xmage_export.export_one(entry, 1, faces, XMAGE_CARDS)

    assert export.unsupported == "a repeated phase in the same turn"
    assert export.body == []


def test_a_decision_answered_for_a_controlled_player_is_scripted_as_theirs() -> None:
    # While player 1 (playerA) controls player 0 (CR 724.5), the scenario names player 1 as
    # the one who casts Mana Drain, but XMage's test players act for themselves, so playerB
    # casts it and chooses its target.
    name = (
        "Mana Drain: the countered spell's mana value at the caster's next main phase"
    )
    dump = json.loads(FIXTURE.read_text())
    entry = next(e for e in dump if e["name"] == name)
    i = next(i for i, a in enumerate(entry["actions"]) if a.get("card") == "Mana Drain")
    entry["actions"][i]["player"] = 1
    entry["trace"][i] |= {"decider": 1, "decides_for": 0}
    for forced in entry["trace"][i + 1]["forced"]:
        forced |= {"player": 1, "decides_for": 0}
    faces = xmage_java.Faces.load(card_store.STORE)
    (export,) = xmage_export.export_all([entry], faces, XMAGE_CARDS)
    assert export.unsupported is None, export.unsupported
    drain = (
        'castSpell(1, PhaseStep.PRECOMBAT_MAIN, playerB, "Mana Drain", '
        'TestPlayer.NO_TARGET, "Timetwister");'
    )
    assert drain in export.body
    assert 'addTarget(playerB, "Timetwister");' in export.body


def test_payments_replay_the_lands_vellum_tapped() -> None:
    # Get Lost costs {1}{W}: Vellum taps two of player 0's three Plains, which XMage taps by
    # name, as another card may have an ability of the same text.
    lines = body("Get Lost on a creature gives two Maps; one explores a land into hand")
    tap = 'tapSource(1, PhaseStep.PRECOMBAT_MAIN, playerB, "Plains", "{T}: Add {W}");'
    cast = 'castSpell(1, PhaseStep.PRECOMBAT_MAIN, playerB, "Get Lost");'
    assert lines.count(tap) == 2
    assert lines.index(tap) < lines.index(cast)


def test_recorded_mana_sources_are_replayed_with_a_land_type_changer_in_hand() -> None:
    # Get Lost can be paid for with a Plains and a Volcanic Island even though Ancient Tomb
    # can also pay the generic cost. Blood Moon in hand does not change the recorded sources.
    name = "Get Lost on a creature gives two Maps; one explores a land into hand"
    entry = next(e for e in json.loads(FIXTURE.read_text()) if e["name"] == name)
    player = entry["setup"]["players"][0]
    player["hand"].append("Blood Moon")
    player["battlefield"][1]["card"] = "Volcanic Island"
    player["battlefield"][2]["card"] = "Ancient Tomb"
    mana_ability = entry["cards"]["Plains"]["faces"][0]["abilities"][0]
    for land, colors, amount in (
        ("Volcanic Island", ["Blue", "Red"], 1),
        ("Ancient Tomb", ["Colorless"], 2),
    ):
        entry["cards"][land] = {
            "faces": [
                {
                    "name": land,
                    "abilities": [
                        {
                            **mana_ability,
                            "index": f"Own {i}",
                            "produces": {"colors": [color], "amount": amount},
                        }
                        for i, color in enumerate(colors)
                    ],
                }
            ],
        }
    entry["cards"]["Blood Moon"] = {
        "faces": [
            {
                "name": "Blood Moon",
                "abilities": [
                    {"index": "Own 0", "kind": "Static", "changes_land_types": True}
                ],
            }
        ],
    }
    entry["trace"][2].update(
        taps=["Plains", "Volcanic Island"],
        mana=[
            {"source": "Plains", "color": "White", "amount": 1, "restricted": False},
            {
                "source": "Volcanic Island",
                "color": "Red",
                "amount": 1,
                "restricted": False,
            },
        ],
    )
    faces = xmage_java.Faces.load(card_store.STORE)
    known = XMAGE_CARDS | {"Ancient Tomb", "Blood Moon", "Volcanic Island"}

    export = xmage_export.export_one(entry, 1, faces, known)
    assert export.unsupported is None, export.unsupported
    assert [line for line in export.body if line.startswith("tapSource(")] == [
        'tapSource(1, PhaseStep.PRECOMBAT_MAIN, playerB, "Plains", "{T}: Add {W}");',
        'tapSource(1, PhaseStep.PRECOMBAT_MAIN, playerB, "Volcanic Island", "{T}: Add {R}");',
    ]


def test_payments_are_left_to_xmage_where_land_types_change() -> None:
    # With a card that sets or adds land types, as Urborg, a Plains may tap for {B}, which
    # its own text doesn't write: XMage pays from its own choice of sources.
    name = "Get Lost on a creature gives two Maps; one explores a land into hand"
    dump = json.loads(FIXTURE.read_text())
    entry = next(e for e in dump if e["name"] == name)
    entry["cards"]["Plains"]["faces"][0]["abilities"].append(
        {"index": "Own 1", "kind": "Static", "changes_land_types": True}
    )
    entry["trace"][2]["mana"] = [
        {"source": "Plains", "color": color, "amount": 1, "restricted": False}
        for color in ("White", "Black")
    ]
    faces = xmage_java.Faces.load(card_store.STORE)
    export = xmage_export.export_one(entry, 1, faces, XMAGE_CARDS)
    assert export.unsupported is None, export.unsupported
    assert not any(line.startswith("tapSource(") for line in export.body)

    # If player 0 casts a second spell, XMage's first payment may already
    # have spent the sources that the second needs.
    entry["actions"][5:] = entry["actions"][1:3]
    entry["trace"][5:] = entry["trace"][1:3]
    repeated = xmage_export.export_one(entry, 1, faces, XMAGE_CARDS)
    assert repeated.unsupported == "a payment after one XMage chose the sources of"


def test_activation_replays_recorded_mana_with_land_type_changer_in_hand() -> None:
    sanctuary, tomb = "Mystic Sanctuary", "Ancient Tomb"
    mutavault, yavimaya = "Mutavault", "Yavimaya, Cradle of Growth"
    abilities: dict[str, card_facts.Json] = {
        mutavault: {"kind": "Activated", "cost": {"mana": "{1}", "parts": []}},
        yavimaya: {"kind": "Static", "changes_land_types": True},
    }
    for name, color, amount in ((sanctuary, "Blue", 1), (tomb, "Colorless", 2)):
        abilities[name] = {
            "kind": "Mana",
            "cost": {"parts": [{"action": "Tap", "of": "This"}]},
            "produces": {"colors": [color], "amount": amount},
        }
    cards = {
        name: {"faces": [{"name": name, "abilities": [{"index": "Own 0", **ability}]}]}
        for name, ability in abilities.items()
    }
    player: card_facts.Json = {"life": 20, "library": [], "graveyard": [], "exile": []}
    position: card_facts.Json = {
        "turn": 1,
        "step": "PrecombatMain",
        "decider": 0,
        "kind": "Priority",
        "stack": [],
        "flips": [],
        "taps": [],
        "forced": [],
    }
    entry: card_facts.Json = {
        "card": mutavault,
        "name": "Mutavault paid for with Mystic Sanctuary",
        "cards": cards,
        "setup": {
            "seed": 0,
            "turn": 1,
            "step": "PrecombatMain",
            "active": 0,
            "players": [
                {
                    **player,
                    "hand": [],
                    "battlefield": [
                        {"card": name, "tapped": False, "face": 0, "counters": None}
                        for name in (sanctuary, tomb, mutavault)
                    ],
                },
                {**player, "hand": [yavimaya], "battlefield": []},
            ],
        },
        "actions": [
            {
                "action": "Activate",
                "player": 0,
                "card": mutavault,
                "ability": {"Own": 0},
            },
            {
                "action": "Assert",
                "assertion": {"assert": "Life", "player": 0, "life": 20},
            },
        ],
        "trace": [
            position,
            {
                **position,
                "taps": [sanctuary],
                "mana": [
                    {
                        "source": sanctuary,
                        "color": "Blue",
                        "amount": 1,
                        "restricted": False,
                    }
                ],
            },
        ],
    }
    faces = xmage_java.Faces.load(card_store.STORE, also=cards)
    export = xmage_export.export_one(entry, 1, faces, set(cards))
    assert export.unsupported is None, export.unsupported
    assert [
        line
        for line in export.body
        if line.startswith(("tapSource(", "activateAbility(")) or "assertLife(" in line
    ] == [
        'tapSource(1, PhaseStep.PRECOMBAT_MAIN, playerA, "Mystic Sanctuary", "{T}: Add {U}");',
        'activateAbility(1, PhaseStep.PRECOMBAT_MAIN, playerA, "Mutavault\\t{1}:");',
        'runCode("Life", 1, PhaseStep.PRECOMBAT_MAIN, playerA, (info, player, game) -> assertLife(playerA, 20));',
    ]


def test_a_payment_xmage_chooses_is_unsupported_beside_a_source_that_asks_a_mana_type() -> (
    None
):
    # Reflecting Pool makes mana of any type another land could produce, which XMage asks
    # for when it taps the Pool. XMage picks the sources of a payment the script leaves to
    # it by an order that varies from run to run, so on some runs the question would be
    # answered by the next queued choice, and the scenario fails on those runs only.
    name = "Get Lost on a creature gives two Maps; one explores a land into hand"
    dump = json.loads(FIXTURE.read_text())
    entry = next(e for e in dump if e["name"] == name)
    entry["cards"]["Plains"]["faces"][0]["abilities"].append(
        {"index": "Own 1", "kind": "Static", "changes_land_types": True}
    )
    entry["cards"]["Reflecting Pool"] = {
        "faces": [{"name": "Reflecting Pool", "abilities": []}]
    }
    entry["cards"]["Island"] = {
        "faces": [
            {
                "name": "Island",
                "abilities": [
                    {"kind": "Mana", "produces": {"colors": ["Blue"]}},
                ],
            }
        ]
    }
    entry["cards"]["Plains"]["faces"][0]["abilities"].append(
        {"kind": "Mana", "produces": {"colors": ["White"]}}
    )
    battlefield = entry["setup"]["players"][0]["battlefield"]
    for land in ("Reflecting Pool", "Island"):
        battlefield.append({**battlefield[0], "card": land})
    faces = xmage_java.Faces.load(card_store.STORE)
    faces.oracle["Reflecting Pool"] = (
        "{T}: Add one mana of any type that a land you control could produce."
    )
    known = XMAGE_CARDS | {"Reflecting Pool"}
    export = xmage_export.export_one(entry, 1, faces, known)
    assert export.unsupported == (
        "a payment XMage chooses the sources of, with a source that asks for a mana type"
    )


def test_an_accented_card_is_exported_in_xmages_spelling() -> None:
    # XMage lists Dandân as "Dandan", so a scenario naming it is neither unsupported nor
    # written into the Java with the accent.
    name = "Get Lost on a creature gives two Maps; one explores a land into hand"
    dump = json.loads(FIXTURE.read_text())
    entry = json.loads(json.dumps(next(e for e in dump if e["name"] == name)))
    entry = json.loads(json.dumps(entry).replace("Island", "Islând"))
    faces = xmage_java.Faces.load(card_store.STORE)
    export = xmage_export.export_one(entry, 1, faces, XMAGE_CARDS)
    assert export.unsupported is None, export.unsupported
    java = "\n".join(export.body)
    assert '"Island"' in java
    assert "â" not in java
    assert xmage_java.xmage_spelling("Dandân") == "Dandan"
    assert xmage_java.xmage_spelling("Æther Vial") == "Aether Vial"


def test_tapped_assertions_are_skipped_after_xmage_chose_a_payments_sources() -> None:
    # Vellum paid Get Lost with Urborg and a Plains where XMage may tap two Plains, so whether
    # Urborg is tapped afterwards depends on XMage's choice, not on the rules.
    name = "Get Lost on a creature gives two Maps; one explores a land into hand"
    dump = json.loads(FIXTURE.read_text())
    entry = next(e for e in dump if e["name"] == name)
    entry["cards"]["Plains"]["faces"][0]["abilities"].append(
        {"index": "Own 1", "kind": "Static", "changes_land_types": True}
    )
    # Replaces the assertion just after the cast, keeping the trace's positions in step.
    assert entry["actions"][2]["action"] == "Assert"
    entry["actions"][2]["assertion"] = {
        "assert": "Tapped",
        "player": 0,
        "card": "Plains",
        "count": 1,
    }
    faces = xmage_java.Faces.load(card_store.STORE)
    export = xmage_export.export_one(entry, 1, faces, XMAGE_CARDS)
    assert export.unsupported is None, export.unsupported
    assert not any("assertTapped" in line for line in export.body)
    assert "Tapped: after XMage chose a payment's sources" in export.skipped


def test_coin_flips_replay_vellums_results() -> None:
    lines = body("Mana Crypt's flip lost: 3 damage to its controller")
    assert "setFlipCoinResult(playerB, false);" in lines
    assert "resolveTop(2, PhaseStep.UPKEEP, playerB);" in lines


def test_die_rolls_replay_vellums_results() -> None:
    dump = json.loads(FIXTURE.read_text())
    entry = next(
        e
        for e in dump
        if e["name"] == "Mana Crypt's flip lost: 3 damage to its controller"
    )
    # A d20 that player B rolled before the action at the third position, as Vellum rolls it.
    entry["trace"][2]["rolls"] = [{"player": 0, "sides": 20, "result": 15}]
    faces = xmage_java.Faces.load(card_store.STORE)
    export = xmage_export.export_one(entry, 1, faces, XMAGE_CARDS)
    assert export.unsupported is None, export.unsupported
    assert "setDieRollResult(playerB, 15);" in export.body


def test_a_look_at_a_library_left_unordered_at_the_end_is_unsupported() -> None:
    # A scenario that ends with the order of the cards for the bottom still to choose: XMage's
    # strict mode would fail the question nothing answers.
    dump = json.loads(FIXTURE.read_text())
    entry = next(
        e
        for e in dump
        if e["name"] == "Mana Crypt's flip lost: 3 damage to its controller"
    )
    entry["trace"][-1]["kind"] = "ChooseObject"
    entry["trace"][-1]["purpose"] = "arrange"
    faces = xmage_java.Faces.load(card_store.STORE)
    export = xmage_export.export_one(entry, 1, faces, XMAGE_CARDS)
    assert (
        export.unsupported == "a look at the top of a library left unordered at the end"
    )


def test_upkeep_payment_granted_to_creatures_is_unsupported_in_turn_1() -> None:
    # XMage plays player A's turn 1 upkeep, where The Tabernacle at Pendrell Vale makes it
    # ask whether to pay for each creature, a choice the exporter cannot script there.
    dump = json.loads(FIXTURE.read_text())
    entry = next(
        e
        for e in dump
        if e["name"] == "Mana Crypt's flip lost: 3 damage to its controller"
    )
    name = "The Tabernacle at Pendrell Vale"
    entry["setup"]["players"][1]["battlefield"].append(
        {"card": name, "tapped": False, "face": 0, "counters": None}
    )
    faces = xmage_java.Faces.load(card_store.STORE)
    faces.oracle[name] = (
        'All creatures have "At the beginning of your upkeep, destroy this creature unless '
        'you pay {1}."'
    )
    export = xmage_export.export_one(entry, 1, faces, XMAGE_CARDS | {name})
    assert export.unsupported is not None
    assert name in export.unsupported


def test_cumulative_upkeep_of_player_b_is_unsupported_after_its_first_upkeep() -> None:
    # XMage plays player B's turn 2 upkeep before a scenario that starts in turn 3, and asks
    # whether to pay the cumulative upkeep there, a choice the exporter cannot script.
    dump = json.loads(FIXTURE.read_text())
    entry = next(
        e
        for e in dump
        if e["name"] == "Mana Crypt's flip lost: 3 damage to its controller"
    )
    name = "Mystic Remora"
    entry["setup"]["turn"] = 3
    entry["setup"]["step"] = "PrecombatMain"
    entry["setup"]["players"][1]["battlefield"].append(
        {"card": name, "tapped": False, "face": 0, "counters": None}
    )
    faces = xmage_java.Faces.load(card_store.STORE)
    faces.oracle[name] = "Cumulative upkeep {1}"
    export = xmage_export.export_one(entry, 1, faces, XMAGE_CARDS | {name})
    assert export.unsupported is not None
    assert name in export.unsupported


def test_xmages_unless_pays_question_is_answered_no_where_vellum_does_not_ask() -> None:
    # Player 0 cannot pay for Mana Tithe, so Vellum asks nothing, but XMage asks "Pay {1}?"
    # anyway: playerA, Mana Crypt's controller, answers no.
    unpaid = body("Mana Tithe: a controller who can't pay isn't asked")
    answers = [line for line in unpaid if line.startswith("setOptionalChoice(")]
    assert len(answers) == 1
    assert answers[0].startswith("setOptionalChoice(playerA, ")
    assert answers[0].endswith('"No");')
    # With Strip Mine to pay with, Vellum asks and the scenario answers yes: no extra answer.
    paid = body("Mana Tithe: the controller pays {1}")
    assert "setChoice(playerA, true);" in paid
    assert not any("setOptionalChoice" in line for line in paid)


def test_an_entering_attacker_uses_xmages_target_queue() -> None:
    adeline = body("Adeline's Human attacks a planeswalker")
    attack = 'attack(1, playerA, "Adeline, Resplendent Cathar", playerB);'
    aim = 'addTarget(playerA, "Teferi, Time Raveler");'
    assert adeline.index(attack) < adeline.index(aim)


def test_what_the_exporter_cannot_say_is_unsupported_with_the_reason() -> None:
    missing = exports(XMAGE_CARDS - {"Mana Drain"})
    reason = missing[
        "Mana Drain: the countered spell's mana value at the caster's next main phase"
    ].unsupported
    assert reason == "XMage lacks Mana Drain"


def test_a_payment_xmage_chose_onto_a_stack_makes_later_taps_by_name_unsupported() -> (
    None
):
    # Thirst for Discovery is cast while The Wandering Emperor's ability is on the stack, so
    # XMage chooses which lands pay its {2}{U}. Blood Artist then taps both Swamps by name,
    # which fails whenever XMage paid Thirst with a Swamp: a flaky scenario, not a rules
    # difference.
    dump = json.loads(
        (FIXTURE.parent / "scenario-xmage-paid-onto-stack.json").read_text()
    )
    named = card_facts.named_cards(dump)
    faces = xmage_java.Faces.load(card_store.STORE, named)
    [export] = xmage_export.export_all(dump, faces, set(named))
    assert export.unsupported == (
        "a payment tapping a source by name after one XMage chose the sources of"
    )


def test_a_spell_targeting_an_ability_waits_until_that_ability_is_alone() -> None:
    # Uro's two enter triggers go on the stack together, and Vellum's Stifle targets the
    # sacrifice trigger after the draw trigger resolved. Waiting only for no spell on the
    # stack, XMage cast Stifle while both were there and countered the draw trigger.
    dump = json.loads(
        (FIXTURE.parent / "scenario-xmage-ability-target.json").read_text()
    )
    named = card_facts.named_cards(dump)
    faces = xmage_java.Faces.load(card_store.STORE, named)
    [export] = xmage_export.export_all(dump, faces, set(named))
    assert export.unsupported is None, export.unsupported
    lines = export.body
    wait = "waitStack(1, PhaseStep.PRECOMBAT_MAIN, playerB, 0, 1);"
    [stifle] = [
        line for line in lines if line.startswith("castSpell") and '"Stifle"' in line
    ]
    assert lines.index(wait) == lines.index(stifle) - 1


def ability_target_export(stack: list[dict[str, object]]) -> xmage_java.Export:
    """The export of the Stifle scenario with `stack` on the stack where Stifle is cast."""
    dump = json.loads(
        (FIXTURE.parent / "scenario-xmage-ability-target.json").read_text()
    )
    dump[0]["trace"][5]["stack"] = stack
    named = card_facts.named_cards(dump)
    faces = xmage_java.Faces.load(card_store.STORE, named)
    [export] = xmage_export.export_all(dump, faces, set(named))
    return export


def test_a_spell_targeting_one_of_two_abilities_names_the_source_it_chose() -> None:
    # Two triggers with different sources are on the stack together, so the prefix alone
    # would let XMage choose either. The source's name before a tab picks the one Vellum chose.
    uro: dict[str, object] = {
        "name": "Uro, Titan of Nature's Wrath",
        "spell": False,
        "controller": 0,
    }
    other: dict[str, object] = {"name": "Bowmasters", "spell": False, "controller": 0}
    export = ability_target_export([other, uro])
    assert export.unsupported is None, export.unsupported
    [stifle] = [
        line
        for line in export.body
        if line.startswith("castSpell") and '"Stifle"' in line
    ]
    assert "Uro, Titan of Nature's Wrath\\tstack ability (" in stifle


def test_a_spell_targeting_one_of_two_abilities_from_one_source_is_unsupported() -> (
    None
):
    # XMage would take either ability from the same source, so the scenario cannot say
    # which one Vellum chose.
    uro: dict[str, object] = {
        "name": "Uro, Titan of Nature's Wrath",
        "spell": False,
        "controller": 0,
    }
    export = ability_target_export([uro, uro])
    assert export.unsupported == (
        "a target among several abilities on the stack from one source"
    )


def test_write_makes_a_class_per_card_with_a_supported_scenario(tmp_path: Path) -> None:
    (tmp_path / "Stale.java").write_text("old")
    classes = oracle_runner.write_xmage_tests(list(exports().values()), tmp_path)
    assert sorted(classes) == [
        "AdelineResplendentCatharVellumTest",
        "GetLostVellumTest",
        "ManaCryptVellumTest",
        "ManaDrainVellumTest",
        "ManaTitheVellumTest",
    ]
    files = sorted(p.name for p in tmp_path.iterdir())
    assert files == sorted([f"{c}.java" for c in classes] + ["VellumScenarioTest.java"])
    java = (tmp_path / "ManaDrainVellumTest.java").read_text()
    assert "public class ManaDrainVellumTest extends VellumScenarioTest {" in java
    assert java.count("@Test") == 1


def scenarios(summary: dict[str, object]) -> list[dict[str, object]]:
    return cast(list[dict[str, object]], summary["scenarios"])


def allowlist(path: Path, card: str, scenario: str) -> None:
    entry = {
        "oracle": "xmage",
        "card": card,
        "scenario": scenario,
        "cr": "CR",
        "reason": "r",
    }
    path.write_text(json.dumps([entry]))


def test_the_summary_counts_passes_failures_and_allowlisted_divergences(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv("VELLUM_CACHE", str(tmp_path))
    found = list(exports(XMAGE_CARDS - {"Adeline, Resplendent Cathar"}).values())
    drain: xmage_java.Export = next(e for e in found if e.card == "Mana Drain")
    crypt: xmage_java.Export = next(e for e in found if e.card == "Mana Crypt")
    get_lost: xmage_java.Export = next(e for e in found if e.card == "Get Lost")

    def run_xmage_tests(*args: object) -> dict[tuple[str, str], str | None]:
        return {
            ("ManaDrainVellumTest", drain.method): None,
            ("ManaCryptVellumTest", crypt.method): "no flip",
            ("GetLostVellumTest", get_lost.method): "no Map",
        }

    monkeypatch.setattr(oracle_runner, "run_xmage_tests", run_xmage_tests)
    monkeypatch.setattr(oracles, "java_home", lambda: tmp_path)
    allowed = tmp_path / "divergences.json"
    monkeypatch.setattr(oracles, "DIVERGENCES", allowed)
    log = tmp_path / "oracle.log"

    allowlist(allowed, crypt.card, crypt.scenario)
    summary = oracles.check_xmage(
        oracle_exports.Exports([e for e in found if e.card != "Mana Tithe"], [], []),
        log,
    )
    counts = {k: summary[k] for k in ("pass", "fail", "allowlisted", "unsupported")}
    assert counts == {"pass": 1, "fail": 1, "allowlisted": 1, "unsupported": 1}
    rows = {r["name"]: r for r in scenarios(summary)}
    assert rows[crypt.scenario]["failure"] == "no flip"
    assert rows[get_lost.scenario]["failure"] == "no Map"
    assert rows[drain.scenario]["test"] == f"ManaDrainVellumTest.{drain.method}"
    assert summary["stale_allowlist"] == 0

    # A passing scenario on the allowlist is a stale entry.
    allowlist(allowed, drain.card, drain.scenario)
    stale = oracles.check_xmage(
        oracle_exports.Exports([e for e in found if e.card != "Mana Tithe"], [], []),
        log,
    )
    assert stale["stale_allowlist"] == 1
    row = next(r for r in scenarios(stale) if r["name"] == drain.scenario)
    assert row["stale_allowlist"] is True


def test_the_allowlists_entries_cite_the_rules() -> None:
    for oracle in ("xmage", "forge"):
        allowed = oracles.oracle_summary.divergences(oracles.DIVERGENCES, oracle)
        for divergence in allowed.values():
            assert divergence.cr.startswith("CR ")


def test_oracle_needs_the_oracles_built(
    tmp_path: Path,
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setenv("VELLUM_CACHE", str(tmp_path))
    # Prevent Linux runs from downloading the prebuilt archive from the hub into tmp_path.
    monkeypatch.setattr(oracle_pack, "fetch_prebuilt", lambda *_args: False)
    # Not built at its pin is a run that could not happen, not a failure.
    assert oracles.oracle(argparse.Namespace(cards=[])) == deps.CANNOT_RUN


def test_revealed_library_card_choice_uses_xmages_target_queue() -> None:
    source = "Revealer"
    instruction: card_facts.Json = {"kind": "Dig", "take": "MayTakeRevealed"}
    ability: card_facts.Json = {
        "index": "Own 0",
        "kind": "Spell",
        "instructions": [instruction],
    }
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
        "cards": {source: {"faces": [{"name": source, "abilities": [ability]}]}},
    }
    export = xmage_java.Export(card=source, scenario="reveal", method="reveal")
    writer = xmage.Exporter(entry, xmage_java.Faces.load(card_store.STORE), export)
    position = xmage.Position.of(
        {
            "turn": 1,
            "step": "PrecombatMain",
            "decider": 0,
            "kind": "YesNo",
            "stack": [{"name": source}],
            "flips": [],
            "taps": [],
            "forced": [],
        }
    )
    writer.answer({"player": 0, "kind": "YesNo", "pick": {"pick": "Yes"}}, position)
    writer.answer(
        {
            "player": 0,
            "kind": "ChooseObject",
            "pick": {"pick": "Card", "card": "Island"},
        },
        position,
    )
    assert export.body == ["setChoice(playerA, true);", 'addTarget(playerA, "Island");']


@pytest.mark.parametrize(
    ("second", "amounts"), [(1, "1, 1, 0, 0, 0"), (0, "2, 0, 0, 0, 0")]
)
def test_resolving_mana_colors_export_as_one_distribution(
    second: int, amounts: str
) -> None:
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
        "cards": {},
    }
    export = xmage_java.Export(card="Test", scenario="mana colors", method="colors")
    writer = xmage.Exporter(entry, xmage_java.Faces.load(card_store.STORE), export)
    position = xmage.Position(
        turn=1,
        step="PrecombatMain",
        decider=0,
        kind="ChooseObject",
        purpose="color",
        stack=[],
        flips=[],
        taps=[],
        forced=[],
        flashback=[],
        face_down=[],
        creatures=[0, 0],
        mana_choices_remaining=2,
    )
    writer.answer(
        {"player": 0, "kind": "ChooseObject", "pick": {"pick": "Number", "n": 0}},
        position,
    )
    assert export.body == []
    writer.answer(
        {"player": 0, "kind": "ChooseObject", "pick": {"pick": "Number", "n": second}},
        replace(position, mana_choices_remaining=1),
    )
    assert export.body == [f"setChoiceAmount(playerA, {amounts});"]


def test_untap_shortcut_is_optional_before_explicit_land_picks() -> None:
    # XMage asks to untap all only when tapped lands <= the limit. With three tapped
    # lands and a limit of two, a mandatory No consumes the first land choice.
    source = "Untapper"
    untap: card_facts.Json = {"kind": "UntapUpTo", "count": 2, "player": "You"}
    ability: card_facts.Json = {"index": "Own 0", "kind": "Spell"}
    ability |= {"instructions": [untap]}
    described = {source: {"faces": [{"name": source, "abilities": [ability]}]}}
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
        "cards": described,
    }
    export = xmage_java.Export(
        card=source, scenario="untap choices", method="untap_choices"
    )
    writer = xmage.Exporter(entry, xmage_java.Faces.load(card_store.STORE), export)
    position = xmage.Position(
        turn=1,
        step="End",
        decider=0,
        kind="ChooseUpTo",
        purpose="untap",
        stack=[{"name": source}],
        flips=[],
        taps=[],
        forced=[],
        flashback=[],
        face_down=[],
        creatures=[0, 0],
    )
    for card in ["Tundra", "Island"]:
        writer.answer(
            {"player": 0, "kind": "ChooseUpTo", "pick": {"pick": "Card", "card": card}},
            position,
        )
    assert export.body == [
        'setOptionalChoice(playerA, 1, PhaseStep.END_TURN, "No");',
        'setChoice(playerA, "Tundra");',
        'setChoice(playerA, "Island");',
    ]
    # The effect can choose an opponent's lands, so their payment can also change the picks.
    writer.payments.left_to_xmage.add("playerB")
    with pytest.raises(
        card_facts.Unsupported, match="an untap choice after XMage chose a payment"
    ):
        writer.answer(
            {
                "player": 0,
                "kind": "ChooseUpTo",
                "pick": {"pick": "Card", "card": "Tundra"},
            },
            position,
        )


def test_a_returning_cards_copy_choice_is_queued_for_xmage() -> None:
    copier = "Clever Impersonator"
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
    }
    export = xmage_java.Export(card=copier, scenario="returning copy", method="copy")
    writer = xmage.Exporter(entry, xmage_java.Faces.load(card_store.STORE), export)
    position = xmage.Position.of(
        {
            "turn": 1,
            "step": "End",
            "decider": 0,
            "kind": "ChooseUpTo",
            "purpose": "choose",
            "stack": [{"name": "Worldgorger Dragon", "spell": False}],
            "enter_as_copy": True,
            "flips": [],
            "taps": [],
            "forced": [],
        }
    )
    choice: card_facts.Json = {"action": "Answer", "player": 0, "kind": "ChooseUpTo"}
    writer.act(choice | {"pick": {"pick": "Card", "card": "Leonin Scimitar"}}, position)
    writer.act(choice | {"pick": {"pick": "Done"}}, position)
    writer.forced(
        choice | {"pick": {"pick": "Done"}, "enter_as_copy": True},
        xmage.Position.of(
            {
                "turn": 1,
                "step": "End",
                "decider": 0,
                "kind": "Priority",
                "stack": [],
                "flips": [],
                "taps": [],
                "forced": [],
            }
        ),
    )
    assert export.body == [
        "setChoice(playerA, true);",
        'setChoice(playerA, "Leonin Scimitar");',
        "setChoice(playerA, false);",
        "setChoice(playerA, false);",
    ]


def scry_answers(*picks: card_facts.Json) -> list[str]:
    """The commands the exporter queues for `picks`, Vellum's answers to Battlewise Valor's
    scry on the stack, followed by the end of the scry."""
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
        "cards": {
            "Battlewise Valor": {
                "faces": [
                    {
                        "name": "Battlewise Valor",
                        "abilities": [
                            {
                                "index": "Own 0",
                                "kind": "Spell",
                                "instructions": [{"kind": "Scry", "player": "You"}],
                            }
                        ],
                    }
                ]
            }
        },
    }
    export = xmage_java.Export(card="Battlewise Valor", scenario="scry", method="scry")
    writer = xmage.Exporter(entry, xmage_java.Faces.load(card_store.STORE), export)
    position = xmage.Position.of(
        {
            "turn": 1,
            "step": "PrecombatMain",
            "decider": 0,
            "kind": "ChooseUpTo",
            "purpose": "choose",
            "stack": [{"name": "Battlewise Valor", "spell": True}],
            "flips": [],
            "taps": [],
            "forced": [],
        }
    )
    for pick in picks:
        writer.act(
            {"action": "Answer", "player": 0, "kind": "ChooseUpTo", "pick": pick},
            position,
        )
    writer.end_scry()
    return export.body


def test_a_scry_that_puts_its_card_on_the_bottom_names_the_card_for_xmage() -> None:
    # Vellum ends the scry once the one card is picked, with no Done answer after it.
    bottom: card_facts.Json = {"pick": "Card", "card": "Island"}
    assert scry_answers(bottom) == ['addTarget(playerA, "Island");']


def test_a_scry_that_keeps_its_card_skips_xmages_bottom_pick() -> None:
    done: card_facts.Json = {"pick": "Done"}
    assert scry_answers(done) == ["addTarget(playerA, TestPlayer.TARGET_SKIP);"]


def test_surveil_queues_the_kept_cards_from_the_bottom_up() -> None:
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
    }
    export = xmage_java.Export(
        card="Otherworldly Gaze", scenario="surveil", method="surveil"
    )
    writer = xmage.Exporter(entry, xmage_java.Faces.load(card_store.STORE), export)
    position = xmage.Position.of(
        {
            "turn": 1,
            "step": "PrecombatMain",
            "decider": 0,
            "kind": "ChooseUpTo",
            "purpose": "surveil",
            "surveil_look": ["Island", "Plains", "Forest"],
            "stack": [],
            "flips": [],
            "taps": [],
            "forced": [],
        }
    )
    writer.act(
        {
            "action": "Answer",
            "player": 0,
            "kind": "ChooseUpTo",
            "pick": {"pick": "Done"},
        },
        position,
    )
    for card in ("Plains", "Forest"):
        writer.act(
            {
                "action": "Answer",
                "player": 0,
                "kind": "ChooseObject",
                "pick": {"pick": "Card", "card": card},
            },
            replace(position, kind="ChooseObject", surveil_look=[]),
        )
    assert export.body == [
        "addTarget(playerA, TestPlayer.TARGET_SKIP);",
        'setChoice(playerA, "Island");',
        'setChoice(playerA, "Forest");',
    ]


def test_what_pays_a_cost_is_told_by_the_prompts_purpose() -> None:
    # Vellum asks a waterbend's permanents as a mana payment and a crew's creatures as a choice
    # of an object, as it asks an effect's: the trace's purpose says which they are.
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
    }
    export = xmage_java.Export(card="Aang's Iceberg", scenario="costs", method="costs")
    writer = xmage.Exporter(entry, xmage_java.Faces.load(card_store.STORE), export)
    position = xmage.Position(
        turn=1,
        step="PrecombatMain",
        decider=0,
        kind="ManaPayment",
        purpose="waterbend",
        stack=[{"name": "Aang's Iceberg"}],
        flips=[],
        taps=[],
        forced=[],
        flashback=[],
        face_down=[],
        creatures=[1, 0],
    )
    crypt: card_facts.Json = {"pick": "Card", "card": "Mana Crypt"}
    writer.answer({"player": 0, "kind": "ManaPayment", "pick": crypt}, position)
    writer.answer(
        {"player": 0, "kind": "ManaPayment", "pick": {"pick": "Done"}}, position
    )
    # XMage asks a cost's one answer, and an effect's only when it stands for several cards.
    forced: card_facts.Json = {"player": 0, "kind": "ChooseObject", "turn": 1}
    forced |= {"step": "PrecombatMain", "pick": {"pick": "Card", "card": "Island"}}
    writer.forced(forced | {"purpose": "crew"}, position)
    writer.forced(forced | {"purpose": "discard"}, position)
    writer.answer(
        forced, replace(position, kind="ChooseObject", purpose="return-to-hand-cost")
    )
    assert export.body == [
        'setChoice(playerA, "Mana Crypt");',
        "setChoice(playerA, TestPlayer.CHOICE_SKIP);",
        'setChoice(playerA, "Island");',
        'setOptionalChoice(playerA, 1, PhaseStep.PRECOMBAT_MAIN, "Island");',
        'setChoice(playerA, "Island");',
    ]


@pytest.mark.parametrize(
    ("spell", "purpose", "color"),
    [
        ("Chord of Calling", "convoke", "Green"),
        ("Reverse Engineer", "improvise", None),
    ],
)
def test_object_payment_attaches_scripted_and_forced_picks_to_one_cast(
    spell: str, purpose: str, color: str | None
) -> None:
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
        "cards": {
            "Gold Myr": {
                "faces": [
                    {
                        "name": "Gold Myr",
                        "abilities": [
                            {
                                "index": "Own 0",
                                "kind": "Mana",
                                "cost": {"parts": [{"action": "Tap", "of": "This"}]},
                                "produces": {"colors": ["White"], "amount": 1},
                            }
                        ],
                    }
                ]
            }
        },
    }
    export = xmage_java.Export(card=spell, scenario="object payment", method="payment")
    faces = xmage_java.Faces.load(card_store.STORE, [spell, "Gold Myr"])
    writer = xmage.Exporter(entry, faces, export)
    cast_spell: card_facts.Json = {
        "action": "Cast",
        "player": 0,
        "card": spell,
        "face": 0,
        "costs": 0,
    }
    first: card_facts.Json = {
        "action": "Answer",
        "player": 0,
        "kind": "ManaPayment",
        "pick": {"pick": "Card", "card": "Gold Myr"},
    }
    second = {**first, "pick": {"pick": "Card", "card": "Watchwolf"}}
    last = {**first, "purpose": purpose}
    paid: card_facts.Json = {
        "source": "Gold Myr",
        "color": "White",
        "amount": 1,
        "restricted": False,
    }
    before = xmage.Position(
        turn=1,
        step="PrecombatMain",
        decider=0,
        kind="Priority",
        purpose="priority",
        stack=[],
        flips=[],
        taps=[],
        forced=[],
        flashback=[],
        face_down=[],
        creatures=[3, 0],
    )
    picking = replace(before, kind="ManaPayment", purpose=purpose, paying_objects=True)
    after = replace(
        before, taps=["Watchwolf", "Gold Myr", "Gold Myr"], forced=[last], mana=[paid]
    )
    writer.actions = [cast_spell, first, second, {"action": "Resolve"}]
    writer.trace = [
        before,
        picking,
        replace(picking, taps=["Gold Myr"], convoke_color=color),
        after,
    ]

    writer.cast(cast_spell, before)
    writer.answer(first, picking)
    writer.answer(second, writer.trace[2])
    writer.forced(last, after)

    mana = 'new ManaTap("Gold Myr", "{T}: Add {W}", "White", 1)'
    answer = xmage_java.java_string(color) if color else "null"
    assert export.body[-2:] == [
        f'castSpell(1, PhaseStep.PRECOMBAT_MAIN, playerA, "{spell}");',
        f'setCastPayment(playerA, "{purpose.capitalize()}", new ManaTap[] {{{mana}}}, '
        f'new ObjectTap[] {{new ObjectTap("Gold Myr", null), new ObjectTap("Watchwolf", {answer}), '
        'new ObjectTap("Gold Myr", null)});',
    ]

    # A third Gold Myr made mana. The trace must distinguish that source from both picks.
    after.mana.clear()
    with pytest.raises(card_facts.Unsupported, match="records no mana"):
        writer.cast(cast_spell, before)


@pytest.mark.parametrize(
    ("attacker", "source"),
    [
        ("Colossal Dreadmaw", "Colossal Dreadmaw"),
        ("Human Knight Token", "Forth Eorlingas!"),
    ],
)
def test_a_blocked_trampler_queues_lethal_damage_for_its_lone_blocker(
    attacker: str, source: str
) -> None:
    # XMage asks how to divide damage even with one blocker. Vellum assigns the
    # 2/1 lethal damage and the rest to the player, so playerA answers 1.
    blocker = "Snapcaster Mage"
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
        "cards": {},
    }
    export = xmage_java.Export(card=attacker, scenario="trample", method="trample")
    faces = xmage_java.Faces.load(card_store.STORE, [source, blocker])
    writer = xmage.Exporter(entry, faces, export)
    position = xmage.Position(
        turn=1,
        step="DeclareBlockers",
        decider=1,
        kind="Blocker",
        purpose="block",
        stack=[],
        flips=[],
        taps=[],
        forced=[],
        flashback=[],
        face_down=[],
        creatures=[1, 1],
    )
    writer.answer(
        {"player": 0, "kind": "Attacker", "pick": {"pick": "Card", "card": attacker}},
        replace(position, step="DeclareAttackers", decider=0, kind="Attacker"),
    )
    writer.answer(
        {"player": 1, "kind": "Blocker", "pick": {"pick": "Card", "card": blocker}},
        position,
    )
    assert export.body == [
        f'attack(1, playerA, "{attacker}", playerB);',
        f'block(1, playerB, "{blocker}", "{attacker}");',
        "setChoiceAmount(playerA, 1);",
    ]


@pytest.mark.parametrize("accept", ["Yes", "No"])
def test_optional_hand_move_queues_the_yes_or_no_before_the_card(accept: str) -> None:
    card, land = "Gadget", "Plains"
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
        "cards": {
            card: {
                "faces": [
                    {
                        "name": card,
                        "abilities": [
                            {
                                "instructions": [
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
        },
    }
    export = xmage_java.Export(card=card, scenario="attack", method="attack")
    faces = xmage_java.Faces.load(card_store.STORE, [land])
    writer = xmage.Exporter(entry, faces, export)
    position = xmage.Position.of(
        {
            "turn": 1,
            "step": "DeclareAttackers",
            "decider": 0,
            "kind": "YesNo",
            "purpose": "look",
            "stack": [{"name": card, "spell": False}],
            "flips": [],
            "taps": [],
            "forced": [],
        }
    )
    writer.answer({"player": 0, "kind": "YesNo", "pick": {"pick": accept}}, position)
    if accept == "Yes":
        writer.answer(
            {
                "player": 0,
                "kind": "ChooseObject",
                "pick": {"pick": "Card", "card": land},
            },
            position,
        )
        assert export.body == [
            "setChoice(playerA, true);",
            'setChoice(playerA, "Plains");',
        ]
    else:
        assert export.body == ["setChoice(playerA, false);"]


@pytest.mark.parametrize("aim", ["default", "scripted", "forced"])
def test_a_forced_attacker_is_exported(aim: str) -> None:
    attacker, walker = "Wetland Sambar", "Jace, the Mind Sculptor"
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
        "cards": {},
    }
    export = xmage_java.Export(card=attacker, scenario="forced", method="forced")
    faces = xmage_java.Faces.load(card_store.STORE, [attacker, walker])
    writer = xmage.Exporter(entry, faces, export)
    forced: card_facts.Json = {
        "player": 0,
        "turn": 1,
        "step": "DeclareAttackers",
        "kind": "Attacker",
        "pick": {"pick": "Card", "card": attacker},
    }
    position = xmage.Position(
        turn=1,
        step="CombatDamage",
        decider=0,
        kind=None,
        purpose=None,
        stack=[],
        flips=[],
        taps=[],
        forced=[forced],
        flashback=[],
        face_down=[],
        creatures=[1, 1],
    )
    target: card_facts.Json = {
        **forced,
        "action": "Answer",
        "kind": "AttackTarget",
        "pick": {"pick": "Card", "card": walker},
    }
    if aim == "scripted":
        position = replace(
            position, step="DeclareAttackers", kind="AttackTarget", purpose="attack"
        )
        writer.actions = [target]
        writer.trace = [position]
    elif aim == "forced":
        position.forced.append(target)

    for answer in position.forced:
        writer.forced(answer, position)
    if aim == "scripted":
        writer.answer(target, position)

    defender = "playerB" if aim == "default" else f'"{walker}"'
    assert export.body == [f'attack(1, playerA, "{attacker}", {defender});']


def test_a_block_target_among_multiple_attackers_is_exported() -> None:
    first, second, blocker = "Grizzly Bears", "Wetland Sambar", "Snapcaster Mage"
    blocker_pick: card_facts.Json = {
        "player": 1,
        "kind": "Blocker",
        "pick": {"pick": "Card", "card": blocker},
    }
    target: card_facts.Json = {
        "player": 1,
        "kind": "BlockTarget",
        "pick": {"pick": "Card", "card": second},
    }
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [blocker_pick, target],
        "cards": {},
    }
    export = xmage_java.Export(card=first, scenario="blocks", method="blocks")
    faces = xmage_java.Faces.load(card_store.STORE, [first, second, blocker])
    writer = xmage.Exporter(entry, faces, export)
    position = xmage.Position(
        turn=1,
        step="DeclareBlockers",
        decider=1,
        kind="Blocker",
        purpose="block",
        stack=[],
        flips=[],
        taps=[],
        forced=[],
        flashback=[],
        face_down=[],
        creatures=[2, 1],
    )
    writer.trace = [position, position]
    writer.combat.attackers[1] = [first, second]
    writer.answer(blocker_pick, position)
    assert export.body == ['block(1, playerB, "Snapcaster Mage", "Wetland Sambar");']
    assert id(target) in writer.taken


@pytest.mark.parametrize(
    ("pick", "expected"),
    [
        # Kept: XMage asks whether to change the target, and Vellum's pick is the one it has.
        ({"pick": "Player", "player": 1}, ["setChoice(playerB, false);"]),
        # Changed: yes, then the new target.
        (
            {"pick": "Player", "player": 0},
            ["setChoice(playerB, true);", "addTarget(playerB, playerB);"],
        ),
    ],
)
def test_a_copys_new_target_answers_xmages_change_question(
    pick: card_facts.Json, expected: list[str]
) -> None:
    # Fork's copy of a Lightning Bolt aimed at player 1; player 0 (playerB) controls it.
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 1, "step": "PrecombatMain"},
        "actions": [],
        "cards": {},
    }
    export = xmage_java.Export(card="Fork", scenario="fork", method="fork")
    faces = xmage_java.Faces.load(card_store.STORE, ["Fork", "Lightning Bolt"])
    writer = xmage.Exporter(entry, faces, export)
    position = xmage.Position(
        turn=1,
        step="PrecombatMain",
        decider=0,
        kind="Target",
        purpose="target",
        stack=[{"name": "Lightning Bolt", "spell": True, "controller": 1}],
        flips=[],
        taps=[],
        forced=[],
        flashback=[],
        face_down=[],
        creatures=[0, 0],
        kept={"pick": "Player", "player": 1},
    )
    writer.answer({"player": 0, "kind": "Target", "pick": pick}, position)
    assert export.body == expected
    assert writer.retargeted == "playerB"


@pytest.mark.parametrize(
    ("card", "answer"),
    [
        ("Pithing Needle", "Black Lotus"),
        ("Painter's Servant", "[choice_skip]"),
        ("Cavern of Souls", "[choice_skip]"),
    ],
)
def test_setup_answers_as_enters_choices_without_changing_the_game(
    card: str, answer: str
) -> None:
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
    }
    export = xmage_java.Export(card="Generated", scenario="setup", method="setup")
    faces = xmage_java.Faces.load(card_store.STORE, [card])
    writer = xmage.Exporter(entry, faces, export)
    permanent: card_facts.Json = {
        "card": card,
        "face": False,
        "tapped": False,
        "counters": None,
    }
    writer.permanent("playerB", permanent, "Upkeep", 0)
    assert export.body == [
        f'addCard(Zone.BATTLEFIELD, playerB, "{card}", 1, false);',
        f'setChoice(playerB, "{answer}");',
    ]


def test_player_as_tapped_permanents_are_tapped_after_xmages_untap_step() -> None:
    # XMage plays turn 1 from its untap step, which untapped a Thieving Skydiver the
    # scenario started tapped, so Builder's Blessing gave it +0/+2 in XMage only.
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
    }
    export = xmage_java.Export(card="Generated", scenario="setup", method="setup")
    faces = xmage_java.Faces.load(card_store.STORE, ["Wetland Sambar"])
    writer = xmage.Exporter(entry, faces, export)
    permanent: card_facts.Json = {
        "card": "Wetland Sambar",
        "face": False,
        "tapped": True,
        "counters": None,
    }
    writer.permanent("playerA", permanent, "PrecombatMain", 0)
    writer.permanent("playerB", permanent, "PrecombatMain", 0)
    assert export.body == [
        'addCard(Zone.BATTLEFIELD, playerA, "Wetland Sambar", 1, false);',
        'tapAtStart(playerA, PhaseStep.PRECOMBAT_MAIN, "Wetland Sambar");',
        'addCard(Zone.BATTLEFIELD, playerB, "Wetland Sambar", 1, true);',
    ]


def test_setup_sagas_keep_their_individual_lore_totals() -> None:
    name = "The Eldest Reborn"
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
    }
    export = xmage_java.Export(card=name, scenario="setup", method="setup")
    faces = xmage_java.Faces.load(card_store.STORE, [name])
    writer = xmage.Exporter(entry, faces, export)
    permanent: card_facts.Json = {
        "card": name,
        "face": False,
        "tapped": False,
        "counters": None,
    }
    writer.permanent("playerA", permanent, "PrecombatMain", 0)
    permanent["counters"] = {"kind": "Lore", "count": 2}
    writer.permanent("playerA", permanent, "PrecombatMain", 1)
    assert export.body == [
        'addCard(Zone.BATTLEFIELD, playerA, "The Eldest Reborn@vellum_lore_playerA_0", 1, false);',
        'setLoreAtStart(playerA, "vellum_lore_playerA_0", 0);',
        'addCard(Zone.BATTLEFIELD, playerA, "The Eldest Reborn@vellum_lore_playerA_1", 1, false);',
        'setLoreAtStart(playerA, "vellum_lore_playerA_1", 2);',
    ]


def test_xmage_cards_skips_set_entries_that_are_commented_out(tmp_path: Path) -> None:
    # XMage's set files list unimplemented cards on commented-out lines. Counting them
    # exported scenarios naming Mind Bend, which XMage then could not find.
    sets = tmp_path / "Mage.Sets" / "src" / "mage" / "sets"
    sets.mkdir(parents=True)
    (sets / "Mirage.java").write_text(
        '        cards.add(new SetCardInfo("Mind Stone", 1, Rarity.COMMON, X.class));\n'
        '//        cards.add(new SetCardInfo("Mind Bend", 77, Rarity.UNCOMMON, Y.class));\n'
    )
    assert xmage_java.xmage_cards(tmp_path) == {"Mind Stone"}


def test_a_permanent_enters_with_the_counters_its_text_says() -> None:
    oracle = (
        "Dark Depths enters with ten ice counters on it.\n{3}: Remove an ice counter."
    )
    assert xmage_java.entering_counters(oracle, "Ice") == 10
    assert xmage_java.entering_counters(oracle, "Time") == 0
    assert xmage_java.entering_counters("Draw a card.", "Ice") == 0
    assert (
        xmage_java.entering_counters(
            "Kalonian Hydra enters with four +1/+1 counters on it.", "PlusOne"
        )
        == 4
    )


def test_outcomes_are_checked_once_the_game_has_run() -> None:
    def player(seat: object) -> str:
        return "playerA" if seat == 1 else "playerB"

    draw: card_facts.Json = {"assert": "Outcome", "outcome": {"ending": "Draw"}}
    assert xmage_java.outcome_lines(draw, player) == [
        'org.junit.Assert.assertTrue("a draw", currentGame.isADraw());'
    ]
    win: card_facts.Json = {
        "assert": "Outcome",
        "outcome": {"ending": "Win", "player": 0},
    }
    assert xmage_java.outcome_lines(win, player) == [
        'org.junit.Assert.assertTrue("playerB won", playerB.hasWon());'
    ]


def test_exact_mana_values_keep_each_snapshot_controllers_identity() -> None:
    entry = next(
        e for e in json.loads(FIXTURE.read_text()) if e["card"] == "Mana Drain"
    )
    name = "Jace, Telepath Unbound"
    entry["actions"] = [
        {
            "action": "Assert",
            "assertion": {
                "assert": "ManaValue",
                "object": {
                    "zone": "Battlefield",
                    "player": seat,
                    "name": name,
                    "index": 0,
                },
                "value": value,
            },
        }
        for seat, value in [(1, 2), (0, 0)]
    ]
    entry["trace"] = [entry["trace"][0]] * 3
    export = xmage_export.export_one(
        entry, 1, xmage_java.Faces.load(card_store.STORE), XMAGE_CARDS
    )
    assert not export.unsupported
    assert not export.skipped
    for player, value in [("playerA", 2), ("playerB", 0)]:
        expression = f'assertPermanentManaValue(snapshotObject({player}, Zone.BATTLEFIELD, "{name}", 0), {value})'
        assert any(expression in line for line in export.body)

    entry["trace"][0] = {**entry["trace"][0], "kind": "ChooseUpTo"}
    export = xmage_export.export_one(
        entry, 1, xmage_java.Faces.load(card_store.STORE), XMAGE_CARDS
    )
    assert export.skipped == ["ManaValue: in the middle of a ChooseUpTo decision"]


def test_a_may_search_with_no_matches_queues_no_target_skip() -> None:
    # VellumScenarioTest.chooseTarget returns false for TargetCardInLibrary when no card
    # matches, so an empty optional search consumes only the Yes/No choice.
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
        "cards": {
            "Liliana's Shade": {
                "shape": "Single",
                "faces": [
                    {
                        "name": "Liliana's Shade",
                        "abilities": [
                            {
                                "kind": "Triggered",
                                "instructions": [{"kind": "Search", "may": True}],
                            }
                        ],
                    }
                ],
            }
        },
    }
    export = xmage_java.Export(
        card="Liliana's Shade", scenario="empty search", method="emptySearch"
    )
    writer = xmage.Exporter(entry, xmage_java.Faces.load(card_store.STORE), export)
    position = xmage.Position(
        turn=1,
        step="PrecombatMain",
        decider=0,
        kind="YesNo",
        purpose="may",
        stack=[{"name": "Liliana's Shade"}],
        flips=[],
        taps=[],
        forced=[],
        flashback=[],
        face_down=[],
        creatures=[1, 0],
    )
    writer.answer({"player": 0, "kind": "YesNo", "pick": {"pick": "Yes"}}, position)
    assert export.body == ["setChoice(playerA, true);"]


def test_payments_with_mana_choice_replay_recorded_taps_when_made_text_matches() -> (
    None
):
    # A land with a tap ability and a tap-and-sacrifice ability (such as Svyelunite Temple)
    # has mana_choice, but tapping it for {U} has an exact made_text and should not be left
    # to XMage's non-deterministic auto-tapper.
    name = "Get Lost on a creature gives two Maps; one explores a land into hand"
    dump = json.loads(FIXTURE.read_text())
    entry = next(e for e in dump if e["name"] == name)
    entry["cards"]["Plains"]["faces"][0]["abilities"].append(
        {
            "index": "Own 1",
            "kind": "Mana",
            "cost": {
                "parts": [
                    {"action": "Tap", "of": "This"},
                    {"action": "Sacrifice", "of": "This"},
                ]
            },
            "produces": {"colors": ["White"], "amount": 2},
        }
    )
    for pos in entry["trace"]:
        if pos.get("taps"):
            pos["mana"] = [
                {"source": name, "color": "White", "restricted": False}
                for name in pos["taps"]
            ]
    faces = xmage_java.Faces.load(card_store.STORE)
    export = xmage_export.export_one(entry, 1, faces, XMAGE_CARDS)
    assert export.unsupported is None, export.unsupported
    tap = 'tapSource(1, PhaseStep.PRECOMBAT_MAIN, playerB, "Plains", "{T}: Add {W}");'
    assert export.body.count(tap) == 2


def test_shared_scenario_is_unsupported() -> None:
    entry: dict[str, object] = {
        "card": "Island",
        "name": "shared",
        "setup": {"shared": {"library": ["Island"], "graveyard": []}},
    }
    faces = xmage_java.Faces.load(card_store.STORE)
    export = xmage_export.export_one(entry, 1, faces, XMAGE_CARDS)
    assert export.unsupported == "no oracle plays a shared library"


def test_priced_mana_text_stops_before_a_reference_to_the_card_itself() -> None:
    # XMage writes "this land" as the card's name, so the selecting text ends before it.
    ability: dict[str, object] = {"kind": "Mana", "produces": {"amount": 0}}
    text = mana_symbols.priced_mana_text(
        [ability],
        [
            "{T}: Add {C}. If a card is exiled with this land, add {C}{C} instead.",
            "{T}: Return the exiled card to its owner's hand.",
        ],
    )
    assert text == "{T}: Add {C}. If a card is exiled with"


def test_a_mana_ability_that_removes_a_counter_is_tapped_by_its_text_as_xmage_writes_it() -> (
    None
):
    # "{T}, Remove a mining counter from this land:" has no mana price, but XMage is told which
    # ability to activate, and writes the source the counter is removed from as "{this}".
    ability: dict[str, object] = {
        "kind": "Mana",
        "cost": {
            "parts": [
                {"action": "Tap", "of": "This"},
                {"action": "RemoveCounter", "of": "This", "counter": "Mining"},
            ]
        },
        "produces": {
            "amount": 1,
            "colors": ["White", "Blue", "Black", "Red", "Green"],
        },
    }
    paragraph = (
        "{T}, Remove a mining counter from this land: Add one mana of any color. If there "
        "are no mining counters on this land, sacrifice it."
    )
    text = mana_symbols.priced_ability_text(ability, [paragraph])
    assert text == (
        "{T}, Remove a mining counter from this land: Add one mana of any color"
    )
    assert card_facts.Cards.tap_source(
        "1, PhaseStep.PRECOMBAT_MAIN", "playerA", "Mine", text
    ) == (
        'tapSource(1, PhaseStep.PRECOMBAT_MAIN, playerA, "Mine", '
        '"{T}, Remove a mining counter from {this}: Add one mana of any color");'
    )


@pytest.mark.parametrize("count", [1, 2])
def test_conditional_dig_groups_the_number_of_hand_picks_asked_at_resolution(
    count: int,
) -> None:
    source = "Dig Spell"
    instruction = {"kind": "Dig", "take": {"base": 1, "instead": 2}, "rest": "Any"}
    ability = {"index": "Own 0", "kind": "Spell", "instructions": [instruction]}
    entry: card_facts.Json = {
        "setup": {"turn": 1, "active": 0, "step": "PrecombatMain"},
        "actions": [],
        "cards": {source: {"faces": [{"name": source, "abilities": [ability]}]}},
    }
    export = xmage_java.Export(card=source, scenario="dig", method="dig")
    writer = xmage.Exporter(entry, xmage_java.Faces.load(card_store.STORE), export)
    trace: card_facts.Json = {
        "turn": 1,
        "step": "PrecombatMain",
        "decider": 0,
        "kind": "ChooseObject",
        "purpose": "arrange",
        "stack": [{"name": source}],
        "flips": [],
        "taps": [],
        "forced": [],
    }
    hand = ["Island", "Plains"][:count]
    for remaining, name in zip(range(count, 0, -1), hand, strict=True):
        writer.answer(
            {
                "player": 0,
                "kind": "ChooseObject",
                "pick": {"pick": "Card", "card": name},
            },
            xmage.Position.of({**trace, "hand_picks_remaining": remaining}),
        )
    writer.answer(
        {
            "player": 0,
            "kind": "ChooseObject",
            "pick": {"pick": "Card", "card": "Swamp"},
        },
        xmage.Position.of(trace),
    )
    assert export.body == [
        f'addTarget(playerA, "{"^".join(hand)}");',
        'setChoice(playerA, "Swamp");',
    ]


@pytest.mark.parametrize("take", [2, {"base": 1, "instead": 2}])
def test_automatic_dig_queues_each_complete_look_in_resolution_order(
    take: int | dict[str, int],
) -> None:
    source = "Dig Spell"
    instruction = {"kind": "Dig", "take": take, "rest": "Any"}
    ability = {"index": "Own 0", "kind": "Spell", "instructions": [instruction]}
    player = {
        "life": 20,
        "hand": [],
        "battlefield": [],
        "graveyard": [],
        "exile": [],
        "library": [],
    }
    entry: card_facts.Json = {
        "setup": {
            "turn": 1,
            "active": 1,
            "step": "PrecombatMain",
            "seed": 0,
            "players": [player, player],
        },
        "actions": [{"action": "AdvanceTo", "turn": 1, "step": "PrecombatMain"}],
        "cards": {source: {"faces": [{"name": source, "abilities": [ability]}]}},
        "trace": [
            {
                "turn": 1,
                "step": "PrecombatMain",
                "decider": 1,
                "kind": "Priority",
                "stack": [],
                "flips": [],
                "taps": [],
                "forced": [
                    {
                        "kind": "ChooseObject",
                        "purpose": "put-back",
                        "player": 0,
                        "pick": {"pick": "Card", "card": "Swamp"},
                    }
                ],
                "automatic_takes": [
                    {
                        "source": source,
                        "player": 0,
                        "cards": ["Island", "Island"],
                        "after_forced": 0,
                    },
                    {
                        "source": source,
                        "player": 1,
                        "cards": ["Plains"],
                        "after_forced": 1,
                    },
                    {
                        "source": "Unrecognized Effect",
                        "player": 0,
                        "cards": ["Mountain"],
                        "after_forced": 1,
                    },
                ],
            }
        ],
    }
    export = xmage_java.Export(card=source, scenario="dig", method="dig")
    writer = xmage.Exporter(entry, xmage_java.Faces.load(card_store.STORE), export)
    if isinstance(take, int):
        writer.take_pending = source
    writer.run()
    assert [line for line in export.body if line.startswith("addTarget(")] == [
        'addTarget(playerB, "Island^Island");',
        'addTarget(playerB, "Swamp");',
        'addTarget(playerA, "Plains");',
    ]


def test_sunburst_and_bloodthirst_reminder_text_gives_no_starting_counters() -> None:
    sunburst = (
        "Sunburst (This artifact enters with a charge counter on it for each color of "
        "mana spent to cast it.)"
    )
    bloodthirst = (
        "Bloodthirst 2 (If an opponent was dealt damage this turn, this creature enters "
        "with two +1/+1 counters on it.)"
    )
    assert xmage_java.entering_counters(sunburst, "Charge") == 0
    assert xmage_java.entering_counters(bloodthirst, "PlusOne") == 0

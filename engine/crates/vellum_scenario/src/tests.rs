//! The runner on test cards: what it accepts, and what it refuses.

use vellum_engine::card::{
    Ability, CardDef, Castings, Face, FaceIx, ManaColor, ManaCost, ManaSet, ObjectAbility, Subtype,
    Subtypes, Types,
};
use vellum_engine::state::LinkKind;
use vellum_engine::{CardTable, DecisionKind, Seat, TurnStep, Zone};

use crate::prelude::ME;
use crate::{Action, Assertion, Ending, P0, P1, Permanent, Pick, Scenario, run, to_json};

static LAND: CardDef = CardDef {
    name: "Test Land",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        subtypes: vellum_card::SubtypeWords::new(Subtypes::of(&[Subtype::Plains])),
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::White))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static OTHER: CardDef = CardDef {
    name: "Other Land",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static BEAR: CardDef = CardDef {
    name: "Test Bear",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::new(1, [1, 0, 0, 0, 0, 0]),
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CYCLER: CardDef = CardDef {
    name: "Test Cycler",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        cost: ManaCost::generic(5),
        types: Types::SORCERY,
        abilities: &[Ability::cycling(ManaCost::generic(1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// The basic land `FILLER_LIBRARY` fills a library with when a scenario gives none.
static ISLAND: CardDef = CardDef {
    name: "Island",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        subtypes: vellum_card::SubtypeWords::new(Subtypes::of(&[Subtype::Island])),
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::Blue))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static MODAL: CardDef = vellum_card::card_with_shape(
    "Test Modal",
    vellum_card::definition::Shape::Modal,
    &[
        Face::EMPTY.types(Types::LAND),
        Face::EMPTY
            .named("Test Modal Back")
            .cost(ManaCost::generic(1))
            .types(Types::CREATURE)
            .power_toughness(2, 2),
    ],
);

mod multiplayer;

static CARDS: CardTable = CardTable::new(&[&LAND, &OTHER, &BEAR, &CYCLER, &ISLAND, &MODAL]);

const L: &str = "Test Land";
/// Nine cards: one too many to keep after playing a land, and two kinds to discard.
const NINE: &[&str] = &[L, L, L, L, L, L, L, L, "Other Land"];

const fn count(player: Seat, zone: Zone, n: u8) -> Action {
    Action::Assert {
        assertion: Assertion::Count {
            player,
            zone,
            card: None,
            count: n,
        },
    }
}

fn error(scenario: &Scenario) -> String {
    run(&CARDS, scenario).unwrap_err().to_string()
}

#[test]
fn a_scenario_casts_the_chosen_face() {
    const S: Scenario = Scenario::new("cast the back face")
        .hand(P0, &["Test Modal"])
        .battlefield(P0, &[L])
        .actions(&[
            ME.casts_face("Test Modal", FaceIx::BACK),
            Action::Resolve,
            Action::Assert {
                assertion: Assertion::Pt {
                    player: P0,
                    card: "Test Modal Back",
                    token: false,
                    power: 2,
                    toughness: 2,
                },
            },
        ]);
    run(&CARDS, &S).unwrap();
}

#[test]
fn a_scenario_with_an_oversized_deck_runs_its_actions_in_large() {
    const LARGE: Scenario = Scenario::new("large deck")
        .at(1, P0, TurnStep::PrecombatMain)
        .library(P0, &[L; 61])
        .hand(P0, &[L])
        .actions(&[
            Action::PlayLand {
                player: P0,
                card: L,
            },
            count(P0, Zone::Battlefield, 1),
            count(P0, Zone::Library, 61),
        ]);
    const WRONG: Scenario = LARGE.actions(&[count(P0, Zone::Library, 60)]);
    crate::plays_alike_in_both_layouts(&CARDS, &LARGE).unwrap();
    for slots in crate::Slots::ALL {
        crate::trace_with(&CARDS, &LARGE, slots).unwrap();
    }

    let failure = crate::plays_alike_in_both_layouts(&CARDS, &WRONG).unwrap_err();
    assert_eq!(failure.action, Some(0));
    assert!(failure.message.contains("expected 60, found 61"));
}

#[test]
fn a_scenario_sets_up_its_position() {
    const S: Scenario = Scenario::new("setup")
        .at(4, P1, TurnStep::PostcombatMain)
        .life(P0, 7)
        .hand(P1, &[L, "Other Land"])
        .permanents(P0, &[Permanent::new(L).tapped(), Permanent::new(L)])
        .graveyard(P1, &[L])
        .exile(P0, &["Other Land"])
        .library(P0, &[L, L])
        .actions(&[
            Action::Assert {
                assertion: Assertion::Decision {
                    player: P1,
                    kind: DecisionKind::Priority,
                    candidates: 3,
                },
            },
            Action::Assert {
                assertion: Assertion::Life {
                    player: P0,
                    life: 7,
                },
            },
            Action::Assert {
                assertion: Assertion::Tapped {
                    player: P0,
                    card: L,
                    count: 1,
                },
            },
            count(P0, Zone::Battlefield, 2),
            count(P0, Zone::Exile, 1),
            count(P0, Zone::Library, 2),
            count(P1, Zone::Hand, 2),
            count(P1, Zone::Graveyard, 1),
        ]);
    run(&CARDS, &S).unwrap();
}

/// Cards a setup exiles with a permanent are linked to it, as its ability would have linked
/// them (CR 607.2a); the run checks the engine's invariants at each step.
#[test]
fn a_permanent_starts_with_cards_exiled_with_it() {
    const S: Scenario = Scenario::new("exiled with")
        .permanents(
            P0,
            &[Permanent::new(L).exiled_with(&["Other Land", "Other Land"])],
        )
        .actions(&[count(P0, Zone::Exile, 2)]);
    run(&CARDS, &S).unwrap();
    let (_, s) = crate::position(&CARDS, &S).unwrap();
    let host = s.battlefield()[0];
    assert_eq!(
        s.linked(LinkKind::ExiledWith, s.object_ref(host)).count(),
        2
    );
}

#[test]
fn a_scenario_casts_resolves_activates_and_attacks() {
    const BEAR: &str = "Test Bear";
    const S: Scenario = Scenario::new("cast and attack")
        .hand(P0, &[BEAR, "Test Cycler"])
        .permanents(
            P0,
            &[Permanent::new(L), Permanent::new(L), Permanent::new(L)],
        )
        .library(P0, &[L, L])
        .library(P1, &[L])
        .actions(&[
            Action::Cast {
                player: P0,
                card: BEAR,
                face: FaceIx::FRONT,
                costs: Castings::NONE,
            },
            Action::Assert {
                assertion: Assertion::Stack { count: 1 },
            },
            Action::Resolve,
            Action::Assert {
                assertion: Assertion::Stack { count: 0 },
            },
            Action::Assert {
                assertion: Assertion::Pt {
                    player: P0,
                    card: BEAR,
                    token: false,
                    power: 2,
                    toughness: 2,
                },
            },
            Action::Assert {
                assertion: Assertion::Creature {
                    player: P0,
                    card: BEAR,
                    creature: true,
                },
            },
            Action::Activate {
                player: P0,
                card: "Test Cycler",
                ability: ObjectAbility::own(0),
            },
            Action::Resolve,
            count(P0, Zone::Hand, 1),
            count(P0, Zone::Graveyard, 1),
            Action::AdvanceTo {
                turn: 3,
                step: TurnStep::BeginningOfCombat,
            },
            Action::Answer {
                player: P0,
                kind: DecisionKind::Priority,
                pick: Pick::Pass,
            },
            Action::Answer {
                player: P0,
                kind: DecisionKind::Attacker,
                pick: Pick::Card { card: BEAR },
            },
            Action::Assert {
                assertion: Assertion::Attacking {
                    player: P0,
                    card: BEAR,
                    count: 1,
                },
            },
            Action::AdvanceTo {
                turn: 3,
                step: TurnStep::EndOfCombat,
            },
            Action::Assert {
                assertion: Assertion::Life {
                    player: P1,
                    life: 18,
                },
            },
            Action::Assert {
                assertion: Assertion::Controls {
                    player: P1,
                    card: BEAR,
                    count: 0,
                },
            },
        ]);
    run(&CARDS, &S).unwrap();
}

#[test]
fn a_scripted_game_plays_lands_discards_and_reaches_the_next_turn() {
    // Eight cards in hand after the land: the cleanup step asks for a discard, scripted here.
    const S: Scenario = Scenario::new("discard")
        .hand(P0, NINE)
        .library(P1, &[L])
        .actions(&[
            Action::PlayLand {
                player: P0,
                card: L,
            },
            // Only passing is left: the advance stops there all the same.
            Action::AdvanceTo {
                turn: 1,
                step: TurnStep::End,
            },
            Action::Assert {
                assertion: Assertion::Decision {
                    player: P0,
                    kind: DecisionKind::Priority,
                    candidates: 1,
                },
            },
            Action::Answer {
                player: P0,
                kind: DecisionKind::Priority,
                pick: Pick::Pass,
            },
            Action::Answer {
                player: P0,
                kind: DecisionKind::ChooseObject,
                pick: Pick::Card { card: L },
            },
            Action::AdvanceTo {
                turn: 2,
                step: TurnStep::PrecombatMain,
            },
            count(P0, Zone::Hand, 7),
            count(P0, Zone::Graveyard, 1),
            count(P1, Zone::Hand, 1),
            Action::Assert {
                assertion: Assertion::Outcome {
                    outcome: Ending::InProgress,
                },
            },
        ]);
    run(&CARDS, &S).unwrap();
}

#[test]
fn an_unscripted_decision_fails_the_scenario() {
    // The advance would pass through the cleanup step's discard.
    const S: Scenario = Scenario::new("unscripted")
        .hand(P0, NINE)
        .library(P1, &[L])
        .actions(&[Action::AdvanceTo {
            turn: 2,
            step: TurnStep::Upkeep,
        }]);
    let e = error(&S);
    assert!(
        e.contains("action 0: unscripted decision: player 0 ChooseObject (cleanup)"),
        "{e}"
    );
}

#[test]
fn an_answer_for_another_decision_fails_the_scenario() {
    const S: Scenario = Scenario::new("wrong answer")
        .hand(P0, &[L])
        .actions(&[Action::PlayLand {
            player: P1,
            card: L,
        }]);
    let e = error(&S);
    assert!(e.contains("unscripted decision: player 0 Priority"), "{e}");
}

#[test]
fn a_false_assertion_fails_the_scenario() {
    const S: Scenario = Scenario::new("false").hand(P0, &[L]).actions(&[
        Action::PlayLand {
            player: P0,
            card: L,
        },
        Action::AdvanceTo {
            turn: 1,
            step: TurnStep::PostcombatMain,
        },
        count(P0, Zone::Battlefield, 2),
    ]);
    let e = error(&S);
    assert!(
        e.contains("action 2") && e.contains("expected 2, found 1"),
        "{e}"
    );
}

#[test]
fn a_card_that_is_not_offered_fails_the_scenario() {
    const S: Scenario = Scenario::new("not offered")
        .hand(P0, &[L])
        .actions(&[Action::PlayLand {
            player: P0,
            card: "Other Land",
        }]);
    let e = error(&S);
    assert!(e.contains("playing Other Land is not offered"), "{e}");
}

#[test]
fn advancing_to_a_step_without_priority_fails_the_scenario() {
    const S: Scenario = Scenario::new("untap")
        .library(P1, &[L])
        .actions(&[Action::AdvanceTo {
            turn: 2,
            step: TurnStep::Untap,
        }]);
    let e = error(&S);
    assert!(e.contains("passed turn 2 Untap without stopping"), "{e}");
}

#[test]
fn a_game_that_ends_first_fails_an_advance() {
    // The player on the draw has no library: they lose in their draw step.
    const S: Scenario = Scenario::new("decked")
        .library(P0, &[])
        .library(P1, &[])
        .actions(&[
            Action::AdvanceTo {
                turn: 3,
                step: TurnStep::PrecombatMain,
            },
            Action::Assert {
                assertion: Assertion::Outcome {
                    outcome: Ending::Win { player: P0 },
                },
            },
        ]);
    const T: Scenario = Scenario::new("decked")
        .library(P0, &[])
        .library(P1, &[])
        .actions(&[Action::Assert {
            assertion: Assertion::Outcome {
                outcome: Ending::Win { player: P0 },
            },
        }]);
    let e = error(&S);
    assert!(e.contains("action 0: the game is over (Win(P0))"), "{e}");
    run(&CARDS, &T).unwrap();
}

#[test]
fn scenarios_serialize_with_engine_names() {
    const S: Scenario = Scenario::new("json").hand(P0, &[L]).actions(&[
        Action::AdvanceTo {
            turn: 1,
            step: TurnStep::End,
        },
        Action::activate(P1, L, 0),
        Action::activate_granted(P0, L, 1),
    ]);
    let json: serde_json::Value = serde_json::from_str(&to_json(&CARDS, &[(L, &[S])])).unwrap();
    assert_eq!(json[0]["card"], L);
    assert_eq!(json[0]["name"], "json");
    assert_eq!(json[0]["setup"]["step"], "PrecombatMain");
    assert_eq!(json[0]["setup"]["players"][0]["hand"][0], L);
    assert_eq!(json[0]["actions"][0]["action"], "AdvanceTo");
    assert_eq!(json[0]["actions"][0]["step"], "End");
    assert_eq!(json[0]["actions"][1]["player"], 1);
    assert_eq!(json[0]["actions"][1]["ability"]["Own"], 0);
    assert_eq!(json[0]["actions"][2]["player"], 0);
    assert_eq!(json[0]["actions"][2]["ability"]["Granted"], 1);
    // Player 1 never holds priority in turn 1's end step.
    let failure = json[0]["failure"].as_str().unwrap();
    assert!(failure.starts_with("json: action 1: "), "{failure}");
    assert!(json[0].get("trace").is_none());
}

#[test]
fn the_dump_traces_where_each_action_began() {
    const B: &str = "Test Bear";
    const S: Scenario = Scenario::new("traced")
        .hand(P0, &[B])
        .permanents(P0, &[Permanent::new(L), Permanent::new(L)])
        .actions(&[
            Action::cast(P0, B),
            Action::Resolve,
            Action::assert(Assertion::Stack { count: 0 }),
        ]);
    let json: serde_json::Value = serde_json::from_str(&to_json(&CARDS, &[(B, &[S])])).unwrap();
    let trace = json[0]["trace"]
        .as_array()
        .unwrap_or_else(|| panic!("{}", json[0]["failure"]));
    // The scenario's three actions, then its final snapshot's assertions.
    assert_eq!(json[0]["snapshot"], 3);
    let actions = json[0]["actions"].as_array().unwrap();
    assert_eq!(trace.len(), actions.len());
    assert!(actions[3..].iter().all(|a| a["action"] == "Assert"));
    assert!(actions[3..].contains(&serde_json::json!({
        "action": "Assert",
        "assertion": {"assert": "Controls", "player": 0, "card": B, "count": 1},
    })));
    assert_eq!(trace[0]["turn"], 1);
    assert_eq!(trace[0]["step"], "PrecombatMain");
    assert_eq!(trace[0]["active"], 0);
    assert_eq!(trace[0]["decider"], 0);
    assert_eq!(trace[0]["kind"], "Priority");
    assert_eq!(trace[0]["stack"].as_array().unwrap().len(), 0);
    // The bear is on the stack, its caster holding priority; then it has resolved.
    assert_eq!(trace[1]["stack"][0]["name"], B);
    assert_eq!(trace[1]["stack"][0]["spell"], true);
    assert_eq!(trace[1]["stack"][0]["controller"], 0);
    assert_eq!(trace[1]["decider"], 0);
    assert_eq!(trace[2]["stack"].as_array().unwrap().len(), 0);
    // Its cost tapped both lands.
    assert_eq!(trace[1]["taps"], serde_json::json!([L, L]));
    // Each land made one unrestricted {W}, which an oracle taps it for.
    let white =
        serde_json::json!({"source": L, "color": "White", "amount": 1, "restricted": false});
    assert_eq!(trace[1]["mana"], serde_json::json!([white, white]));
    assert!(json[0].get("failure").is_none());
}

#[test]
fn the_snapshot_distinguishes_permanents_with_the_same_name() {
    const B: &str = "Test Bear";
    const S: Scenario = Scenario::new("two bears").permanents(
        P0,
        &[
            Permanent::new(B).counters(vellum_card::CounterKind::PlusOne, 1),
            Permanent::new(B),
        ],
    );
    let json: serde_json::Value = serde_json::from_str(&to_json(&CARDS, &[(B, &[S])])).unwrap();
    let permanents = json[0]["actions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| &a["assertion"])
        .filter(|a| a["assert"] == "PermanentState" && a["object"]["name"] == B)
        .collect::<Vec<_>>();
    assert_eq!(permanents.len(), 2);
    assert_eq!(permanents[0]["object"]["index"], 0);
    assert_eq!(permanents[0]["state"]["pt"], serde_json::json!([3, 3]));
    assert_eq!(permanents[1]["object"]["index"], 1);
    assert_eq!(permanents[1]["state"]["pt"], serde_json::json!([2, 2]));
    assert!(json[0].get("failure").is_none(), "{}", json[0]["failure"]);
}

#[test]
fn the_snapshot_keeps_a_spell_on_the_stack_and_unspent_mana() {
    use vellum_card::prelude::{Amount, add_mana_of_kind, you};

    const B: &str = "Test Bear";
    const R: &str = "Test Ritual";
    static RITUAL: CardDef = CardDef {
        name: R,
        shape: vellum_card::definition::Shape::Single,
        faces: &[Face {
            cost: ManaCost::generic(1),
            types: Types::SORCERY,
            abilities: &[Ability::spell().effect(&add_mana_of_kind(
                you(),
                ManaColor::White,
                Amount::Fixed(3),
            ))],
            has_mana_cost: true,
            ..Face::EMPTY
        }],
        tokens: &[],
    };
    static SPELLS: CardTable = CardTable::new(&[&LAND, &BEAR, &CYCLER, &ISLAND, &RITUAL]);
    const S: Scenario = Scenario::new("spell on stack")
        .battlefield(P0, &[L])
        .battlefield(P1, &[L])
        .hand(P0, &[B, R])
        .hand(P1, &["Test Cycler"])
        .actions(&[Action::cast(P0, R), Action::Resolve, Action::cast(P0, B)]);
    let json: serde_json::Value = serde_json::from_str(&to_json(&SPELLS, &[(B, &[S])])).unwrap();
    assert!(json[0].get("failure").is_none(), "{}", json[0]["failure"]);
    let actions = json[0]["actions"].as_array().unwrap();
    assert!(actions.contains(&serde_json::json!({
        "action": "Assert",
        "assertion": {"assert": "StackObject", "depth": 0, "name": B, "spell": true, "controller": 0},
    })));
    assert!(actions.contains(&serde_json::json!({
        "action": "Assert",
        "assertion": {"assert": "ManaPool", "player": 0, "amounts": [1, 0, 0, 0, 0, 0]},
    })));
}

#[test]
fn the_oracle_snapshot_counts_random_discards_without_naming_the_picks() {
    use crate::prelude::THEM;
    use serde_json::json;
    use vellum_card::prelude::{Amount, TargetSpec, discard_at_random, target_player};

    const SPELL: &str = "Test Random Discard";
    const B: &str = "Test Bear";
    const O: &str = "Other Land";
    const C: &str = "Test Cycler";
    static DISCARD: CardDef = vellum_card::card(
        SPELL,
        &[Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::SORCERY)
            .abilities(&[Ability::spell()
                .target(&TargetSpec::player())
                .effect(&discard_at_random(target_player(), Amount::Fixed(1)))])],
    );
    static SPELLS: CardTable = CardTable::new(&[&LAND, &OTHER, &BEAR, &CYCLER, &ISLAND, &DISCARD]);
    const S: Scenario = Scenario::new("discard one of two distinct cards")
        .hand(P0, &[SPELL])
        .hand(P1, &[B, O])
        .graveyard(P0, &[B])
        .graveyard(P1, &[C])
        .actions(&[
            ME.casts(SPELL),
            ME.targets_player(THEM),
            Action::Resolve,
            THEM.has_cards(Zone::Hand, 1),
        ]);

    let mut discarded = std::collections::BTreeSet::new();
    for seed in 0..16 {
        let scenario = S.seed(seed);
        let actual = crate::outcome(&SPELLS, &scenario).unwrap();
        for assertion in actual {
            if let Assertion::Count {
                player: P1,
                zone: Zone::Graveyard,
                card: Some(card @ (B | O)),
                count: 1,
            } = assertion
            {
                discarded.insert(card);
            }
        }
        let dump: serde_json::Value =
            serde_json::from_str(&to_json(&SPELLS, &[(SPELL, &[scenario])])).unwrap();
        let entry = &dump[0];
        assert!(entry.get("failure").is_none(), "{}", entry["failure"]);
        let actions = entry["actions"].as_array().unwrap();
        let snapshot = entry["snapshot"].as_u64().unwrap() as usize;
        assert_eq!(snapshot, S.actions.len());
        let facts: Vec<_> = actions[snapshot..]
            .iter()
            .map(|a| &a["assertion"])
            .collect();
        for (player, zone, card, count) in [
            (1, "Hand", None, 1),
            (1, "Graveyard", None, 2),
            (1, "Graveyard", Some(C), 1),
            (0, "Graveyard", Some(B), 1),
            (0, "Graveyard", Some(SPELL), 1),
        ] {
            assert!(
                facts.contains(&&json!({"assert": "Count", "player": player, "zone": zone,
                "card": card, "count": count}))
            );
        }
        assert!(facts.contains(&&json!({"assert": "Life", "player": 1, "life": 20})));
        assert!(facts.iter().all(|fact| {
            fact["assert"] != "Count"
                || fact["player"] != 1
                || !matches!(fact["card"].as_str(), Some(B | O))
        }));
    }
    assert_eq!(discarded, std::collections::BTreeSet::from([B, O]));

    let same = S.hand(P1, &[B, B]);
    let facts = crate::run::oracle_outcome(&SPELLS, &same).unwrap();
    assert!(facts.iter().any(|fact| matches!(
        fact,
        Assertion::Count {
            player: P1,
            zone: Zone::Graveyard,
            card: Some(B),
            count: 1,
        }
    )));
}

#[test]
fn player_counter_assertions_and_snapshots_distinguish_seats_kinds_and_counts() {
    use serde_json::json;
    use vellum_card::CounterKind::{Energy, Experience};
    use vellum_card::effect::build::{add_player_counters, each_opponent, sequence, you};

    use crate::prelude::THEM;

    const SPELL: &str = "Test Player Counters";
    static COUNTERS: CardDef = vellum_card::card(
        SPELL,
        &[Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::SORCERY)
            .abilities(&[Ability::spell().effect(&sequence(&[
                add_player_counters(you(), Energy, 2),
                add_player_counters(you(), Experience, 1),
                add_player_counters(each_opponent(), Energy, 3),
            ]))])],
    );
    static SPELLS: CardTable = CardTable::new(&[&ISLAND, &COUNTERS]);
    const PLAY: &[Action] = &[ME.casts(SPELL), Action::Resolve];
    const S: Scenario = Scenario::new("gain different counters")
        .hand(P0, &[SPELL])
        .actions(PLAY);
    let checks = [
        ME.player_counters(Energy, 2),
        ME.player_counters(Experience, 1),
        THEM.player_counters(Energy, 3),
        THEM.player_counters(Experience, 0),
    ];
    let actions = Vec::leak([PLAY, &checks].concat());
    run(&SPELLS, &S.actions(actions)).unwrap();
    for wrong in [
        THEM.player_counters(Energy, 2),
        ME.player_counters(Experience, 2),
        ME.player_counters(Energy, 1),
    ] {
        let actions = Vec::leak([PLAY, &[wrong]].concat());
        let failure = run(&SPELLS, &S.actions(actions)).unwrap_err();
        assert_eq!(failure.action, Some(PLAY.len()));
        assert!(failure.message.contains("PlayerCounters"), "{failure}");
    }

    let counters: Vec<_> = crate::outcome(&SPELLS, &S)
        .unwrap()
        .into_iter()
        .filter_map(|fact| match fact {
            Assertion::PlayerCounters {
                player,
                kind,
                count,
            } => Some((player, kind, count)),
            _ => None,
        })
        .collect();
    assert_eq!(
        counters,
        [(P0, Energy, 2), (P0, Experience, 1), (P1, Energy, 3)]
    );

    let dump: serde_json::Value =
        serde_json::from_str(&to_json(&SPELLS, &[(SPELL, &[S])])).unwrap();
    let entry = &dump[0];
    assert!(entry.get("failure").is_none(), "{}", entry["failure"]);
    assert_eq!(entry["snapshot"], PLAY.len());
    let dumped = entry["actions"].as_array().unwrap();
    for (player, kind, count) in [(0, "Energy", 2), (0, "Experience", 1), (1, "Energy", 3)] {
        assert!(dumped[PLAY.len()..].contains(&json!({
            "action": "Assert",
            "assertion": {"assert": "PlayerCounters", "player": player, "kind": kind, "count": count},
        })));
    }
}

#[test]
fn the_snapshot_can_end_at_a_prompt() {
    const S: Scenario = Scenario::new("before discarding").hand(P0, NINE).actions(&[
        Action::AdvanceTo {
            turn: 1,
            step: TurnStep::End,
        },
        Action::pass(P0),
    ]);
    let json: serde_json::Value = serde_json::from_str(&to_json(&CARDS, &[(L, &[S])])).unwrap();
    assert_eq!(json[0]["snapshot"], 2);
    assert_eq!(json[0]["trace"][2]["kind"], "ChooseObject");
    assert!(json[0].get("failure").is_none(), "{}", json[0]["failure"]);
}

#[test]
fn any_number_of_hand_cards_to_the_bottom_is_exported_as_a_resolution_choice() {
    use vellum_card::effect::build::{put_any_on_bottom, you};

    static CARD: CardDef = vellum_card::card(
        "Test Bottom",
        &[Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::SORCERY)
            .abilities(&[Ability::spell().effect(&put_any_on_bottom(you()))])],
    );
    let facts = crate::facts::card_facts(&CARD);
    let json = serde_json::to_value(facts).unwrap();
    let ability = &json["faces"][0]["abilities"][0];
    assert!(ability.get("targets").is_none());
    assert_eq!(
        ability["instructions"],
        serde_json::json!([{"kind": "PutAnyOnBottom", "player": "You"}])
    );
}

#[test]
fn transformed_returns_keep_their_exported_instruction_names() {
    use vellum_card::effect::build::{
        return_transformed, return_transformed_under, sequence, those, you,
    };

    static CARD: CardDef = vellum_card::card(
        "Test Returns",
        &[Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::SORCERY)
            .abilities(&[Ability::spell().effect(&sequence(&[
                return_transformed(those()),
                return_transformed_under(those(), you()),
            ]))])],
    );
    let facts = serde_json::to_value(crate::facts::card_facts(&CARD)).unwrap();
    assert_eq!(
        facts["faces"][0]["abilities"][0]["instructions"],
        serde_json::json!([
            {"kind": "ReturnTransformed", "objects": "Those"},
            {"kind": "ReturnTransformedUnder", "objects": "Those", "others": "You"},
        ])
    );
}

#[test]
fn triggers_in_one_oracle_paragraph_keep_their_ability_indices() {
    use vellum_card::effect::build::{draw, you};
    use vellum_card::phrases::{when_enters, whenever_attacks};

    static CARD: CardDef = vellum_card::card(
        "Test Trigger",
        &[Face::EMPTY
            .cost(vellum_card::ManaCost::NONE)
            .types(Types::CREATURE)
            .abilities(&[
                when_enters(&draw(you(), 1)),
                whenever_attacks(&draw(you(), 1)).in_paragraph_before(),
            ])],
    );
    let json = serde_json::to_value(crate::facts::card_facts(&CARD)).unwrap();
    let abilities = &json["faces"][0]["abilities"];
    assert_eq!(abilities[0]["index"], "Own 0");
    assert!(abilities[0].get("shares_paragraph").is_none());
    assert_eq!(abilities[1]["index"], "Own 1");
    assert_eq!(abilities[1]["shares_paragraph"], true);
}

/// A cast with the retrace an effect grants is written with `.with_retrace()`, so the
/// scenario it is written into replays the same cast, not one with no casting options.
#[test]
fn a_granted_retrace_cast_is_written_as_one() {
    let action = Action::Cast {
        player: P0,
        card: "Test Bear",
        face: FaceIx::FRONT,
        costs: Castings::NONE.with_retrace(),
    };
    assert_eq!(
        crate::script::source(&action),
        "Action::Cast { player: P0, card: \"Test Bear\", face: FaceIx::FRONT, \
         costs: Castings::NONE.with_retrace() }"
    );
}

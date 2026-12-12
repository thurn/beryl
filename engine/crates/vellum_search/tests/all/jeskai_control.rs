use vellum_cards::decks::{
    DIMIR_HOGAAK, DIMIR_HOGAAK_SIDEBOARD, LEGACY_JESKAI_CONTROL, LEGACY_JESKAI_CONTROL_SIDEBOARD,
};
use vellum_cards::{CARDS, names};
use vellum_engine::card::{Castings, FaceIx, Subtype};
use vellum_engine::{Format, GameTable, Outcome, Profile, Scratch, Seat, State};
use vellum_scenario::prelude::*;
use vellum_scenario::{Live, run};
use vellum_search::GreedyAgent;

use crate::common::play;

const LAVINIA: &str = names::LAVINIA_AZORIUS_RENEGADE;
const FLAME: &str = names::FLAME_OF_ANOR;
const SWORDS: &str = names::SWORDS_TO_PLOWSHARES;
const FIRE: &str = names::FIRE_MAGIC;
const WRATH: &str = names::WRATH_OF_THE_SKIES;
const FORTH: &str = names::FORTH_EORLINGAS;
const MAGUS: &str = names::MAGUS_OF_THE_MOON;
const FORCE: &str = names::FORCE_OF_WILL;
const NEGATION: &str = names::FORCE_OF_NEGATION;

fn prove(scenario: &Scenario) {
    run(&CARDS, scenario).unwrap();
}

fn card_proof(card: &str, title: &str) {
    let scenario = vellum_cards::written_scenarios_for(card)
        .iter()
        .find(|scenario| scenario.name == title)
        .unwrap();
    prove(scenario);
}

const fn mode(n: u64) -> Action {
    ME.answers(DecisionKind::Mode, Pick::Number { n })
}

const fn unavailable(card: &'static str) -> Action {
    Action::assert(Assertion::CastAvailable {
        player: P0,
        zone: Zone::Hand,
        card,
        available: false,
    })
}

const fn alternative(card: &'static str, costs: Castings) -> Action {
    Action::Cast {
        player: P0,
        card,
        face: FaceIx::FRONT,
        costs,
    }
}

#[test]
fn jeskai_flame_of_anor_counts_each_wizard_when_cast() {
    const WIZARDS: &[&[Permanent]] = &[
        &[Permanent::new(names::TAMIYO_INQUISITIVE_STUDENT)],
        &[Permanent::new(names::THUNDERTRAP_TRAINER)],
        &[Permanent::new(MAGUS)],
    ];
    let scenario = Scenario::new("Flame draws two and destroys an artifact with a Jeskai Wizard")
        .battlefield(P0, &[names::ISLAND, names::MOUNTAIN, names::PLAINS])
        .battlefield(P1, &[names::ORNITHOPTER])
        .hand(P0, &[FLAME])
        .library(P0, &[names::ISLAND; 4]);
    for &wizard in WIZARDS {
        let scenario = scenario.permanents(P0, wizard);
        prove(&scenario.actions(
            const {
                &[
                    ME.casts(FLAME),
                    mode(0),
                    mode(1),
                    ME.targets_player(ME),
                    Resolve,
                    ME.has(Zone::Hand, names::ISLAND, 2),
                    THEM.controls(names::ORNITHOPTER, 0),
                ]
            },
        ));
    }
    card_proof(
        FLAME,
        "With a Wizard, Flame of Anor can stop after choosing draw",
    );
    card_proof(
        FLAME,
        "Flame of Anor resolves both modes after its Wizard dies",
    );
}

#[test]
fn jeskai_lavinia_limits_pitch_counters_and_counters_free_casts() {
    const BASE: Scenario = Scenario::new("Lavinia checks land count before the pitch cost")
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P1, &[LAVINIA, names::MOUNTAIN])
        .hand(P1, &[FIRE])
        .hand(P0, &[FORCE, NEGATION, names::PONDER, names::BRAINSTORM]);

    prove(&BASE.battlefield(P0, &[names::ISLAND; 2]).actions(
        const {
            &[
                THEM.casts(FIRE),
                unavailable(FORCE),
                unavailable(NEGATION),
                ME.casts(names::BRAINSTORM),
            ]
        },
    ));
    prove(
        &BASE
            .titled("With five lands Lavinia counters the pitched Force on the stack")
            .battlefield(P0, &[names::ISLAND; 5])
            .actions(
                const {
                    &[
                        THEM.casts(FIRE),
                        alternative(FORCE, Castings::only(0)),
                        ME.picks(names::PONDER),
                        stack(3),
                        Resolve,
                        ME.has(Zone::Graveyard, FORCE, 1),
                        stack(1),
                        Resolve,
                        THEM.has(Zone::Graveyard, FIRE, 1),
                    ]
                },
            ),
    );
}

#[test]
fn jeskai_lavinia_checks_omniscience_casts_for_mana_spent() {
    const BASE: Scenario = Scenario::new("Omniscience cannot evade Lavinia's land count")
        .battlefield(P0, &[names::ISLAND, names::OMNISCIENCE])
        .battlefield(P1, &[LAVINIA])
        .hand(P0, &[names::FLOW_STATE, names::PONDER])
        .library(P0, &[names::ISLAND; 5]);

    prove(&BASE.actions(
        const {
            &[
                unavailable(names::FLOW_STATE),
                alternative(names::PONDER, Castings::FREE),
                stack(2),
                Resolve,
                ME.has(Zone::Graveyard, names::PONDER, 1),
                ME.has(Zone::Hand, names::FLOW_STATE, 1),
                ME.has_cards(Zone::Hand, 1),
            ]
        },
    ));
    prove(
        &BASE
            .titled("The tax spends mana and keeps Lavinia from triggering")
            .battlefield(P1, &[LAVINIA, names::THALIA_GUARDIAN_OF_THRABEN])
            .actions(
                const {
                    &[
                        alternative(names::PONDER, Castings::FREE),
                        stack(1),
                        ME.tapped(names::ISLAND, 1),
                        Resolve,
                        ME.no(),
                        ME.has(Zone::Hand, names::ISLAND, 1),
                    ]
                },
            ),
    );
}

#[test]
fn jeskai_lavinia_caps_x_even_with_mana_from_artifacts() {
    let scenario = Scenario::new("Only X zero fits the land count")
        .battlefield(P0, &[names::PLAINS, names::PLATEAU, names::MANA_CRYPT])
        .battlefield(P1, &[LAVINIA]);
    prove(&scenario.hand(P0, &[WRATH]).actions(
        const {
            &[
                ME.casts(WRATH),
                stack(1),
                Resolve,
                ME.controls(names::MANA_CRYPT, 0),
                THEM.controls(LAVINIA, 1),
            ]
        },
    ));
    prove(&scenario.hand(P0, &[FORTH]).actions(
        const {
            &[
                ME.casts(FORTH),
                stack(1),
                Resolve,
                ME.controls("Human Knight Token", 0),
                ME.controls(names::MANA_CRYPT, 1),
            ]
        },
    ));
}

#[test]
fn jeskai_fire_magic_tiers_keep_mana_value_one_under_lavinia() {
    let scenario = Scenario::new("Fire Magic fits under Lavinia with one land")
        .battlefield(
            P0,
            &[
                names::MOUNTAIN,
                names::MANA_CRYPT,
                names::MANA_CRYPT,
                names::MANA_CRYPT,
            ],
        )
        .battlefield(P1, &[LAVINIA, names::SAVANNAH_LIONS, names::WATCHWOLF])
        .hand(P0, &[FIRE]);
    for (tier, lavinia, wolf) in [(0, 1, 1), (1, 0, 1), (2, 0, 0)] {
        let mut live = Live::new(&CARDS, &scenario).unwrap();
        for action in [
            ME.casts(FIRE),
            mode(tier),
            Resolve,
            THEM.controls(names::SAVANNAH_LIONS, 0),
            THEM.controls(LAVINIA, lavinia),
            THEM.controls(names::WATCHWOLF, wolf),
        ] {
            live.act(action).unwrap();
        }
    }
}

#[test]
fn jeskai_blasts_disagree_on_fire_magic_as_a_target() {
    const PYROBLAST: &str = names::PYROBLAST;
    const REB: &str = names::RED_ELEMENTAL_BLAST;
    const BASE: Scenario = Scenario::new("Pyroblast can target Fire Magic without countering it")
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P0, &[names::MOUNTAIN, names::SAVANNAH_LIONS])
        .battlefield(P1, &[names::MOUNTAIN, names::THUNDERTRAP_TRAINER])
        .hand(P1, &[FIRE]);
    prove(&BASE.hand(P0, &[PYROBLAST]).actions(
        const {
            &[
                THEM.casts(FIRE),
                ME.casts(PYROBLAST),
                mode(0),
                Resolve,
                advance_to(2, TurnStep::BeginningOfCombat),
                ME.controls(names::SAVANNAH_LIONS, 0),
            ]
        },
    ));
    prove(
        &BASE
            .titled("Red Elemental Blast can only choose its destruction mode")
            .hand(P0, &[REB])
            .actions(
                const {
                    &[
                        THEM.casts(FIRE),
                        ME.casts(REB),
                        Resolve,
                        THEM.controls(names::THUNDERTRAP_TRAINER, 0),
                        advance_to(2, TurnStep::BeginningOfCombat),
                        ME.controls(names::SAVANNAH_LIONS, 0),
                    ]
                },
            ),
    );
}

#[test]
fn jeskai_consign_answers_storm_while_hydroblast_answers_fire() {
    const HYDROBLAST: &str = names::HYDROBLAST;
    const FLUSTERSTORM: &str = names::FLUSTERSTORM;
    const BASE: Scenario = Scenario::new("Hydroblast counters Fire Magic and saves the Lions")
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P0, &[names::ISLAND, names::ISLAND, names::SAVANNAH_LIONS])
        .battlefield(P1, &[names::MOUNTAIN, names::ISLAND])
        .hand(P0, &[HYDROBLAST, names::CONSIGN_TO_MEMORY]);
    prove(&BASE.hand(P1, &[FIRE]).actions(
        const {
            &[
                THEM.casts(FIRE),
                ME.casts(HYDROBLAST),
                mode(0),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.has(Zone::Graveyard, FIRE, 1),
                ME.controls(names::SAVANNAH_LIONS, 1),
            ]
        },
    ));
    prove(
        &BASE
            .titled("Consign counters the storm trigger, leaving the original Flusterstorm")
            .hand(P1, &[FIRE, FLUSTERSTORM])
            .actions(
                const {
                    &[
                        THEM.casts(FIRE),
                        THEM.passes(),
                        ME.casts(HYDROBLAST),
                        mode(0),
                        THEM.casts(FLUSTERSTORM),
                        THEM.targets(HYDROBLAST),
                        Action::assert(Assertion::StackObject {
                            depth: 0,
                            name: FLUSTERSTORM,
                            spell: false,
                            controller: P1,
                        }),
                        ME.casts(names::CONSIGN_TO_MEMORY),
                        Resolve,
                        stack(1),
                        ME.has(Zone::Graveyard, HYDROBLAST, 1),
                        THEM.has(Zone::Graveyard, FLUSTERSTORM, 1),
                        Resolve,
                        ME.controls(names::SAVANNAH_LIONS, 0),
                    ]
                },
            ),
    );
}

#[test]
fn jeskai_wrath_sweeps_at_zero_and_three_and_spends_banked_energy() {
    card_proof(
        WRATH,
        "With X = 0 and no energy, cards and tokens with mana value 0 are destroyed",
    );
    card_proof(WRATH, "Energy from before adds to the energy from X");

    prove(
        &Scenario::new("Three energy sweeps through mana value three except Teferi and lands")
            .battlefield(P0, &[names::PLAINS; 5])
            .battlefield(
                P1,
                &[
                    names::ORNITHOPTER,
                    names::REST_IN_PEACE,
                    names::HIRED_BLADE,
                    names::TEFERI_TIME_RAVELER,
                    names::TUNDRA,
                ],
            )
            .hand(P0, &[WRATH])
            .actions(
                const {
                    &[
                        ME.casts(WRATH),
                        ME.x(3),
                        Resolve,
                        mode(3),
                        ME.player_counters(CounterKind::Energy, 0),
                        THEM.controls(names::ORNITHOPTER, 0),
                        THEM.controls(names::REST_IN_PEACE, 0),
                        THEM.controls(names::HIRED_BLADE, 0),
                        THEM.controls(names::TEFERI_TIME_RAVELER, 1),
                        THEM.controls(names::TUNDRA, 1),
                    ]
                },
            ),
    );
}

#[test]
fn jeskai_forth_eorlingas_claims_the_monarch_with_knights_or_trainer() {
    const KNIGHT: &str = "Human Knight Token";
    card_proof(
        FORTH,
        "X zero lets Thundertrap Trainer make you the monarch",
    );

    prove(
        &Scenario::new("Three hasty Knights trample over a blocker and claim the monarch")
            .hand(P0, &[FORTH])
            .battlefield(
                P0,
                &[
                    names::MOUNTAIN,
                    names::PLAINS,
                    names::PLAINS,
                    names::PLAINS,
                    names::PLAINS,
                ],
            )
            .battlefield(P1, &[names::SAVANNAH_LIONS])
            .library(P0, &[names::ISLAND; 4])
            .actions(
                const {
                    &[
                        ME.casts(FORTH),
                        ME.x(3),
                        Resolve,
                        ME.controls(KNIGHT, 3),
                        advance_to(1, TurnStep::BeginningOfCombat),
                        ME.passes(),
                        ME.attacks_with(KNIGHT),
                        ME.attacks_with(KNIGHT),
                        ME.attacks_with(KNIGHT),
                        THEM.chooses(DecisionKind::Blocker, names::SAVANNAH_LIONS),
                        advance_to(1, TurnStep::CombatDamage),
                        THEM.life(15),
                        stack(1),
                        Resolve,
                        advance_to(1, TurnStep::End),
                        Resolve,
                        ME.has(Zone::Hand, names::ISLAND, 1),
                    ]
                },
            ),
    );
}

#[test]
fn jeskai_swords_exiles_magus_and_restores_nonbasic_lands() {
    const NONBASICS: &[&str] = &[
        names::VOLCANIC_ISLAND,
        names::PLATEAU,
        names::TUNDRA,
        names::KARAKAS,
        names::FLOODED_STRAND,
        names::PRISMATIC_VISTA,
    ];
    let scenario = Scenario::new("Swords restores dual lands, Karakas and fetchlands")
        .battlefield(P0, &[names::PLAINS])
        .battlefield(P1, NONBASICS)
        .permanents(P1, const { &[Permanent::new(MAGUS)] })
        .hand(P0, &[SWORDS])
        .library(P1, &[names::PLAINS, names::ISLAND, names::FOREST]);
    let mut live = Live::new(&CARDS, &scenario).unwrap();
    for &land in NONBASICS {
        live.act(THEM.has_subtype(land, Subtype::Mountain, true))
            .unwrap();
    }
    for action in [
        ME.casts(SWORDS),
        Resolve,
        THEM.life(22),
        THEM.has(Zone::Exile, MAGUS, 1),
        THEM.has_subtype(names::VOLCANIC_ISLAND, Subtype::Island, true),
        THEM.has_subtype(names::PLATEAU, Subtype::Plains, true),
        THEM.has_subtype(names::TUNDRA, Subtype::Island, true),
        THEM.has_subtype(names::KARAKAS, Subtype::Mountain, false),
        THEM.has_subtype(names::FLOODED_STRAND, Subtype::Mountain, false),
        THEM.has_subtype(names::PRISMATIC_VISTA, Subtype::Mountain, false),
        advance_to(2, TurnStep::PrecombatMain),
        THEM.activates(names::PRISMATIC_VISTA, 0),
        Resolve,
        THEM.picks_up_to(names::ISLAND),
        THEM.controls(names::ISLAND, 1),
    ] {
        live.act(action).unwrap();
    }
}

type Decklist = Vec<(u8, &'static str)>;

/// The Jeskai list after sideboarding, as `(main, sideboard)`: Swords to
/// Plowshares comes out for the Pyroblasts and Flusterstorms.
fn jeskai_postboard() -> (Decklist, Decklist) {
    let mut main = LEGACY_JESKAI_CONTROL.to_vec();
    let mut side = LEGACY_JESKAI_CONTROL_SIDEBOARD.to_vec();
    let swords = main.iter().position(|&(_, name)| name == SWORDS).unwrap();
    // Swap four removal spells for the two Pyroblasts and two Flusterstorms.
    let pyroblast = side
        .iter()
        .position(|&(_, name)| name == names::PYROBLAST)
        .unwrap();
    let flusterstorm = side
        .iter()
        .position(|&(_, name)| name == names::FLUSTERSTORM)
        .unwrap();
    main.swap_remove(swords);
    for index in [pyroblast.max(flusterstorm), pyroblast.min(flusterstorm)] {
        main.push(side.swap_remove(index));
    }
    side.push((4, SWORDS));
    (main, side)
}

#[test]
fn jeskai_seeded_mirrors_and_cross_deck_games_finish() {
    let (main, side) = jeskai_postboard();
    for (postboard, (jeskai, board)) in [
        (LEGACY_JESKAI_CONTROL, LEGACY_JESKAI_CONTROL_SIDEBOARD),
        (&main, &side),
    ]
    .into_iter()
    .enumerate()
    {
        for (mirror, (opponent, other_board)) in
            [(DIMIR_HOGAAK, DIMIR_HOGAAK_SIDEBOARD), (jeskai, board)]
                .into_iter()
                .enumerate()
        {
            let table = GameTable::with_sideboards(
                Format::CONSTRUCTED,
                &CARDS,
                [jeskai, opponent],
                [board, other_board],
            )
            .unwrap();
            let seed = 11 + (2 * postboard + mirror) as u64;
            let mut state = State::new(&table, seed, Profile::SMART).unwrap();
            let outcome = play(
                &table,
                &mut state,
                &mut Scratch::new(),
                &mut [Seat::P0, Seat::P1].map(|_| GreedyAgent::new(&table)),
                |state, decision| {
                    assert!(!decision.is_empty(), "seed {seed}");
                    state.check_invariants(&table).unwrap();
                },
            );
            assert!(
                matches!(outcome, Outcome::Draw | Outcome::Win(_)),
                "seed {seed}: {outcome:?}"
            );
        }
    }
}

#[test]
fn jeskai_seeded_sideboarded_match_against_dimir_finishes() {
    let (postboard, remaining) = jeskai_postboard();
    let mut wins = [0; 2];
    let mut games = 0;
    for (seed, main, side) in [
        (21, LEGACY_JESKAI_CONTROL, LEGACY_JESKAI_CONTROL_SIDEBOARD),
        (22, postboard.as_slice(), remaining.as_slice()),
        (23, postboard.as_slice(), remaining.as_slice()),
    ] {
        let table = GameTable::with_sideboards(
            Format::CONSTRUCTED,
            &CARDS,
            [main, DIMIR_HOGAAK],
            [side, DIMIR_HOGAAK_SIDEBOARD],
        )
        .unwrap();
        let mut state = State::new(&table, seed, Profile::SMART).unwrap();
        let outcome = play(
            &table,
            &mut state,
            &mut Scratch::new(),
            &mut [Seat::P0, Seat::P1].map(|_| GreedyAgent::new(&table)),
            |state, decision| {
                assert!(!decision.is_empty(), "seed {seed}");
                state.check_invariants(&table).unwrap();
            },
        );
        games += 1;
        match outcome {
            Outcome::Win(seat) => wins[seat.index()] += 1,
            Outcome::Draw => {}
            other @ Outcome::Stalled(_) => panic!("seed {seed}: {other:?}"),
        }
        if wins.contains(&2) {
            break;
        }
    }
    assert!(wins.contains(&2), "{games} games, wins {wins:?}");
}

use vellum_cards::CARDS;
use vellum_cards::decks::{LEGACY_OMNI_ALUREN, LEGACY_OMNI_ALUREN_SIDEBOARD};
use vellum_cards::names::{
    ACERERAK_THE_ARCHLICH, ALUREN, ANCIENT_TOMB, ATRAXA_GRAND_UNIFIER, BAYOU, BOSEIJU_WHO_ENDURES,
    BRAINSTORM, CARPET_OF_FLOWERS, DISMEMBER, FORCE_OF_NEGATION, FORCE_OF_WILL, FOREST, ISLAND,
    LOST_MINE_OF_PHANDELVER, LOTUS_PETAL, OMNISCIENCE, SHOW_AND_TELL, STOCK_UP, SWAMP,
    THOUGHTSEIZE, TOMB_OF_ANNIHILATION, TROPICAL_ISLAND, VEIL_OF_SUMMER,
};
use vellum_engine::card::{Castings, FaceIx};
use vellum_engine::{Decklist, Format, GameTable, Outcome, Profile, Scratch, Seat, State};
use vellum_scenario::prelude::*;
use vellum_search::{Agent, Budget, GreedyAgent, Mcts, Sight};

use crate::common::play;

const fn free(card: &'static str) -> Action {
    Action::Cast {
        player: P0,
        card,
        face: FaceIx::FRONT,
        costs: Castings::FREE,
    }
}

const fn room(name: &'static str) -> Action {
    ME.answers(DecisionKind::Mode, Pick::Named { name })
}

const ENTER_AND_DRAIN: [Action; 17] = [
    free(ACERERAK_THE_ARCHLICH),
    Resolve,
    Resolve,
    room(LOST_MINE_OF_PHANDELVER),
    Resolve,
    ME.done_picking(),
    free(ACERERAK_THE_ARCHLICH),
    Resolve,
    Resolve,
    room("Mine Tunnels"),
    Resolve,
    THEM.passes(),
    free(ACERERAK_THE_ARCHLICH),
    Resolve,
    Resolve,
    room("Dark Pool"),
    Resolve,
];

const OPPONENT_STARTING_LIFE: usize = 20;
const DRAINS_PER_UPKEEP: usize = 10;
const NEXT_UPKEEP: [Action; 10] = [
    THEM.life(DRAINS_PER_UPKEEP as i16),
    advance_to(3, TurnStep::End),
    ME.passes(),
    ME.picks(ISLAND),
    ME.picks(ISLAND),
    ME.picks(ISLAND),
    ME.picks(ISLAND),
    ME.picks(ISLAND),
    advance_to(4, TurnStep::Upkeep),
    THEM.passes(),
];
const DRAW_AND_RESTART: [Action; 5] = [
    THEM.passes(),
    free(ACERERAK_THE_ARCHLICH),
    Resolve,
    Resolve,
    THEM.passes(),
];
const MINE_LOOP_LENGTH: usize = ENTER_AND_DRAIN.len() * OPPONENT_STARTING_LIFE
    + DRAW_AND_RESTART.len() * (OPPONENT_STARTING_LIFE - 1)
    + NEXT_UPKEEP.len()
    + 1;

static LETHAL_MINE_LOOP: [Action; MINE_LOOP_LENGTH] = {
    #[allow(
        clippy::large_stack_arrays,
        reason = "Static initialization runs at compile time."
    )]
    let mut actions = [wins(ME); MINE_LOOP_LENGTH];
    let mut cycle = 0;
    let mut next = 0;
    while cycle < OPPONENT_STARTING_LIFE {
        let mut index = 0;
        while index < ENTER_AND_DRAIN.len() {
            actions[next] = ENTER_AND_DRAIN[index];
            next += 1;
            index += 1;
        }
        cycle += 1;
        if cycle < OPPONENT_STARTING_LIFE {
            let mut index = 0;
            while index < DRAW_AND_RESTART.len() {
                actions[next] = DRAW_AND_RESTART[index];
                next += 1;
                index += 1;
            }
        }
        // Split the loop across upkeeps to keep the scenario runner's default decision budget.
        if cycle == DRAINS_PER_UPKEEP {
            let mut index = 0;
            while index < NEXT_UPKEEP.len() {
                actions[next] = NEXT_UPKEEP[index];
                next += 1;
                index += 1;
            }
        }
    }
    actions
};

#[test]
fn aluren_and_acererak_drain_the_opponent_during_their_upkeep() {
    vellum_scenario::run(
        &CARDS,
        &Scenario::new("Dark Pool drains the opponent over two of their upkeeps")
            .at(2, P1, TurnStep::Upkeep)
            .battlefield(P0, &[ALUREN])
            .hand(P0, &[ACERERAK_THE_ARCHLICH])
            .library(P0, &[ISLAND; OPPONENT_STARTING_LIFE + 1])
            .actions(&LETHAL_MINE_LOOP),
    )
    .unwrap();
}

const SHOW_SETUP: Scenario = Scenario::setup().battlefield(P0, &[ISLAND; 3]);

#[test]
fn show_and_tell_puts_in_atraxa_or_unlocks_free_spells() {
    const SCENARIOS: [Scenario; 2] = [
        SHOW_SETUP
            .titled("Show and Tell puts Atraxa directly onto the battlefield")
            .hand(P0, &[SHOW_AND_TELL, ATRAXA_GRAND_UNIFIER])
            .library(P0, &[LOTUS_PETAL])
            .actions(&[
                ME.casts(SHOW_AND_TELL),
                ME.picks_up_to(ATRAXA_GRAND_UNIFIER),
                Resolve,
                ME.picks_up_to(LOTUS_PETAL),
                ME.has(Zone::Hand, LOTUS_PETAL, 1),
                ME.controls(ATRAXA_GRAND_UNIFIER, 1),
            ]),
        SHOW_SETUP
            .titled("Omniscience casts Atraxa, Stock Up, and Acererak with all lands tapped")
            .hand(
                P0,
                &[
                    SHOW_AND_TELL,
                    OMNISCIENCE,
                    ATRAXA_GRAND_UNIFIER,
                    STOCK_UP,
                    ACERERAK_THE_ARCHLICH,
                ],
            )
            .library(P0, &[LOTUS_PETAL, ISLAND, FOREST])
            .actions(&[
                ME.casts(SHOW_AND_TELL),
                ME.picks_up_to(OMNISCIENCE),
                ME.tapped(ISLAND, 3),
                free(ATRAXA_GRAND_UNIFIER),
                Resolve,
                Resolve,
                ME.picks_up_to(LOTUS_PETAL),
                ME.done_picking(),
                ME.controls(ATRAXA_GRAND_UNIFIER, 1),
                free(STOCK_UP),
                Resolve,
                ME.has(Zone::Hand, FOREST, 1),
                ME.has(Zone::Hand, ISLAND, 1),
                free(ACERERAK_THE_ARCHLICH),
                Resolve,
                Resolve,
                room(TOMB_OF_ANNIHILATION),
                Resolve,
                ME.life(19),
                THEM.life(19),
                ME.has(Zone::Hand, ACERERAK_THE_ARCHLICH, 1),
            ]),
    ];
    for scenario in SCENARIOS {
        vellum_scenario::run(&CARDS, &scenario).unwrap();
    }
}

#[test]
fn veil_of_summer_protects_combo_spells_against_both_forces() {
    const SCENARIOS: [Scenario; 2] = [
        Scenario::new("Veil draws after Force of Will and saves Show and Tell")
            .battlefield(P0, &[ISLAND, ISLAND, ISLAND, FOREST])
            .hand(P0, &[SHOW_AND_TELL, VEIL_OF_SUMMER, OMNISCIENCE])
            .library(P0, &[LOTUS_PETAL])
            .battlefield(P1, &[ISLAND; 5])
            .hand(P1, &[FORCE_OF_WILL])
            .actions(&[
                ME.casts(SHOW_AND_TELL),
                ME.passes(),
                THEM.casts(FORCE_OF_WILL),
                ME.casts(VEIL_OF_SUMMER),
                Resolve,
                ME.has(Zone::Hand, LOTUS_PETAL, 1),
                Resolve,
                ME.passes(),
                ME.picks_up_to(OMNISCIENCE),
                ME.controls(OMNISCIENCE, 1),
            ]),
        Scenario::new("Veil draws after pitched Force of Negation and saves Aluren")
            .battlefield(P0, &[FOREST; 5])
            .hand(P0, &[ALUREN, VEIL_OF_SUMMER])
            .library(P0, &[LOTUS_PETAL])
            .hand(P1, &[FORCE_OF_NEGATION, BRAINSTORM])
            .actions(&[
                ME.casts(ALUREN),
                ME.passes(),
                Action::Cast {
                    player: P1,
                    card: FORCE_OF_NEGATION,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.casts(VEIL_OF_SUMMER),
                Resolve,
                ME.has(Zone::Hand, LOTUS_PETAL, 1),
                Resolve,
                Resolve,
                ME.controls(ALUREN, 1),
                THEM.has(Zone::Exile, BRAINSTORM, 1),
            ]),
    ];
    for scenario in SCENARIOS {
        vellum_scenario::run(&CARDS, &scenario).unwrap();
    }
}

#[test]
fn veil_of_summer_protects_the_player_and_creature_from_black_spells() {
    const SCENARIOS: [Scenario; 2] = [
        Scenario::new("Veil makes the targeted player illegal for Thoughtseize")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[FOREST])
            .hand(P0, &[VEIL_OF_SUMMER, SHOW_AND_TELL])
            .library(P0, &[LOTUS_PETAL])
            .battlefield(P1, &[SWAMP])
            .hand(P1, &[THOUGHTSEIZE])
            .actions(&[
                THEM.casts(THOUGHTSEIZE),
                THEM.targets_player(ME),
                ME.casts(VEIL_OF_SUMMER),
                Resolve,
                stack(0),
                THEM.life(20),
                ME.has(Zone::Hand, LOTUS_PETAL, 1),
                ME.has(Zone::Hand, SHOW_AND_TELL, 1),
            ]),
        Scenario::new("Veil makes Acererak an illegal target for Dismember")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[FOREST, ACERERAK_THE_ARCHLICH])
            .hand(P0, &[VEIL_OF_SUMMER])
            .library(P0, &[LOTUS_PETAL])
            .battlefield(P1, &[SWAMP; 3])
            .hand(P1, &[DISMEMBER])
            .actions(&[
                THEM.casts(DISMEMBER),
                THEM.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                ME.casts(VEIL_OF_SUMMER),
                Resolve,
                ME.has(Zone::Hand, LOTUS_PETAL, 1),
                stack(0),
                ME.pt(ACERERAK_THE_ARCHLICH, 5, 5),
            ]),
    ];
    for scenario in SCENARIOS {
        vellum_scenario::run(&CARDS, &scenario).unwrap();
    }
}

#[test]
fn boseiju_channels_for_one_green_with_atraxa_or_acererak() {
    const SETUP: Scenario = Scenario::setup()
        .hand(P0, &[BOSEIJU_WHO_ENDURES])
        .library(P1, &[ISLAND, TROPICAL_ISLAND]);
    const SCENARIOS: [Scenario; 2] = [
        SETUP
            .titled("Atraxa reduces Channel and the opponent finds a dual land")
            .battlefield(P0, &[FOREST, ATRAXA_GRAND_UNIFIER])
            .battlefield(P1, &[ANCIENT_TOMB])
            .actions(&[
                ME.activates(BOSEIJU_WHO_ENDURES, 1),
                ME.tapped(FOREST, 1),
                Resolve,
                THEM.yes(),
                THEM.picks_up_to(TROPICAL_ISLAND),
                THEM.controls(TROPICAL_ISLAND, 1),
                THEM.has(Zone::Graveyard, ANCIENT_TOMB, 1),
            ]),
        SETUP
            .titled("Acererak reduces Channel and the opponent declines to search")
            .battlefield(P0, &[FOREST, ACERERAK_THE_ARCHLICH])
            .battlefield(P1, &[LOTUS_PETAL])
            .actions(&[
                ME.activates(BOSEIJU_WHO_ENDURES, 1),
                ME.tapped(FOREST, 1),
                Resolve,
                THEM.no(),
                THEM.has(Zone::Graveyard, LOTUS_PETAL, 1),
                THEM.controls(ISLAND, 0),
            ]),
    ];
    for scenario in SCENARIOS {
        vellum_scenario::run(&CARDS, &scenario).unwrap();
    }
}

#[test]
fn carpet_of_flowers_adds_mana_postcombat_after_declining_precombat() {
    const SCENARIO: Scenario =
        Scenario::new("Postboard Carpet counts both Island types and adds mana once per turn")
            .at(1, P0, TurnStep::Upkeep)
            .battlefield(P0, &[CARPET_OF_FLOWERS])
            .battlefield(P1, &[ISLAND, TROPICAL_ISLAND, BAYOU])
            .actions(&[
                advance_to(1, TurnStep::PrecombatMain),
                Resolve,
                ME.done_picking(),
                ME.mana(ManaColor::Green, 0),
                advance_to(1, TurnStep::PostcombatMain),
                stack(1),
                Resolve,
                ME.answers(
                    DecisionKind::ChooseUpTo,
                    Pick::Number {
                        n: ManaColor::Green as u64,
                    },
                ),
                advance_to(1, TurnStep::PostcombatMain),
                ME.mana(ManaColor::Green, 2),
                advance_to(3, TurnStep::PrecombatMain),
                Resolve,
                ME.answers(
                    DecisionKind::ChooseUpTo,
                    Pick::Number {
                        n: ManaColor::Green as u64,
                    },
                ),
                advance_to(3, TurnStep::PostcombatMain),
                stack(0),
                ME.mana(ManaColor::Green, 0),
            ]);
    vellum_scenario::run(&CARDS, &SCENARIO).unwrap();
}

fn play_seeded_game(table: &GameTable, seed: u64, agents: &mut [impl Agent; 2]) -> Outcome {
    let mut state = State::new(table, seed, Profile::SMART).unwrap();
    let outcome = play(
        table,
        &mut state,
        &mut Scratch::new(),
        agents,
        |state, decision| {
            assert!(!decision.is_empty(), "seed {seed}");
            state.check_invariants(table).unwrap();
        },
    );
    assert!(
        matches!(outcome, Outcome::Win(_) | Outcome::Draw),
        "seed {seed}: {outcome:?}"
    );
    outcome
}

#[test]
fn seeded_mirror_and_control_games_finish() {
    let deck = vellum_card_names::decks::named("legacy-omni-aluren").unwrap();
    assert!(!deck.shared);
    assert_eq!(deck.list, LEGACY_OMNI_ALUREN);
    assert_eq!(deck.sideboard, LEGACY_OMNI_ALUREN_SIDEBOARD);
    assert_eq!(
        deck.list
            .iter()
            .map(|&(count, _)| u32::from(count))
            .sum::<u32>(),
        60
    );
    assert_eq!(
        deck.sideboard
            .iter()
            .map(|&(count, _)| u32::from(count))
            .sum::<u32>(),
        15
    );
    for (seed, opponent, sideboard) in [
        (41, deck.list, deck.sideboard),
        (
            42,
            vellum_card_names::decks::named("legacy-jeskai-control")
                .unwrap()
                .list,
            &[] as &Decklist,
        ),
    ] {
        let table = GameTable::with_sideboards(
            Format::CONSTRUCTED,
            &CARDS,
            [deck.list, opponent],
            [deck.sideboard, sideboard],
        )
        .unwrap();
        play_seeded_game(
            &table,
            seed,
            &mut [Seat::P0, Seat::P1].map(|_| GreedyAgent::new(&table)),
        );
    }
}

#[test]
fn seeded_sideboarded_match_finishes() {
    let mut postboard = LEGACY_OMNI_ALUREN.to_vec();
    let mut remaining = LEGACY_OMNI_ALUREN_SIDEBOARD.to_vec();
    let stock_up = postboard
        .iter()
        .position(|&entry| entry == (4, STOCK_UP))
        .unwrap();
    let carpet = remaining
        .iter()
        .position(|&entry| entry == (4, CARPET_OF_FLOWERS))
        .unwrap();
    std::mem::swap(&mut postboard[stock_up], &mut remaining[carpet]);

    let mut wins = [0; 2];
    for (seed, main, side) in [
        (43, LEGACY_OMNI_ALUREN, LEGACY_OMNI_ALUREN_SIDEBOARD),
        (44, postboard.as_slice(), remaining.as_slice()),
        (45, postboard.as_slice(), remaining.as_slice()),
    ] {
        let table = GameTable::with_sideboards(
            Format::CONSTRUCTED,
            &CARDS,
            [
                main,
                vellum_card_names::decks::named("legacy-jeskai-control")
                    .unwrap()
                    .list,
            ],
            [side, &[]],
        )
        .unwrap();
        let mut agents = [Seat::P0, Seat::P1].map(|seat| {
            Mcts::new(
                &table,
                Sight::Hidden,
                Budget {
                    iterations: 2,
                    trees: 1,
                    parallel: false,
                },
                2 * seed + seat.index() as u64,
            )
        });
        let outcome = play_seeded_game(&table, seed, &mut agents);
        if let Outcome::Win(seat) = outcome {
            wins[seat.index()] += 1;
            if wins[seat.index()] == 2 {
                break;
            }
        }
    }
}

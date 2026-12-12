use vellum_cards::decks::{DEADGUY_ALE, DEADGUY_ALE_SIDEBOARD};
use vellum_cards::{CARDS, names};
use vellum_engine::card::{Castings, FaceIx};
use vellum_engine::{Decklist, Format, GameTable, Outcome, Profile, Scratch, Seat, State};
use vellum_scenario::prelude::*;
use vellum_search::GreedyAgent;

use crate::common::play;

const SWORDS: &str = names::SWORDS_TO_PLOWSHARES;
const SOLITUDE: &str = names::SOLITUDE;
const SPHERE: &str = names::DAMPING_SPHERE;
const SILENCE: &str = names::DEAFENING_SILENCE;

fn prove(scenario: &Scenario) {
    vellum_scenario::run(&CARDS, scenario).unwrap();
}

const fn available(card: &'static str, available: bool) -> Action {
    Action::assert(Assertion::CastAvailable {
        player: P0,
        zone: Zone::Hand,
        card,
        available,
    })
}

#[test]
fn damping_sphere_taxes_each_later_spell_and_shrinks_ancient_tomb() {
    // The second spell of a turn costs {1} more under the sphere, so with one Plains left a
    // second Swords to Plowshares cannot be cast, and with a Tomb (which taps for {C}) it can.
    const BASE: Scenario = Scenario::new("The second Swords costs one more under the sphere")
        .battlefield(P1, &[SPHERE, names::SAVANNAH_LIONS, names::SAVANNAH_LIONS])
        .hand(P0, &[SWORDS, SWORDS]);
    prove(&BASE.battlefield(P0, &[names::PLAINS; 2]).actions(
        const {
            &[
                available(SWORDS, true),
                ME.casts(SWORDS),
                Resolve,
                available(SWORDS, false),
            ]
        },
    ));
    prove(
        &BASE
            .titled("A Tomb pays the tax with one colorless mana")
            .battlefield(P0, &[names::PLAINS, names::PLAINS, names::ANCIENT_TOMB])
            .actions(const { &[ME.casts(SWORDS), Resolve, available(SWORDS, true)] }),
    );
}

#[test]
fn deafening_silence_stops_a_second_noncreature_spell_but_not_evoked_solitude() {
    prove(
        &Scenario::new("One noncreature spell per turn leaves creature spells castable")
            .battlefield(P0, &[names::PLAINS, names::PLAINS, names::SWAMP])
            .battlefield(P1, &[SILENCE, names::SAVANNAH_LIONS, names::SAVANNAH_LIONS])
            .hand(P0, &[SWORDS, names::DURESS, SOLITUDE, names::SUNTAIL_HAWK])
            .actions(
                const {
                    &[
                        ME.casts(SWORDS),
                        Resolve,
                        available(names::DURESS, false),
                        available(SOLITUDE, true),
                        Action::Cast {
                            player: P0,
                            card: SOLITUDE,
                            face: FaceIx::FRONT,
                            costs: Castings::only(0),
                        },
                        ME.has(Zone::Exile, names::SUNTAIL_HAWK, 1),
                    ]
                },
            ),
    );
}

fn play_seeded_game(table: &GameTable, seed: u64) -> Outcome {
    let mut state = State::new(table, seed, Profile::SMART).unwrap();
    let outcome = play(
        table,
        &mut state,
        &mut Scratch::new(),
        &mut [Seat::P0, Seat::P1].map(|_| GreedyAgent::new(table)),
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
fn deadguy_ale_seeded_mirror_and_control_games_finish() {
    let deck = vellum_card_names::decks::named("legacy-deadguy-ale").unwrap();
    for (seed, opponent, sideboard) in [
        (61, deck.list, deck.sideboard),
        (
            62,
            vellum_card_names::decks::named("legacy-jeskai-control")
                .unwrap()
                .list,
            &[] as &Decklist,
        ),
        (63, deck.list, deck.sideboard),
    ] {
        let table = GameTable::with_sideboards(
            Format::CONSTRUCTED,
            &CARDS,
            [deck.list, opponent],
            [deck.sideboard, sideboard],
        )
        .unwrap();
        play_seeded_game(&table, seed);
    }
}

#[test]
fn deadguy_ale_sideboarded_matches_finish() {
    // After sideboarding, three Solitude and four Orcish Bowmasters make room for the hate
    // cards that the mirror and the control deck each care about.
    let mut main = DEADGUY_ALE.to_vec();
    let mut side = DEADGUY_ALE_SIDEBOARD.to_vec();
    let out = main
        .iter()
        .position(|&entry| entry == (3, SOLITUDE))
        .unwrap();
    let incoming = side
        .iter()
        .position(|&entry| entry == (3, SILENCE))
        .unwrap();
    std::mem::swap(&mut main[out], &mut side[incoming]);

    for (index, opponent) in [
        DEADGUY_ALE,
        vellum_card_names::decks::named("legacy-jeskai-control")
            .unwrap()
            .list,
    ]
    .into_iter()
    .enumerate()
    {
        let other_side: &Decklist = if index == 0 {
            DEADGUY_ALE_SIDEBOARD
        } else {
            &[]
        };
        let mut wins = [0; 2];
        for round in 0..3u64 {
            let (list, board) = if round == 0 {
                (DEADGUY_ALE, DEADGUY_ALE_SIDEBOARD)
            } else {
                (main.as_slice(), side.as_slice())
            };
            let table = GameTable::with_sideboards(
                Format::CONSTRUCTED,
                &CARDS,
                [list, opponent],
                [board, other_side],
            )
            .unwrap();
            if let Outcome::Win(seat) = play_seeded_game(&table, 70 + 3 * index as u64 + round) {
                wins[seat.index()] += 1;
                if wins[seat.index()] == 2 {
                    break;
                }
            }
        }
    }
}

#[test]
fn phelia_blinks_an_impending_overlord_into_a_full_creature() {
    const OVERLORD: &str = names::OVERLORD_OF_THE_BALEMURK;
    const PHELIA: &str = names::PHELIA_EXUBERANT_SHEPHERD;
    prove(
        &Scenario::new("Phelia returns impending Balemurk with no time counters and a counter")
            .battlefield(P0, &[PHELIA, names::SWAMP, names::SWAMP])
            .hand(P0, &[OVERLORD])
            .library(P0, &[names::ISLAND; 12])
            .library(P1, &[names::ISLAND; 12])
            .actions(
                const {
                    &[
                        Action::Cast {
                            player: P0,
                            card: OVERLORD,
                            face: FaceIx::FRONT,
                            costs: Castings::only(0),
                        },
                        Resolve,
                        Resolve,
                        ME.creature(OVERLORD, false),
                        ME.counters(OVERLORD, CounterKind::Time, 5),
                        advance_to(1, TurnStep::BeginningOfCombat),
                        ME.passes(),
                        ME.attacks_with(PHELIA),
                        ME.target_count(1),
                        Resolve,
                        ME.has(Zone::Exile, OVERLORD, 1),
                        advance_to(1, TurnStep::End),
                        Resolve,
                        ME.controls(OVERLORD, 1),
                        ME.creature(OVERLORD, true),
                        ME.counters(OVERLORD, CounterKind::Time, 0),
                        ME.counters(PHELIA, CounterKind::PlusOne, 1),
                        Resolve,
                        // The impending cast and the return each milled four cards.
                        ME.has(Zone::Graveyard, names::ISLAND, 8),
                    ]
                },
            ),
    );
}

#[test]
fn guide_ocelot_pride_and_ajani_reach_the_blessing_and_flip() {
    const GUIDE: &str = names::GUIDE_OF_SOULS;
    const PRIDE: &str = names::OCELOT_PRIDE;
    const AJANI: &str = names::AJANI_NACATL_PARIAH;
    const CAT: &str = "Cat Token";
    const WARRIOR: &str = "Cat Warrior Token";
    prove(
        &Scenario::new("Ajani's entry gains life, so Pride's tenth permanent copies the tokens")
            .battlefield(
                P0,
                &[
                    GUIDE,
                    PRIDE,
                    names::PLAINS,
                    names::PLAINS,
                    names::PLAINS,
                    names::PLAINS,
                    names::MOUNTAIN,
                ],
            )
            .hand(P0, &[AJANI, names::LIGHTNING_BOLT])
            .actions(
                const {
                    &[
                        ME.casts(AJANI),
                        Resolve,
                        ME.chooses(DecisionKind::TriggerOrder, AJANI),
                        Resolve,
                        Resolve,
                        Resolve,
                        stack(0),
                        ME.controls(AJANI, 1),
                        ME.controls(WARRIOR, 1),
                        ME.life(22),
                        ME.player_counters(CounterKind::Energy, 2),
                        advance_to(1, TurnStep::BeginningOfCombat),
                        ME.passes(),
                        ME.done_attacking(),
                        advance_to(1, TurnStep::End),
                        Resolve,
                        ME.controls(CAT, 2),
                        ME.controls(WARRIOR, 2),
                        // The tokens' Guide triggers wait on the stack while a Cat dies.
                        ME.chooses(DecisionKind::TriggerOrder, GUIDE),
                        ME.chooses(DecisionKind::TriggerOrder, GUIDE),
                        ME.casts(names::LIGHTNING_BOLT),
                        ME.targets(CAT),
                        Resolve,
                        ME.controls(CAT, 1),
                        Resolve,
                        ME.answers(DecisionKind::YesNo, Pick::Yes),
                        ME.controls(AJANI, 0),
                        ME.controls(names::AJANI_NACATL_PARIAH, 0),
                        ME.creature("Ajani, Nacatl Avenger", false),
                    ]
                },
            ),
    );
}

#[test]
fn karakas_returns_a_legendary_phelia_and_it_can_be_cast_again() {
    const PHELIA: &str = names::PHELIA_EXUBERANT_SHEPHERD;
    prove(
        &Scenario::new("Karakas bounces Phelia, whose flash lets it return at once")
            .battlefield(P0, &[names::KARAKAS, PHELIA, names::PLAINS, names::PLAINS])
            .actions(
                const {
                    &[
                        ME.activates(names::KARAKAS, 1),
                        Resolve,
                        ME.has(Zone::Hand, PHELIA, 1),
                        ME.casts(PHELIA),
                        Resolve,
                        ME.controls(PHELIA, 1),
                    ]
                },
            ),
    );
}

//! The Doomsday deck (`decks::LEGACY_DOOMSDAY`): the pile, the zero-mana ways to crack it and the
//! stack fights around it, each played from the real cards, then seeded games of the whole deck.

use vellum_card_names::decks::{LEGACY_DOOMSDAY, LEGACY_DOOMSDAY_SIDEBOARD, named};
use vellum_cards::CARDS;
use vellum_cards::names::*;
use vellum_scenario::prelude::*;

fn prove(scenario: &Scenario) {
    vellum_scenario::run(&CARDS, scenario).unwrap_or_else(|error| panic!("{error}"));
}

/// Picks the five cards of a pile, then orders them top first.
const fn pile(cards: [&'static str; 5]) -> [Action; 9] {
    [
        ME.picks(cards[0]),
        ME.picks(cards[1]),
        ME.picks(cards[2]),
        ME.picks(cards[3]),
        ME.picks(cards[4]),
        ME.picks(cards[0]),
        ME.picks(cards[1]),
        ME.picks(cards[2]),
        ME.picks(cards[3]),
    ]
}

const FILLER: [&str; 5] = [PLAINS, MOUNTAIN, FOREST, TUNDRA, COUNTERSPELL];

#[test]
fn doomsday_flow_state_takes_two_of_the_top_three_with_an_instant_and_a_sorcery() {
    const PILE: [Action; 9] = pile(FILLER);
    const TWO: Scenario = Scenario::new("Ritual, Doomsday, a second Ritual, then Flow State")
        .battlefield(P0, &[SWAMP, SWAMP, SWAMP, ISLAND, ISLAND])
        .hand(P0, &[DARK_RITUAL, DARK_RITUAL, DOOMSDAY, FLOW_STATE])
        .library(P0, &FILLER)
        .actions(&[
            ME.casts(DARK_RITUAL),
            Resolve,
            ME.casts(DOOMSDAY),
            Resolve,
            PILE[0],
            PILE[1],
            PILE[2],
            PILE[3],
            PILE[4],
            PILE[5],
            PILE[6],
            PILE[7],
            PILE[8],
            ME.has_cards(Zone::Library, 5),
            ME.has(Zone::Graveyard, DOOMSDAY, 1),
            ME.casts(DARK_RITUAL),
            Resolve,
            ME.has(Zone::Graveyard, DARK_RITUAL, 1),
            ME.casts(FLOW_STATE),
            Resolve,
            ME.picks(PLAINS),
            ME.picks(MOUNTAIN),
            ME.has(Zone::Hand, PLAINS, 1),
            ME.has(Zone::Hand, MOUNTAIN, 1),
            ME.has_cards(Zone::Library, 3),
        ]);
    prove(&TWO);
}

#[test]
fn doomsday_flow_state_takes_what_is_left_of_a_short_library() {
    const SHORT: Scenario = Scenario::new("Flow State with two cards left and both types")
        .battlefield(P0, &[ISLAND, ISLAND])
        .hand(P0, &[FLOW_STATE])
        .graveyard(P0, &[DARK_RITUAL, DOOMSDAY])
        .library(P0, &[PLAINS, MOUNTAIN])
        .actions(&[
            ME.casts(FLOW_STATE),
            Resolve,
            ME.has(Zone::Hand, PLAINS, 1),
            ME.has(Zone::Hand, MOUNTAIN, 1),
            ME.has_cards(Zone::Library, 0),
        ]);
    prove(&SHORT);
}

#[test]
fn doomsday_zero_mana_cyclers_empty_the_pile_and_thassas_oracle_wins() {
    const CRACK: Scenario =
        Scenario::new("Cycle five cards with the Oracle's trigger on the stack")
            .battlefield(P0, &[ISLAND, ISLAND, SWAMP, SWAMP])
            .hand(
                P0,
                &[
                    THASSAS_ORACLE,
                    STREET_WRAITH,
                    STREET_WRAITH,
                    STREET_WRAITH,
                    EDGE_OF_AUTUMN,
                    EDGE_OF_AUTUMN,
                ],
            )
            .library(P0, &[ISLAND; 5])
            .actions(&[
                ME.casts(THASSAS_ORACLE),
                Resolve,
                ME.activates(STREET_WRAITH, 0),
                ME.activates(STREET_WRAITH, 0),
                ME.activates(STREET_WRAITH, 0),
                ME.life(14),
                ME.activates(EDGE_OF_AUTUMN, 1),
                ME.picks(SWAMP),
                ME.activates(EDGE_OF_AUTUMN, 1),
                ME.picks(SWAMP),
                Resolve,
                Resolve,
                Resolve,
                Resolve,
                Resolve,
                ME.has_cards(Zone::Library, 0),
                Resolve,
                wins(ME),
            ]);
    const FIZZLE: Scenario = Scenario::new("Edge of Autumn cast with five lands finds nothing")
        .battlefield(P0, &[FOREST; 5])
        .hand(P0, &[EDGE_OF_AUTUMN])
        .library(P0, &[PLAINS, ISLAND])
        .actions(&[
            ME.casts(EDGE_OF_AUTUMN),
            Resolve,
            ME.has_cards(Zone::Battlefield, 5),
            ME.has_cards(Zone::Library, 2),
        ]);
    prove(&CRACK);
    prove(&FIZZLE);
}

#[test]
fn doomsday_personal_tutor_puts_doomsday_on_top_and_consider_keeps_or_bins_it() {
    const LIBRARY: [&str; 4] = [PLAINS, DOOMSDAY, MOUNTAIN, FOREST];
    const KEEP: Scenario = Scenario::new("Consider keeps the tutored Doomsday and draws it")
        .battlefield(P0, &[ISLAND, ISLAND])
        .hand(P0, &[PERSONAL_TUTOR, CONSIDER])
        .library(P0, &LIBRARY)
        .actions(&[
            ME.casts(PERSONAL_TUTOR),
            Resolve,
            ME.picks_up_to(DOOMSDAY),
            ME.library_top(&[DOOMSDAY]),
            ME.casts(CONSIDER),
            Resolve,
            ME.done_picking(),
            ME.has(Zone::Hand, DOOMSDAY, 1),
        ]);
    const BIN: Scenario = Scenario::new("Consider bins the tutored Doomsday")
        .battlefield(P0, &[ISLAND, ISLAND])
        .hand(P0, &[PERSONAL_TUTOR, CONSIDER])
        .library(P0, &LIBRARY)
        .actions(&[
            ME.casts(PERSONAL_TUTOR),
            Resolve,
            ME.picks_up_to(DOOMSDAY),
            ME.casts(CONSIDER),
            Resolve,
            ME.picks_up_to(DOOMSDAY),
            ME.has(Zone::Graveyard, DOOMSDAY, 1),
            ME.has_cards(Zone::Hand, 1),
        ]);
    prove(&KEEP);
    prove(&BIN);
}

#[test]
fn doomsday_flusterstorm_with_three_spells_before_it_makes_four_taxes() {
    const WAR: Scenario = Scenario::new("Flusterstorm copies tax Force of Negation")
        .battlefield(P0, &[SWAMP, SWAMP, ISLAND])
        .hand(P0, &[DARK_RITUAL, DOOMSDAY, FLUSTERSTORM])
        .library(P0, &FILLER)
        .battlefield(P1, &[ISLAND; 7])
        .hand(P1, &[FORCE_OF_NEGATION])
        .actions(&[
            ME.casts(DARK_RITUAL),
            Resolve,
            ME.casts(DOOMSDAY),
            ME.passes(),
            THEM.casts(FORCE_OF_NEGATION),
            ME.casts(FLUSTERSTORM),
            ME.targets(FORCE_OF_NEGATION),
            Resolve,
            ME.targets(FORCE_OF_NEGATION),
            ME.targets(FORCE_OF_NEGATION),
            ME.targets(FORCE_OF_NEGATION),
            stack(6),
            Resolve,
            THEM.no(),
            THEM.has(Zone::Graveyard, FORCE_OF_NEGATION, 1),
        ]);
    prove(&WAR);
}

#[test]
fn doomsday_voice_of_victory_stops_every_counterspell_on_the_controllers_turn() {
    const VOICE: &str = VOICE_OF_VICTORY;
    const PILE: [Action; 9] = pile(FILLER);
    const LOCK: Scenario = Scenario::new("The opponent cannot answer Doomsday on our turn")
        .battlefield(P0, &[VOICE, SWAMP, SWAMP])
        .hand(P0, &[DARK_RITUAL, DOOMSDAY])
        .library(P0, &FILLER)
        .battlefield(P1, &[ISLAND; 4])
        .hand(P1, &[FORCE_OF_WILL, FORCE_OF_NEGATION, FLUSTERSTORM])
        .actions(&[
            ME.casts(DARK_RITUAL),
            // Nobody can respond, so the opponent is never given priority with the spell.
            Resolve,
            ME.has(Zone::Graveyard, DARK_RITUAL, 1),
            ME.casts(DOOMSDAY),
            Resolve,
            PILE[0],
            PILE[1],
            PILE[2],
            PILE[3],
            PILE[4],
            PILE[5],
            PILE[6],
            PILE[7],
            PILE[8],
            ME.has(Zone::Graveyard, DOOMSDAY, 1),
        ]);
    const UNLOCK: Scenario = Scenario::new("The opponent answers on their own turn")
        .at(2, P1, TurnStep::PrecombatMain)
        .battlefield(P0, &[VOICE, ISLAND, ISLAND])
        .hand(P0, &[FLUSTERSTORM])
        .battlefield(P1, &[ISLAND, ISLAND])
        .hand(P1, &[PONDER])
        .actions(&[
            THEM.casts(PONDER),
            ME.casts(FLUSTERSTORM),
            ME.targets(PONDER),
            Resolve,
            THEM.no(),
            THEM.has(Zone::Graveyard, PONDER, 1),
        ]);
    const BEATDOWN: Scenario =
        Scenario::new("Voice of Victory's Warriors are sacrificed at the end")
            .battlefield(P0, &[VOICE])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(VOICE),
                Resolve,
                ME.attacking(WARRIOR_TOKEN, 2),
                advance_to(1, TurnStep::End),
                Resolve,
                ME.controls(WARRIOR_TOKEN, 0),
                THEM.life(17),
            ]);
    prove(&LOCK);
    prove(&UNLOCK);
    prove(&BEATDOWN);
}

const WARRIOR_TOKEN: &str = "Warrior Token";

/// A decklist as owned entries.
type Cards = Vec<(u8, &'static str)>;

fn size(deck: &[(u8, &str)]) -> usize {
    deck.iter().map(|&(n, _)| usize::from(n)).sum()
}

/// `main` and `side` after taking `out` from the main deck and putting `into` there, the two
/// lists the next game of a match starts with.
fn board(out: &[(u8, &'static str)], into: &[(u8, &'static str)]) -> (Cards, Cards) {
    let mut main = LEGACY_DOOMSDAY.to_vec();
    let mut side = LEGACY_DOOMSDAY_SIDEBOARD.to_vec();
    for &(count, card) in out {
        let slot = main.iter_mut().find(|entry| entry.1 == card).unwrap();
        slot.0 -= count;
        match side.iter_mut().find(|entry| entry.1 == card) {
            Some(entry) => entry.0 += count,
            None => side.push((count, card)),
        }
    }
    for &(count, card) in into {
        let slot = side.iter_mut().find(|entry| entry.1 == card).unwrap();
        slot.0 -= count;
        match main.iter_mut().find(|entry| entry.1 == card) {
            Some(entry) => entry.0 += count,
            None => main.push((count, card)),
        }
    }
    main.retain(|entry| entry.0 > 0);
    side.retain(|entry| entry.0 > 0);
    (main, side)
}

#[test]
fn the_doomsday_decklist_is_registered_with_its_sideboard() {
    let deck = named("legacy-doomsday").unwrap();
    assert_eq!(size(deck.list), 60);
    assert_eq!(size(deck.sideboard), 15);
    assert!(!deck.shared);
}

#[test]
fn doomsday_seeded_mainboard_and_sideboarded_games_finish() {
    let doomsday = named("legacy-doomsday").unwrap();
    let control = named("legacy-jeskai-control").unwrap();
    let configurations = [
        board(
            &[(3, DAZE), (3, THOUGHTSEIZE)],
            &[(3, FORCE_OF_NEGATION), (3, FATAL_PUSH)],
        ),
        board(
            &[(2, EDGE_OF_AUTUMN), (2, PERSONAL_TUTOR)],
            &[
                (2, FLUSTERSTORM),
                (1, VOICE_OF_VICTORY),
                (1, JACE_WIELDER_OF_MYSTERIES),
            ],
        ),
        board(
            &[(2, LOTUS_PETAL), (3, PONDER)],
            &[(2, MURKTIDE_REGENT), (3, LEYLINE_OF_THE_VOID)],
        ),
    ];
    let mut seed = 200;
    for opponent in [doomsday.list, control.list] {
        let other_side = if opponent == doomsday.list {
            doomsday.sideboard
        } else {
            control.sideboard
        };
        seed += 1;
        crate::families::play_legacy_lands_fixture(
            seed,
            [doomsday.list, opponent],
            [doomsday.sideboard, other_side],
        );
        for (main, side) in &configurations {
            assert_eq!(size(main), 60);
            assert_eq!(size(side), 15);
            seed += 1;
            crate::families::play_legacy_lands_fixture(seed, [main, opponent], [side, other_side]);
        }
    }
}

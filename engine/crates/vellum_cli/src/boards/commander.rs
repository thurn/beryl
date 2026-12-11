//! Mid-game Commander tables of three, four and six seats, from which the client's tickets
//! show the table, the command zone and commander damage. The seats play the test-bed decks'
//! cards: a white deck led by Adeline, a blue one by Urza, a green one by Reki and a black one
//! by Griselbrand. Each seat has five to nine permanents, a commander that has been cast
//! before (so its tax is already paid) either on the battlefield or in the command zone, a
//! life total between 18 and 40, and combat damage taken from another seat's commander. The
//! human, the first seat, is the active player in the precombat main phase of a late turn.

use vellum_card_names::names::{
    ADELINE_RESPLENDENT_CATHAR, ARCANE_SIGNET, BLOOD_ARTIST, BRAINSTORM, CHROMATIC_LANTERN,
    COUNTERSPELL, DRUDGE_SKELETONS, ELVISH_MYSTIC, FATAL_PUSH, FOREST, GIANT_GROWTH,
    GLORIOUS_ANTHEM, GRISELBRAND, ISLAND, KALONIAN_HYDRA, KNIGHT_OF_GRACE, LEONIN_SCIMITAR,
    LLANOWAR_ELVES, LORD_OF_ATLANTIS, MOTHER_OF_RUNES, NARSET_PARTER_OF_VEILS, NATURALIZE,
    NULL_ROD, OUST, PLAINS, REKI_THE_HISTORY_OF_KAMIGAWA, SMUGGLERS_COPTER, SNAPCASTER_MAGE,
    SNUFF_OUT, SOUL_WARDEN, SWAMP, SWORDS_TO_PLOWSHARES, TARMOGOYF, URZA_LORD_HIGH_ARTIFICER,
};
use vellum_engine::{DecisionKind, Seat, TurnStep};
use vellum_scenario::{Action, GameFormat, P0, P1, P2, P3, P4, P5, Permanent, Pick, Scenario};

use super::shorthand::choose;

/// The permanents of the white seat, Adeline among them: 8 in all.
const WHITE: &[Permanent] = &[
    Permanent::new(ADELINE_RESPLENDENT_CATHAR),
    Permanent::new(GLORIOUS_ANTHEM),
    Permanent::new(SOUL_WARDEN),
    Permanent::new(KNIGHT_OF_GRACE),
    Permanent::new(MOTHER_OF_RUNES).tapped(),
    Permanent::new(LEONIN_SCIMITAR),
    Permanent::new(PLAINS),
    Permanent::new(PLAINS),
];

/// The permanents of the blue seat, without Urza, which waits in the command zone: 7 in all.
const BLUE: &[Permanent] = &[
    Permanent::new(NARSET_PARTER_OF_VEILS),
    Permanent::new(SNAPCASTER_MAGE),
    Permanent::new(LORD_OF_ATLANTIS),
    Permanent::new(SMUGGLERS_COPTER),
    Permanent::new(ARCANE_SIGNET),
    Permanent::new(ISLAND),
    Permanent::new(ISLAND).tapped(),
];

/// The permanents of the green seat, Reki among them: 7 in all.
const GREEN: &[Permanent] = &[
    Permanent::new(REKI_THE_HISTORY_OF_KAMIGAWA),
    Permanent::new(LLANOWAR_ELVES),
    Permanent::new(ELVISH_MYSTIC),
    Permanent::new(TARMOGOYF),
    Permanent::new(KALONIAN_HYDRA).tapped(),
    Permanent::new(CHROMATIC_LANTERN),
    Permanent::new(FOREST),
];

/// The permanents of the black seat, without Griselbrand, which waits in the command zone: 6
/// in all.
const BLACK: &[Permanent] = &[
    Permanent::new(BLOOD_ARTIST),
    Permanent::new(DRUDGE_SKELETONS),
    Permanent::new(NULL_ROD),
    Permanent::new(ARCANE_SIGNET),
    Permanent::new(SWAMP),
    Permanent::new(SWAMP).tapped(),
];

/// The permanents of a second black seat, Griselbrand among them: 7 in all.
const BLACK_LED: &[Permanent] = &[
    Permanent::new(GRISELBRAND),
    Permanent::new(BLOOD_ARTIST),
    Permanent::new(DRUDGE_SKELETONS),
    Permanent::new(NULL_ROD),
    Permanent::new(ARCANE_SIGNET),
    Permanent::new(SWAMP),
    Permanent::new(SWAMP),
];

const WHITE_HAND: &[&str] = &[SWORDS_TO_PLOWSHARES, OUST, PLAINS];
const BLUE_HAND: &[&str] = &[COUNTERSPELL, BRAINSTORM, ISLAND];
const GREEN_HAND: &[&str] = &[GIANT_GROWTH, NATURALIZE, FOREST];
const BLACK_HAND: &[&str] = &[FATAL_PUSH, SNUFF_OUT, SWAMP];

/// A table of `seats` seats at turn `turn`, in the first seat's precombat main phase.
const fn pod(name: &'static str, seats: u8, turn: u16) -> Scenario {
    Scenario::new(name)
        .seats(seats)
        .format(GameFormat::Commander)
        .at(turn, P0, TurnStep::PrecombatMain)
}

/// The first three seats of every table: white and green with their commanders on the
/// battlefield, blue with Urza in the command zone after two casts. Life, tax and commander
/// damage differ by seat, and each has been dealt damage by the commander of the seat before.
const fn three(name: &'static str, seats: u8, turn: u16) -> Scenario {
    pod(name, seats, turn)
        .commander(P0, ADELINE_RESPLENDENT_CATHAR)
        .permanents(P0, WHITE)
        .hand(P0, WHITE_HAND)
        .commander_casts(P0, 1)
        .life(P0, 31)
        .commander_damage(P0, P2, 6)
        .command_zone(P1, &[URZA_LORD_HIGH_ARTIFICER])
        .permanents(P1, BLUE)
        .hand(P1, BLUE_HAND)
        .commander_casts(P1, 2)
        .life(P1, 24)
        .commander_damage(P1, P0, 9)
        .commander(P2, REKI_THE_HISTORY_OF_KAMIGAWA)
        .permanents(P2, GREEN)
        .hand(P2, GREEN_HAND)
        .commander_casts(P2, 1)
        .life(P2, 18)
        .commander_damage(P2, P1, 4)
}

/// The black seat with its commander in the command zone after three casts.
#[allow(clippy::large_types_passed_by_value)] // a `Scenario` is a `Copy` value, built by value
const fn black(
    scenario: Scenario,
    seat: Seat,
    life: i16,
    damage_from: Seat,
    damage: u8,
) -> Scenario {
    scenario
        .command_zone(seat, &[GRISELBRAND])
        .permanents(seat, BLACK)
        .hand(seat, BLACK_HAND)
        .commander_casts(seat, 3)
        .life(seat, life)
        .commander_damage(seat, damage_from, damage)
}

/// Mid-game Commander boards for the multiplayer table.
pub(super) const COMMANDER: &[Scenario] = &[
    // Three seats, turn 7: the first seat's turn comes round again.
    three("commander-pod-3", 3, 7).commander_damage(P1, P2, 5),
    // Four seats, turn 9: the black seat's Griselbrand is in the command zone.
    black(three("commander-pod-4", 4, 9), P3, 40, P1, 12),
    // The same four seats a turn later, in the blue seat's precombat main phase. The black seat
    // aims Blood Artist's trigger at the first seat (Kalonian Hydra, put on the battlefield
    // without its counters, dies at once) and casts Fatal Push at the first seat's Soul Warden,
    // whose death triggers Blood Artist again. Then the blue seat attacks the first seat with
    // Snapcaster Mage, so the first seat sees one opponent act against them and then another.
    black(three("commander-pod-4-attack", 4, 10), P3, 40, P1, 12)
        .at(10, P1, TurnStep::PrecombatMain)
        .actions(&[
            Action::answer(P3, DecisionKind::Target, Pick::Player { player: P0 }),
            Action::cast(P3, FATAL_PUSH),
            choose(P3, DecisionKind::Target, SOUL_WARDEN),
            Action::answer(P3, DecisionKind::Target, Pick::Player { player: P0 }),
            choose(P1, DecisionKind::Attacker, SNAPCASTER_MAGE),
            Action::answer(P1, DecisionKind::AttackTarget, Pick::Player { player: P0 }),
            Action::answer(P1, DecisionKind::Attacker, Pick::Done),
        ]),
    // Six seats, turn 13: a second blue seat and a second black seat join. The last seat has
    // been dealt 21 combat damage by Adeline, so it loses at the game's first state-based check
    // (CR 704.6c) and has left the game by the time the first seat has priority.
    black(three("commander-pod-6", 6, 13), P3, 37, P1, 12)
        .command_zone(P4, &[URZA_LORD_HIGH_ARTIFICER])
        .permanents(P4, BLUE)
        .hand(P4, BLUE_HAND)
        .commander_casts(P4, 4)
        .life(P4, 22)
        .commander_damage(P4, P3, 7)
        .commander(P5, GRISELBRAND)
        .permanents(P5, BLACK_LED)
        .hand(P5, BLACK_HAND)
        .commander_casts(P5, 1)
        .life(P5, 19)
        .commander_damage(P5, P0, 21),
];

//! Mana of the colors in a player's commander's color identity (see CR 903.4f): what Command
//! Tower and Arcane Signet make.

use crate::SPELL_A;
use crate::facade::card::{
    Ability, CardDef, Castings, Colors, Cost, Face, FaceIx, ManaCost, Supertypes, Types,
};
use crate::facade::ids::Seat;
use crate::facade::replacement::event::Sink;
use crate::facade::state::Zone;
use crate::facade::zone::Place;
use crate::facade::{
    CardTable, Choice, Decision, DecisionKind, Decklist, GameTable, Large, Opt, Profile, Replay,
    Scratch, State, Step, TurnStep, apply, next,
};
use vellum_card::Term;
use vellum_kernel::format::Format;

/// "{T}: Add one mana of any color in your commander's color identity."
static IDENTITY_LAND: CardDef = vellum_card::card(
    "Test Identity Land",
    &[Face {
        types: Types::LAND,
        abilities: &[Ability::mana_of(Cost::TAP, &[Term::commander_identity(1)])],
        ..Face::EMPTY
    }],
);

/// A legendary creature costing {1}{W}.
static COMMANDER: CardDef = vellum_card::card(
    "Test Identity Commander",
    &[Face {
        supertypes: Supertypes::LEGENDARY,
        types: Types::CREATURE,
        cost: ManaCost::new(1, [1, 0, 0, 0, 0, 0]),
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&IDENTITY_LAND, &SPELL_A, &COMMANDER]);

const LIBRARY: &Decklist = &[(50, "Test Identity Land"), (49, "Test Spell A")];
const LEADER: &Decklist = &[(1, "Test Identity Commander")];

/// A Commander game of as many seats as `identities` has entries, seat `i`'s commander having
/// the color identity `identities[i]`, with the first seat holding priority in its first main
/// phase.
fn commander_game(identities: &[Colors]) -> (GameTable, State<Large>) {
    let seats = identities.len();
    let t = GameTable::with_commanders(
        Format::COMMANDER,
        &CARDS,
        &vec![LIBRARY; seats],
        &vec![LEADER; seats],
        identities,
    )
    .unwrap();
    let mut s = State::<Large>::deal(&t, 11, Profile::EXACT).unwrap();
    while decide(&t, &mut s).kind != DecisionKind::Priority {
        // Play first, and keep.
        apply(&mut s, &t, &mut Scratch::new(), &mut Replay, Choice(0));
    }
    (t, s)
}

fn decide(t: &GameTable, s: &mut State<Large>) -> Decision<Large> {
    match next(s, t, &mut Scratch::new(), &mut Replay) {
        Step::Decide(d) => d,
        Step::Over(o) => panic!("the game ended: {o:?}"),
    }
}

/// Gives `player` priority in their precombat main phase with two untapped identity lands
/// from their library, and answers whether they may cast their {1}{W} commander. Only the
/// first two seats cast: a seat past the second can't yet record a mana ability's controller.
fn may_cast_commander(t: &GameTable, s: &mut State<Large>, player: Seat) -> bool {
    let mut board = s.board();
    board.set_active(player);
    board.set_step(TurnStep::PrecombatMain);
    board.set_priority(player);
    for _ in 0..2 {
        let land = *s
            .library(player)
            .iter()
            .find(|&&slot| s.definition_name(t, slot) == IDENTITY_LAND.name)
            .expect("a land left in the library");
        s.move_object(&mut Sink::off(), land, Zone::Battlefield, Place::Top)
            .unwrap();
    }
    let commanders: Vec<_> = crate::fixture_slots(s.commanders_of(player)).collect();
    let cast = Opt::Cast {
        slot: commanders[0],
        face: FaceIx::FRONT,
        costs: Castings::NONE,
    };
    let d = decide(t, s);
    d.kind == DecisionKind::Priority
        && (0..d.len()).any(|i| d.candidates.option(Choice(i as u16)) == Some(cast))
}

/// Two identity lands pay {1}{W} for a player whose commander is white, and not for one whose
/// commander is blue or colorless: each land makes one mana of a color in its controller's
/// commander's identity, and none outside it.
fn identity_lands_make_their_controllers_colors(seats: usize) {
    let mut identities = vec![Colors::RED; seats];
    identities[0] = Colors::WHITE;
    identities[1] = Colors::BLUE;
    let (t, mut s) = commander_game(&identities);
    assert_eq!(t.commander_identity(Seat::P0), Colors::WHITE.0);
    assert_eq!(t.commander_identity(Seat::P1), Colors::BLUE.0);
    assert!(may_cast_commander(&t, &mut s, Seat::P0));
    assert!(!may_cast_commander(&t, &mut s, Seat::P1));
    s.check_invariants(&t).unwrap();

    // If your commander has no colors in its color identity, the land produces no mana.
    let mut identities = vec![Colors::WHITE; seats];
    identities[0] = Colors::NONE;
    let (t, mut s) = commander_game(&identities);
    assert_eq!(t.commander_identity(Seat::P0), 0);
    assert!(!may_cast_commander(&t, &mut s, Seat::P0));
}

#[test]
fn commander_identity_mana_is_the_controllers_commanders_colors() {
    for seats in [4, 6] {
        identity_lands_make_their_controllers_colors(seats);
    }
}

/// A seat with no entry in the identities given to the table has an empty identity.
#[test]
fn a_seat_past_the_identities_has_none() {
    let t = GameTable::with_commanders(
        Format::COMMANDER,
        &CARDS,
        &[LIBRARY; 3],
        &[LEADER; 3],
        &[Colors::WHITE],
    )
    .unwrap();
    assert_eq!(t.commander_identity(Seat::P0), Colors::WHITE.0);
    assert_eq!(t.commander_identity(Seat::P1), 0);
    assert_eq!(t.commander_identity(Seat::P2), 0);
}

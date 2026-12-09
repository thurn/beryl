//! A Class's level ability, which no implemented card can be set up to reach alone.

use vellum_card::{Ability, CardDef, Cost, Designation, Face, ManaCost, Types};
use vellum_kernel::format::Format;

use super::events::find;
use crate::facade::ids::Seat;
use crate::facade::objects::designation;
use crate::facade::replacement::event::{Event, Sink};
use crate::facade::state::{TurnStep, Zone};
use crate::facade::{CardTable, GameTable, Profile, State};

static CLASS: CardDef = CardDef {
    name: "Test Class",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[
            Ability::level(2, Cost::mana(ManaCost::generic(1))),
            Ability::level(3, Cost::mana(ManaCost::generic(2))),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&CLASS, &super::LAND]);

/// The views tell a client that a Class gained a level by the event its level ability notes
/// as it resolves, so that the client lights the new level's disc then. Resolving the ability
/// of a level the Class already has notes nothing, because nothing changed.
#[test]
fn gaining_a_level_notes_the_class_level_event() {
    let deck = [(20, super::LAND.name), (1, CLASS.name)];
    let table = GameTable::new(Format::CONSTRUCTED, &CARDS, [&deck, &deck]).unwrap();
    let mut state: State = State::new(&table, 3, Profile::EXACT).unwrap();
    state.board().begin_at(1, Seat::P0, TurnStep::PrecombatMain);
    let class = find(&state, &table, Seat::P0, CLASS.name);
    state.board().place(class, Zone::Battlefield).unwrap();
    let source = Some(state.object_ref(class));
    let mut sink = Sink::recording();
    designation::resolve(
        &mut state,
        &table,
        &mut sink,
        source,
        Designation::LevelUp(2),
    )
    .unwrap();
    assert_eq!(state.class_level(class), 2);
    let gained: Vec<u8> = (sink.events().iter())
        .filter_map(|event| match *event {
            Event::ClassLevel { object, level } if object.slot == class => Some(level),
            _ => None,
        })
        .collect();
    assert_eq!(gained, [2]);
    let mut again = Sink::recording();
    designation::resolve(
        &mut state,
        &table,
        &mut again,
        source,
        Designation::LevelUp(2),
    )
    .unwrap();
    assert!(
        !(again.events().iter()).any(|event| matches!(event, Event::ClassLevel { .. })),
        "{:?}",
        again.events()
    );
}

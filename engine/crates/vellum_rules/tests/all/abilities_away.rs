//! Abilities that work outside the battlefield (CR 113.6) and state triggers (CR 603.8), each
//! shown with a test card no printed card of the pool is yet.

use vellum_card::effect::build::{gain_life, you};

use super::begin;
use super::events::{find, put, resolve_all};
use crate::facade::bitboard::Bitboard;
use crate::facade::card::{
    Ability, Amount, CardDef, Condition, Face, Objects, Players, Replacement, Subject, Trigger,
    TriggerEvent, Types,
};
use crate::facade::filter::Filter;
use crate::facade::ids::{Seat, Slot};
use crate::facade::layout::{Small, index};
use crate::facade::replacement::event::{self, Entry, Event, Reason, Sink};
use crate::facade::state::{StackItem, Zone, ZoneKey};
use crate::facade::table::{Capability, TableError};
use crate::facade::zone::Place;
use crate::facade::{CardTable, Decklist, GameTable, Profile, Scratch, State};
use vellum_card::Comparison;
use vellum_kernel::format::Format;
use vellum_kernel::listener::Unmatched;
use vellum_kernel::two_player::TwoPlayerSeat as _;

static LAND: CardDef = CardDef {
    name: "Test Land",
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
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "Whenever you draw a card, if this card is in your graveyard, you gain 1 life."
static GHOST: CardDef = CardDef {
    name: "Test Ghost",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::triggered(&Trigger::draws(Players::You))
            .in_graveyard()
            .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "Whenever a creature dies, if this card is in your graveyard, you gain 1 life."
static MOURNER: CardDef = CardDef {
    name: "Test Graveyard Mourner",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::triggered(&Trigger::of(
            TriggerEvent::Dies,
            Subject::A(Filter::Types(Types::CREATURE)),
        ))
        .in_graveyard()
        .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
/// "When you have no cards in hand, you gain 1 life."
static LONER: CardDef = CardDef {
    name: "Test Loner",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::triggered(&Trigger::state(&Condition::Compare(
            Amount::Count(&Objects::All {
                zone: Zone::Hand,
                filter: Filter::Whose(&Players::You),
            }),
            Comparison::Equal,
            Amount::Fixed(0),
        )))
        .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &BEAR, &GHOST, &MOURNER, &LONER]);

const DECK: &Decklist = &[
    (4, "Test Bear"),
    (2, "Test Ghost"),
    (1, "Test Graveyard Mourner"),
    (1, "Test Loner"),
    (30, "Test Land"),
];

/// A game in the starting player's first main phase.
fn game() -> (GameTable, State, Seat, Scratch) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut s = State::new(&t, 7, Profile::EXACT).unwrap();
    begin(&t, &mut s);
    let p = s.turn().starting_player();
    (t, s, p, Scratch::new())
}

/// Moves the object in `slot` to `to` with no event, as a test arranges a position.
fn place(s: &mut State, slot: Slot, to: Zone) {
    s.move_object(&mut Sink::off(), slot, to, Place::Top)
        .unwrap();
}

/// `player` drawing one card, as the event of it.
fn draw(t: &GameTable, s: &mut State, x: &mut Scratch, player: Seat) {
    event::settle(s, t, &mut x.events, Event::Draw { player, cards: 1 }).unwrap();
}

#[test]
fn an_ability_that_works_in_a_graveyard_triggers_only_there() {
    let (t, mut s, p, mut x) = game();
    let ghost = put(&t, &mut s, &mut x, p, "Test Ghost");
    draw(&t, &mut s, &mut x, p);
    assert!(s.triggers().is_empty(), "not on the battlefield");
    place(&mut s, ghost, Zone::Graveyard);
    draw(&t, &mut s, &mut x, p.opponent());
    assert!(s.triggers().is_empty(), "not its owner's draw");
    draw(&t, &mut s, &mut x, p);
    assert_eq!(s.triggers().len(), 1);
    assert_eq!(s.triggers()[0].of.source, Some(s.object_ref(ghost)));
    assert_eq!(
        s.triggers()[0].of.controller.seat(),
        p,
        "its owner controls it"
    );
    let life = s.player(p).life();
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(s.player(p).life(), life + 1);
    place(&mut s, ghost, Zone::Exile);
    draw(&t, &mut s, &mut x, p);
    assert!(s.triggers().is_empty(), "nor in exile");
}

/// An ability in a graveyard looks back at a creature dying as one on the battlefield does
/// (CR 603.10a).
#[test]
fn an_ability_in_a_graveyard_sees_a_creature_die() {
    let (t, mut s, p, mut x) = game();
    let mourner = find(&s, &t, p, "Test Graveyard Mourner");
    place(&mut s, mourner, Zone::Graveyard);
    let bear = put(&t, &mut s, &mut x, p, "Test Bear");
    let dead = s.object_ref(bear);
    event::move_batch(
        &mut s,
        &t,
        &mut x.events,
        Bitboard::single(bear),
        Zone::Graveyard,
        Reason::Effect,
        Entry::default(),
    )
    .unwrap();
    assert_eq!(s.triggers().len(), 1);
    assert_eq!(s.triggers()[0].info.object, Some(dead));
    assert!(s.last_known(dead).is_some(), "the bear as it last existed");
}

/// Empties `player`'s hand into their graveyard.
fn empty_hand(s: &mut State, player: Seat) {
    for slot in crate::fixture_slots(s.zone(ZoneKey::Of(player, Zone::Hand))) {
        place(s, slot, Zone::Graveyard);
    }
}

#[test]
fn a_state_trigger_does_not_trigger_again_while_waiting_or_on_the_stack() {
    let (t, mut s, p, mut x) = game();
    put(&t, &mut s, &mut x, p, "Test Loner");
    crate::facade::sba::check(&mut s, &t, &mut x.events).unwrap();
    assert!(s.triggers().is_empty(), "a hand with cards");
    empty_hand(&mut s, p);
    for _ in 0..2 {
        crate::facade::sba::check(&mut s, &t, &mut x.events).unwrap();
        assert_eq!(s.triggers().len(), 1, "once while it waits");
    }
    crate::facade::stack::trigger::put_on_stack(&mut s, &t, &mut x.events, index::<Small>(0))
        .unwrap();
    crate::facade::sba::check(&mut s, &t, &mut x.events).unwrap();
    assert!(s.triggers().is_empty(), "nor while it is on the stack");
    assert!(matches!(
        s.stack().last().map(|e| &e.item),
        Some(StackItem::Triggered { .. })
    ));
    // It resolves whatever the hand holds then: a state trigger has no intervening "if".
    let card = s.library(p)[0];
    place(&mut s, card, Zone::Hand);
    let life = s.player(p).life();
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(s.player(p).life(), life + 1);
    assert!(s.triggers().is_empty(), "the hand holds a card");
    empty_hand(&mut s, p);
    crate::facade::sba::check(&mut s, &t, &mut x.events).unwrap();
    assert_eq!(
        s.triggers().len(),
        1,
        "it triggers again once it has left the stack"
    );
}

/// "When you control no creatures, you gain 1 life." Its condition counts permanents, as
/// Dandân's does, so the kernel watches it and the state triggers are matched only after the
/// layer results were stored or while one waits or is on the stack.
static WATCHER: CardDef = CardDef {
    name: "Test Watcher",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::triggered(&Trigger::state(&Condition::Compare(
            Amount::Count(&Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::All(&[
                    Filter::Types(Types::CREATURE),
                    Filter::Whose(&Players::You),
                ]),
            }),
            Comparison::Equal,
            Amount::Fixed(0),
        )))
        .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
static WATCHED: CardTable = CardTable::new(&[&LAND, &BEAR, &WATCHER]);
const WATCHED_DECK: &Decklist = &[(4, "Test Bear"), (1, "Test Watcher"), (30, "Test Land")];

/// A state trigger whose condition the kernel watches is not matched again while nothing
/// changes, but one taken off the stack with nothing else changing (as a counterspell for
/// abilities does) triggers again at the next check (CR 603.8).
#[test]
fn a_watched_state_trigger_taken_off_the_stack_triggers_again() {
    let t = GameTable::new(Format::CONSTRUCTED, &WATCHED, [WATCHED_DECK, WATCHED_DECK]).unwrap();
    assert!(!t.can(Capability::UnwatchedStateTrigger));
    let mut s = State::new(&t, 7, Profile::EXACT).unwrap();
    begin(&t, &mut s);
    let p = s.turn().starting_player();
    let mut x = Scratch::new();
    let bear = put(&t, &mut s, &mut x, p, "Test Bear");
    put(&t, &mut s, &mut x, p, "Test Watcher");
    crate::facade::sba::check(&mut s, &t, &mut x.events).unwrap();
    assert!(s.triggers().is_empty(), "a creature on the battlefield");
    assert!(!s.states_due(), "matched, and none waits");
    crate::facade::sba::check(&mut s, &t, &mut x.events).unwrap();
    assert!(s.triggers().is_empty(), "nothing changed");
    place(&mut s, bear, Zone::Graveyard);
    crate::facade::sba::check(&mut s, &t, &mut x.events).unwrap();
    assert_eq!(s.triggers().len(), 1, "no creature");
    crate::facade::stack::trigger::put_on_stack(&mut s, &t, &mut x.events, index::<Small>(0))
        .unwrap();
    crate::facade::sba::check(&mut s, &t, &mut x.events).unwrap();
    assert!(s.triggers().is_empty(), "not while it is on the stack");
    assert!(s.take_ability_off_stack(&mut Sink::off(), 0).is_some());
    crate::facade::sba::check(&mut s, &t, &mut x.events).unwrap();
    assert_eq!(s.triggers().len(), 1, "again once it has left the stack");
}

/// Abilities that say they work where the engine looks for none of their kind.
static RECLUSE: CardDef = CardDef {
    name: "Test Recluse",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::replacing(&Replacement::ENTERS_TAPPED).in_graveyard()],
        ..Face::EMPTY
    }],
    tokens: &[],
};
static WANDERER: CardDef = CardDef {
    name: "Test Wanderer",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::triggered(&Trigger::draws(Players::You))
            .everywhere()
            .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
    tokens: &[],
};
static REFUSED: CardTable = CardTable::new(&[&LAND, &RECLUSE, &WANDERER]);

#[test]
fn the_table_refuses_an_ability_that_works_where_the_engine_does_not_look() {
    let table = |name: &'static str| {
        let deck: &Decklist = &[(1, name), (39, "Test Land")];
        GameTable::new(Format::CONSTRUCTED, &REFUSED, [deck, deck]).map(|_| ())
    };
    assert_eq!(
        table("Test Recluse"),
        Err(TableError::Zone {
            card: "Test Recluse"
        })
    );
    // A hand or a library, where a card may yet be dealt anew.
    assert_eq!(
        table("Test Wanderer"),
        Err(TableError::Trigger {
            card: "Test Wanderer",
            unmatched: Unmatched::Zone
        })
    );
}

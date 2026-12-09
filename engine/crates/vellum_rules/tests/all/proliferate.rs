//! Proliferate (see CR 701.34a), with test-only cards: what is offered, what each choice is
//! given, and the replacement effects of counters on what it puts.
//!
//! Implements: none. Exercises proliferate's choice and its counters.

use vellum_card::phrases::creature_you_control;
use vellum_card::{Ability, CardDef, Cost, CounterKind, Effect, Face, Replacement, Rewrite, Types};

use super::{LAND, cast::Game};
use crate::facade::card::Purpose;
use crate::facade::decision::DecisionKind;
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Decklist, Opt, Profile};
use vellum_card::ObjectAbility;

/// "{0}: Proliferate."
static PROLIFERATOR: CardDef = CardDef {
    name: "Test Proliferator",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::activated(Cost::NONE).effect(&Effect::Proliferate)],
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
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// A creature that is also a planeswalker, so it can hold +1/+1 and loyalty counters.
static HYBRID: CardDef = CardDef {
    name: "Test Creature Planeswalker",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::CREATURE.union(Types::PLANESWALKER),
        power: Some(2),
        toughness: Some(2),
        loyalty: Some(3),
        ..Face::EMPTY
    }],
    tokens: &[],
};

/// Hardened Scales' replacement: "If one or more +1/+1 counters would be put on a creature you
/// control, that many plus one +1/+1 counters are put on it instead."
static SCALES: CardDef = CardDef {
    name: "Test Scales",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::replacing(&Replacement::counters_put(
            &creature_you_control(),
            Some(CounterKind::PlusOne),
            false,
            Rewrite::Plus(1),
        ))],
        ..Face::EMPTY
    }],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &PROLIFERATOR, &BEAR, &HYBRID, &SCALES]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Proliferator"),
    (4, "Test Bear"),
    (2, "Test Creature Planeswalker"),
    (2, "Test Scales"),
];

fn game() -> (Game, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let proliferator = g.give(g.me, PROLIFERATOR.name, Zone::Battlefield);
    (g, proliferator)
}

fn counters(g: &mut Game, slot: Slot, kind: CounterKind, n: u8) {
    g.s.board().set_counters(slot, kind, n).unwrap();
}

/// Activates the proliferate and passes until it resolves, at its first question if it asks.
fn proliferate(g: &mut Game, proliferator: Slot) {
    g.pick(Opt::Activate {
        slot: proliferator,
        ability: ObjectAbility::own(0),
    });
    g.pass_both();
}

/// The options of the open proliferate question.
fn offered(g: &mut Game) -> Vec<Opt> {
    let d = g.current();
    assert_eq!(d.kind, DecisionKind::ChooseUpTo, "{d:?}");
    assert_eq!(d.prompt.purpose, Purpose::Proliferate);
    (0..d.len())
        .filter_map(|i| d.candidates.option(crate::facade::Choice(i as u16)))
        .collect()
}

#[test]
fn nothing_with_a_counter_asks_nothing() {
    let (mut g, proliferator) = game();
    g.give(g.me, BEAR.name, Zone::Battlefield);
    proliferate(&mut g, proliferator);
    assert_eq!(g.current().kind, DecisionKind::Priority);
    assert!(g.s.stack().is_empty());
}

#[test]
fn choosing_nothing_gives_nothing() {
    let (mut g, proliferator) = game();
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    counters(&mut g, bear, CounterKind::PlusOne, 1);
    g.s.add_player_counters(g.them, CounterKind::Poison, 2)
        .unwrap();
    proliferate(&mut g, proliferator);
    assert_eq!(
        offered(&mut g),
        [Opt::Done, Opt::Player(g.them), Opt::Object(bear)]
    );
    g.pick(Opt::Done);
    assert_eq!(g.s.counters_of(bear, CounterKind::PlusOne), 1);
    assert_eq!(g.s.player_counters_of(g.them, CounterKind::Poison), 2);
}

#[test]
fn an_opponent_with_poison_and_you_with_energy_each_get_one_more() {
    let (mut g, proliferator) = game();
    g.s.add_player_counters(g.them, CounterKind::Poison, 2)
        .unwrap();
    g.s.add_player_counters(g.me, CounterKind::Energy, 1)
        .unwrap();
    proliferate(&mut g, proliferator);
    let mut players = [Opt::Player(g.me), Opt::Player(g.them)];
    players.sort_by_key(|opt| match opt {
        Opt::Player(p) => p.get(),
        _ => unreachable!(),
    });
    assert_eq!(offered(&mut g), [Opt::Done, players[0], players[1]]);
    g.pick(Opt::Player(g.them));
    // The pick leaves the list.
    assert_eq!(offered(&mut g), [Opt::Done, Opt::Player(g.me)]);
    g.pick(Opt::Player(g.me));
    assert_eq!(g.s.player_counters_of(g.them, CounterKind::Poison), 3);
    assert_eq!(g.s.player_counters_of(g.me, CounterKind::Energy), 2);
}

#[test]
fn a_permanent_gets_one_more_of_each_kind_it_has() {
    let (mut g, proliferator) = game();
    let hybrid = g.give(g.me, HYBRID.name, Zone::Battlefield);
    counters(&mut g, hybrid, CounterKind::PlusOne, 1);
    let loyalty = g.s.counters_of(hybrid, CounterKind::Loyalty);
    proliferate(&mut g, proliferator);
    g.pick(Opt::Object(hybrid));
    assert_eq!(g.s.counters_of(hybrid, CounterKind::PlusOne), 2);
    assert_eq!(g.s.counters_of(hybrid, CounterKind::Loyalty), loyalty + 1);
}

#[test]
fn a_permanent_without_counters_and_a_card_in_exile_are_not_offered() {
    let (mut g, proliferator) = game();
    let bare = g.give(g.me, BEAR.name, Zone::Battlefield);
    let marked = g.give(g.them, BEAR.name, Zone::Battlefield);
    counters(&mut g, marked, CounterKind::MinusOne, 1);
    let exiled = g.give(g.them, BEAR.name, Zone::Exile);
    proliferate(&mut g, proliferator);
    let offered = offered(&mut g);
    assert_eq!(offered, [Opt::Done, Opt::Object(marked)]);
    assert!(!offered.contains(&Opt::Object(bare)));
    assert!(!offered.contains(&Opt::Object(exiled)));
}

#[test]
fn a_counter_replacement_applies_to_what_proliferate_puts() {
    let (mut g, proliferator) = game();
    g.give(g.me, SCALES.name, Zone::Battlefield);
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    counters(&mut g, bear, CounterKind::PlusOne, 1);
    proliferate(&mut g, proliferator);
    g.pick(Opt::Object(bear));
    assert_eq!(g.s.counters_of(bear, CounterKind::PlusOne), 3);
}

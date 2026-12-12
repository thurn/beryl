//! Abilities that trigger on counters put on a permanent ("whenever one or more +1/+1
//! counters are put on this creature", "whenever a +1/+1 counter is put on"), and adapt, each
//! shown with test cards.
//!
//! Each listener gains a different amount of life each time it triggers, so a life total shows
//! which abilities triggered and how many times.

use vellum_card::effect::build::{gain_life, you};
use vellum_card::{CounterKind, Replacement};

use super::LAND;
use super::cast::{Game, cast};
use super::events::resolve_all;
use crate::facade::card::{
    Ability, Amount, CardDef, Cost, Effect, Face, Objects, Subject, Trigger, Types,
};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Decklist, Profile};

const CREATURE: Filter = Filter::Types(Types::CREATURE);

/// A creature card of the test pool, with its abilities.
macro_rules! creature {
    ($name:expr, $abilities:expr $(,)?) => {
        vellum_card::definition::card(
            $name,
            &[Face {
                types: Types::CREATURE,
                power: Some(2),
                toughness: Some(2),
                abilities: $abilities,
                ..Face::EMPTY
            }],
        )
    };
}

/// "{0}: Adapt 2. Whenever one or more +1/+1 counters are put on this creature, you gain 10
/// life."
static ADAPTER: CardDef = creature!(
    "Test Adapter",
    &[
        Ability::activated(Cost::NONE).effect(&Effect::Adapt(2)),
        Ability::triggered(
            &const { Trigger::counters_put(Some(CounterKind::PlusOne), Subject::This).batched() }
        )
        .effect(&gain_life(you(), 10)),
    ],
);
/// "Whenever a +1/+1 counter is put on this creature, you gain 1 life."
static TALLY: CardDef = creature!(
    "Test Tally",
    &[Ability::triggered(
        &const { Trigger::counters_put(Some(CounterKind::PlusOne), Subject::This) }
    )
    .effect(&gain_life(you(), 1))],
);
/// "This creature enters with two +1/+1 counters on it. Whenever one or more +1/+1 counters
/// are put on this creature, you gain 200 life."
static GROWN: CardDef = creature!(
    "Test Grown",
    &[
        Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::PlusOne,
            &Amount::Fixed(2),
        )),
        Ability::triggered(
            &const { Trigger::counters_put(Some(CounterKind::PlusOne), Subject::This).batched() }
        )
        .effect(&gain_life(you(), 200)),
    ],
);
/// "Whenever one or more counters are put on a creature, you gain 100 life."
static WATCHER: CardDef = vellum_card::definition::card(
    "Test Watcher",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::triggered(
            &const { Trigger::counters_put(None, Subject::A(CREATURE)).batched() },
        )
        .effect(&gain_life(you(), 100))])],
);
/// "Whenever one or more counters are put on a creature, you gain 50 life. This ability
/// triggers only once each turn."
static ONCE_WATCHER: CardDef = vellum_card::definition::card(
    "Test Once Watcher",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::triggered(
            &const { Trigger::counters_put(None, Subject::A(CREATURE)).batched() },
        )
        .effect(&gain_life(you(), 50))
        .triggers_once_each_turn()])],
);
/// "Put a +1/+1 counter on each creature."
static GROWTH: CardDef = vellum_card::definition::card(
    "Test Growth",
    &[Face {
        has_mana_cost: true,
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&Effect::AddCounters {
            objects: Objects::All {
                zone: vellum_card::Zone::Battlefield,
                filter: CREATURE,
            },
            kind: CounterKind::PlusOne,
            count: Amount::Fixed(1),
        })],
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &ADAPTER,
    &TALLY,
    &GROWN,
    &WATCHER,
    &ONCE_WATCHER,
    &GROWTH,
]);

const DECK: &Decklist = &[
    (20, LAND.name),
    (2, ADAPTER.name),
    (2, TALLY.name),
    (1, GROWN.name),
    (1, WATCHER.name),
    (1, ONCE_WATCHER.name),
    (2, GROWTH.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Puts a card of the starting player's onto the battlefield, with the layers current.
fn mine(g: &mut Game, name: &str) -> Slot {
    let slot = g.give(g.me, name, Zone::Battlefield);
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    slot
}

/// The starting player's life gained so far.
fn gained(g: &Game) -> i64 {
    i64::from(g.s.player(g.me).life()) - 20
}

/// Puts `n` counters of `kind` on the permanent in `slot` by an effect, then resolves every
/// trigger.
fn put(g: &mut Game, slot: Slot, kind: CounterKind, n: u8) {
    let permanent = g.s.permanent_at(slot).expect("a permanent");
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    crate::facade::zones::counters::add(&mut game, permanent, kind, n, true).unwrap();
    resolve_all(&g.t, &mut g.s, &mut g.x);
}

/// The permanent in `slot` adapts `n`, then every trigger resolves.
fn adapt(g: &mut Game, slot: Slot, n: u8) -> bool {
    let permanent = g.s.permanent_at(slot).expect("a permanent");
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    let adapted = crate::facade::actions::adapt::adapt(&mut game, permanent, n).unwrap();
    resolve_all(&g.t, &mut g.s, &mut g.x);
    adapted
}

fn plus_ones(g: &Game, slot: Slot) -> u8 {
    vellum_kernel::UnsignedNumber::to_u8_saturating(g.s.counters_of(slot, CounterKind::PlusOne))
}

#[test]
fn adapt_with_no_counters_puts_n_and_triggers_once() {
    let mut g = game();
    let adapter = mine(&mut g, ADAPTER.name);
    assert!(adapt(&mut g, adapter, 2));
    assert_eq!(plus_ones(&g, adapter), 2);
    assert_eq!(gained(&g), 10);
}

#[test]
fn adapt_with_a_counter_does_nothing_and_triggers_nothing() {
    let mut g = game();
    let adapter = mine(&mut g, ADAPTER.name);
    put(&mut g, adapter, CounterKind::PlusOne, 1);
    assert_eq!(gained(&g), 10);
    assert!(!adapt(&mut g, adapter, 2));
    assert_eq!(plus_ones(&g, adapter), 1);
    assert_eq!(gained(&g), 10, "nothing more triggered");
}

#[test]
fn adapt_works_again_once_its_counters_are_removed() {
    let mut g = game();
    let adapter = mine(&mut g, ADAPTER.name);
    assert!(adapt(&mut g, adapter, 2));
    let permanent = g.s.permanent_at(adapter).unwrap();
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    crate::facade::zones::counters::remove(&mut game, permanent, CounterKind::PlusOne, 2).unwrap();
    assert_eq!(plus_ones(&g, adapter), 0);
    assert!(adapt(&mut g, adapter, 2));
    assert_eq!(plus_ones(&g, adapter), 2);
    assert_eq!(gained(&g), 20);
}

#[test]
fn one_or_more_triggers_once_for_three_counters_and_a_counter_three_times() {
    let mut g = game();
    let adapter = mine(&mut g, ADAPTER.name);
    let tally = mine(&mut g, TALLY.name);
    put(&mut g, adapter, CounterKind::PlusOne, 3);
    assert_eq!(gained(&g), 10, "once for one placement of three counters");
    put(&mut g, tally, CounterKind::PlusOne, 3);
    assert_eq!(gained(&g), 10 + 3, "once for each of the three counters");
}

#[test]
fn minus_one_counters_do_not_trigger_a_plus_one_ability() {
    let mut g = game();
    let adapter = mine(&mut g, ADAPTER.name);
    mine(&mut g, WATCHER.name);
    put(&mut g, adapter, CounterKind::MinusOne, 1);
    assert_eq!(gained(&g), 100, "only the ability on any kind of counter");
}

#[test]
fn counters_a_permanent_enters_with_are_put_on_it() {
    // CR 122.6: "an object that's given counters as it enters the battlefield."
    let mut g = game();
    mine(&mut g, WATCHER.name);
    let grown = g.give(g.me, GROWN.name, Zone::Hand);
    crate::facade::replacement::event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        grown,
        Zone::Battlefield,
        crate::facade::replacement::event::Reason::Effect,
    )
    .unwrap();
    assert_eq!(plus_ones(&g, grown), 2);
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(gained(&g), 200 + 100);
}

#[test]
fn one_instruction_putting_counters_on_several_creatures_triggers_one_or_more_once() {
    let mut g = game();
    mine(&mut g, WATCHER.name);
    mine(&mut g, ADAPTER.name);
    mine(&mut g, TALLY.name);
    mine(&mut g, TALLY.name);
    let growth = g.give(g.me, GROWTH.name, Zone::Hand);
    g.main(g.me);
    g.pick(cast(growth));
    g.pass_both();
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(
        gained(&g),
        100 + 10 + 1 + 1,
        "the watcher once for all three creatures, each creature's own once"
    );
}

#[test]
fn a_one_or_more_ability_on_several_creatures_triggers_only_once_each_turn() {
    let mut g = game();
    mine(&mut g, ONCE_WATCHER.name);
    mine(&mut g, TALLY.name);
    mine(&mut g, TALLY.name);
    for _ in 0..2 {
        let growth = g.give(g.me, GROWTH.name, Zone::Hand);
        g.main(g.me);
        g.pick(cast(growth));
        // Pass only while something waits, so the turn stays in the main phase.
        while !g.s.stack().is_empty() || !g.s.triggers().is_empty() {
            g.decide();
            g.choose(crate::facade::Choice(0));
        }
    }
    assert_eq!(
        gained(&g),
        50 + 2 * (1 + 1),
        "the watcher only for the first spell, each creature's own both times"
    );
}

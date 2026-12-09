//! "When the last [kind] counter is removed from this", in any zone: shown with a
//! vanishing-shaped permanent, a suspend-shaped card in exile and a planeswalker whose loyalty
//! cost removes its last loyalty counter.

use vellum_card::effect::build::{gain_life, you};

use super::LAND;
use super::cast::Game;
use super::events::resolve_all;
use crate::facade::card::{Ability, CardDef, Face, ObjectAbility, Trigger, Types};
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{self, Reason};
use crate::facade::state::{CounterKind, Zone};
use crate::facade::{CardTable, Decklist, Opt, Profile};
use vellum_card::ZoneSet;

/// "When the last time counter is removed from this permanent, you gain 1 life."
static FADER: CardDef = vellum_card::definition::card(
    "Test Fader",
    &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::triggered(
            &const { Trigger::last_counter_removed(CounterKind::Time) },
        )
        .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
/// "When the last time counter is removed from this card, if it's in exile, you gain 1 life":
/// suspend's last trigger, working only in exile.
static SUSPENDED: CardDef = vellum_card::definition::card(
    "Test Suspended",
    &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::triggered(
            &const { Trigger::last_counter_removed(CounterKind::Time) },
        )
        .in_zones(ZoneSet::of(Zone::Exile))
        .effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
/// "−1: You gain 1 life." and "When the last loyalty counter is removed from this
/// planeswalker, you gain 2 life."
static WALKER: CardDef = vellum_card::definition::card(
    "Test Walker",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::PLANESWALKER)
        .loyalty(1)
        .abilities(&[
            Ability::loyalty(-1).effect(&gain_life(you(), 1)),
            Ability::triggered(&const { Trigger::last_counter_removed(CounterKind::Loyalty) })
                .effect(&gain_life(you(), 2)),
        ])],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &FADER, &SUSPENDED, &WALKER]);

const DECK: &Decklist = &[
    (30, LAND.name),
    (2, FADER.name),
    (2, SUSPENDED.name),
    (2, WALKER.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Gives the object in `slot`, in any zone, `n` counters of `kind`, matching no trigger.
fn hold(g: &mut Game, slot: Slot, kind: CounterKind, n: u8) {
    let object = g.s.current(g.s.object_ref(slot)).unwrap();
    let _added = g.s.add_counters(object, kind, n, false).unwrap();
}

/// Removes `n` counters of `kind` from the object in `slot`, as the event of it.
fn remove(g: &mut Game, slot: Slot, kind: CounterKind, n: u8) {
    let object = g.s.current(g.s.object_ref(slot)).unwrap();
    let e = g.s.remove_counters(object, kind, n, false);
    event::settle(&mut g.s, &g.t, &mut g.x.events, e).unwrap();
}

#[test]
fn removing_the_last_two_counters_at_once_triggers_once() {
    let mut g = game();
    let fader = g.give(g.me, FADER.name, Zone::Battlefield);
    hold(&mut g, fader, CounterKind::Time, 2);
    remove(&mut g, fader, CounterKind::Time, 2);
    assert_eq!(g.s.triggers().len(), 1);
    assert_eq!(g.s.triggers()[0].of.source, Some(g.s.object_ref(fader)));
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(g.s.player(g.me).life(), 21);
}

#[test]
fn removing_one_of_two_counters_does_not_trigger() {
    let mut g = game();
    let fader = g.give(g.me, FADER.name, Zone::Battlefield);
    hold(&mut g, fader, CounterKind::Time, 2);
    remove(&mut g, fader, CounterKind::Time, 1);
    assert!(g.s.triggers().is_empty());
    remove(&mut g, fader, CounterKind::Time, 1);
    assert_eq!(g.s.triggers().len(), 1, "the second removal takes the last");
}

#[test]
fn removing_the_last_counter_of_another_kind_does_not_trigger() {
    let mut g = game();
    let fader = g.give(g.me, FADER.name, Zone::Battlefield);
    hold(&mut g, fader, CounterKind::Time, 1);
    hold(&mut g, fader, CounterKind::Charge, 1);
    remove(&mut g, fader, CounterKind::Charge, 1);
    assert!(g.s.triggers().is_empty());
}

/// CR 122.2: "Counters on an object are not retained if that object moves from one zone to
/// another." Nothing removes them, so nothing triggers.
#[test]
fn counters_lost_by_changing_zones_do_not_trigger() {
    let mut g = game();
    let fader = g.give(g.me, FADER.name, Zone::Battlefield);
    hold(&mut g, fader, CounterKind::Time, 1);
    event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        fader,
        Zone::Graveyard,
        Reason::Destroy,
    )
    .unwrap();
    assert!(g.s.triggers().is_empty());
}

#[test]
fn a_suspended_cards_last_counter_triggers_from_exile_only() {
    let mut g = game();
    let exiled = g.give(g.me, SUSPENDED.name, Zone::Exile);
    hold(&mut g, exiled, CounterKind::Time, 1);
    remove(&mut g, exiled, CounterKind::Time, 1);
    assert_eq!(g.s.triggers().len(), 1);
    assert_eq!(g.s.triggers()[0].of.source, Some(g.s.object_ref(exiled)));
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(g.s.player(g.me).life(), 21);

    let buried = g.give(g.me, SUSPENDED.name, Zone::Graveyard);
    hold(&mut g, buried, CounterKind::Time, 1);
    remove(&mut g, buried, CounterKind::Time, 1);
    assert!(g.s.triggers().is_empty(), "its ability works only in exile");
}

#[test]
fn a_loyalty_cost_that_removes_the_last_loyalty_counter_triggers() {
    let mut g = game();
    let walker = g.give(g.me, WALKER.name, Zone::Battlefield);
    assert_eq!(g.s.counters_of(walker, CounterKind::Loyalty), 1);
    g.pick(Opt::Activate {
        slot: walker,
        ability: ObjectAbility::own(0),
    });
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(
        g.s.player(g.me).life(),
        23,
        "the loyalty ability and the trigger"
    );
    assert_eq!(g.s.object(walker).zone(), Zone::Graveyard, "see CR 704.5i");
}

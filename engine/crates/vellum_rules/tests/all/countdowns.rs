//! Fading and vanishing, which put counters on a permanent as it enters and remove one in each
//! of its controller's upkeeps, and "When this creature enters or leaves the battlefield",
//! written as two triggered abilities with one effect.

use vellum_card::ManaCost;
use vellum_card::effect::build::{gain_life, you};
use vellum_card::prelude::{when_enters, when_leaves};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::card::{Ability, CardDef, Effect, Face, Types};
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{self, Reason};
use crate::facade::state::{CounterKind, Zone};
use crate::facade::{CardTable, Choice, Decklist, Profile};
use vellum_card::TurnStep;

/// {1}: a 1/1 with "Fading 2".
static FADER: CardDef = vellum_card::definition::card(
    "Test Fader",
    &[Face {
        types: Types::CREATURE,
        has_mana_cost: true,
        cost: ManaCost::generic(1),
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::fading(2), Ability::fading_upkeep()],
        ..Face::EMPTY
    }],
);

/// {1}: a 1/1 with "Vanishing 2".
static VANISHER: CardDef = vellum_card::definition::card(
    "Test Vanisher",
    &[Face {
        types: Types::CREATURE,
        has_mana_cost: true,
        cost: ManaCost::generic(1),
        power: Some(1),
        toughness: Some(1),
        abilities: &[
            Ability::vanishing(2),
            Ability::vanishing_upkeep(),
            Ability::vanishing_sacrifice(),
        ],
        ..Face::EMPTY
    }],
);

static GAIN: Effect = gain_life(you(), 1);

/// {1}: a 1/1 with "When this creature enters or leaves the battlefield, you gain 1 life."
static TWO_WAY: CardDef = vellum_card::definition::card(
    "Test Two Way",
    &[Face {
        types: Types::CREATURE,
        has_mana_cost: true,
        cost: ManaCost::generic(1),
        power: Some(1),
        toughness: Some(1),
        abilities: &[when_enters(&GAIN), when_leaves(&GAIN).in_paragraph_before()],
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &FADER, &VANISHER, &TWO_WAY]);

const DECK: &Decklist = &[
    (40, LAND.name),
    (2, FADER.name),
    (2, VANISHER.name),
    (2, TWO_WAY.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Casts the starting player's `card` with a land and resolves it and what it triggers.
fn cast_resolved(g: &mut Game, card: &CardDef) -> Slot {
    g.give(g.me, LAND.name, Zone::Battlefield);
    let slot = g.give(g.me, card.name, Zone::Hand);
    g.pick(cast(slot));
    settle(g);
    slot
}

/// Plays on, answering every decision with its first answer (a pass, no attackers), until the
/// starting player's next precombat main phase, after their upkeep.
pub(super) fn next_turn(g: &mut Game) {
    let turn = g.s.turn().number();
    loop {
        let _ = g.decide();
        let now = g.s.turn();
        if now.number() > turn
            && now.active() == g.me
            && now.step() == TurnStep::PrecombatMain
            && g.s.stack().is_empty()
            && g.s.triggers().is_empty()
        {
            return;
        }
        g.choose(Choice(0));
    }
}

/// Passes priority until the stack and the waiting triggers are empty, answering every other
/// decision with its first answer, without letting a silent pass end the step.
pub(super) fn settle(g: &mut Game) {
    while !g.s.stack().is_empty() || !g.s.triggers().is_empty() {
        let _ = g.current();
        g.choose(Choice(0));
    }
}

fn counters(g: &Game, slot: Slot, kind: CounterKind) -> u8 {
    g.s.counters_of(slot, kind)
}

fn on_battlefield(g: &Game, slot: Slot) -> bool {
    g.s.object(slot).zone() == Zone::Battlefield
}

/// Puts `n` counters of `kind` on the permanent in `slot`, as an effect would, matching no
/// trigger.
fn put(g: &mut Game, slot: Slot, kind: CounterKind, n: u8) {
    let object = g.s.current(g.s.object_ref(slot)).unwrap();
    let _added = g.s.add_counters(object, kind, n, false).unwrap();
}

/// Removes `n` counters of `kind` from the permanent in `slot`, as the event of it.
fn remove(g: &mut Game, slot: Slot, kind: CounterKind, n: u8) {
    let object = g.s.current(g.s.object_ref(slot)).unwrap();
    let e = g.s.remove_counters(object, kind, n, false);
    event::settle(&mut g.s, &g.t, &mut g.x.events, e).unwrap();
}

#[test]
fn fading_enters_with_its_counters_and_removes_one_each_upkeep_then_sacrifices() {
    let mut g = game();
    let fader = cast_resolved(&mut g, &FADER);
    assert_eq!(counters(&g, fader, CounterKind::Fade), 2);
    next_turn(&mut g);
    assert_eq!(counters(&g, fader, CounterKind::Fade), 1);
    next_turn(&mut g);
    assert_eq!(counters(&g, fader, CounterKind::Fade), 0);
    assert!(
        on_battlefield(&g, fader),
        "fading sacrifices only when it can't remove one"
    );
    next_turn(&mut g);
    assert_eq!(g.s.object(fader).zone(), Zone::Graveyard);
}

#[test]
fn a_fade_counter_put_on_by_another_effect_lasts_another_upkeep() {
    let mut g = game();
    let fader = cast_resolved(&mut g, &FADER);
    put(&mut g, fader, CounterKind::Fade, 1);
    for left in [2, 1, 0] {
        next_turn(&mut g);
        assert_eq!(counters(&g, fader, CounterKind::Fade), left);
        assert!(on_battlefield(&g, fader));
    }
    next_turn(&mut g);
    assert_eq!(g.s.object(fader).zone(), Zone::Graveyard);
}

#[test]
fn vanishing_sacrifices_in_the_upkeep_that_removes_the_last_counter() {
    let mut g = game();
    let vanisher = cast_resolved(&mut g, &VANISHER);
    assert_eq!(counters(&g, vanisher, CounterKind::Time), 2);
    next_turn(&mut g);
    assert_eq!(counters(&g, vanisher, CounterKind::Time), 1);
    assert!(on_battlefield(&g, vanisher));
    next_turn(&mut g);
    assert_eq!(g.s.object(vanisher).zone(), Zone::Graveyard);
}

#[test]
fn a_time_counter_put_on_by_another_effect_extends_vanishing() {
    let mut g = game();
    let vanisher = cast_resolved(&mut g, &VANISHER);
    put(&mut g, vanisher, CounterKind::Time, 1);
    next_turn(&mut g);
    next_turn(&mut g);
    assert_eq!(counters(&g, vanisher, CounterKind::Time), 1);
    assert!(on_battlefield(&g, vanisher));
    next_turn(&mut g);
    assert_eq!(g.s.object(vanisher).zone(), Zone::Graveyard);
}

/// "When the last time counter is removed from this permanent, sacrifice it" (CR 702.63a)
/// triggers whatever removes the last counter, at once and not at the next upkeep.
#[test]
fn another_effect_removing_the_last_time_counter_sacrifices_it_at_once() {
    let mut g = game();
    let vanisher = cast_resolved(&mut g, &VANISHER);
    remove(&mut g, vanisher, CounterKind::Time, 2);
    settle(&mut g);
    assert_eq!(g.s.object(vanisher).zone(), Zone::Graveyard);
}

/// A vanishing permanent with no time counter is not sacrificed by its upkeep: the upkeep
/// trigger's "if this permanent has a time counter on it" fails. A time counter put on it later
/// triggers nothing until an upkeep removes it, which is the last one.
#[test]
fn a_time_counter_put_on_after_none_was_left_waits_for_the_next_upkeep() {
    let mut g = game();
    let vanisher = g.give(g.me, VANISHER.name, Zone::Battlefield);
    next_turn(&mut g);
    assert!(
        on_battlefield(&g, vanisher),
        "nothing triggers with no time counter"
    );
    put(&mut g, vanisher, CounterKind::Time, 1);
    settle(&mut g);
    assert!(on_battlefield(&g, vanisher));
    next_turn(&mut g);
    assert_eq!(g.s.object(vanisher).zone(), Zone::Graveyard);
}

#[test]
fn enters_or_leaves_triggers_once_as_it_enters_and_once_as_it_leaves() {
    let mut g = game();
    let life = |g: &Game| vellum_kernel::Number::to_i64(g.s.player(g.me).life());
    let before = life(&g);
    let two_way = cast_resolved(&mut g, &TWO_WAY);
    assert_eq!(life(&g), before + 1, "the enters trigger alone");
    event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        two_way,
        Zone::Graveyard,
        Reason::Destroy,
    )
    .unwrap();
    settle(&mut g);
    assert_eq!(life(&g), before + 2, "the leaves trigger");
}

//! A triggered ability that a permanent grants every creature and that triggers at the
//! beginning of an upkeep, as The Tabernacle at Pendrell Vale grants: "All creatures have 'At
//! the beginning of your upkeep, destroy this creature unless you pay {1}.'" Each creature has
//! the ability, so each triggers for its own controller at that player's upkeep. A seat whose
//! profile passes on identical triggers (`Profile::passes_identical_triggers`) puts the run of
//! them on the stack without being asked their order and passes between them unasked; every
//! other seat is asked the order.

use vellum_card::prelude::{
    Ability, CardDef, Effect, Face, LayerSpec, ManaCost, Modification, Objects, Players, Purpose,
    Trigger, TurnStep, Types, card, destroy, this, unless_pays, you,
};

use super::LAND;
use super::cast::Game;
use crate::facade::decision::{DecisionKind, Opt};
use crate::facade::filter::Filter;
use crate::facade::ids::{Seat, Slot};
use crate::facade::replacement::event::Sink;
use crate::facade::state::{StackItem, Zone};
use crate::facade::zone::Place;
use crate::facade::{CardTable, Choice, Decklist, Profile};
use vellum_kernel::PlayerSet;

/// "Destroy this creature."
static DESTROY_THIS: Effect = destroy(this());

/// "At the beginning of your upkeep, destroy this creature unless you pay {1}."
static UPKEEP: [Ability; 1] = [
    Ability::triggered(&Trigger::step(TurnStep::Upkeep, Players::You)).effect(&unless_pays(
        &DESTROY_THIS,
        you(),
        ManaCost::generic(1),
    )),
];

/// "All creatures have [the grant above]."
static VALE: CardDef = card(
    "Test Vale",
    &[Face {
        types: Types::LAND,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::Types(Types::CREATURE),
            },
            condition: None,
            modifications: &[Modification::grant(0)],
        })],
        grants: &UPKEEP,
        ..Face::EMPTY
    }],
);

/// Six vanilla creatures, each different from the others, so no two of their triggers are
/// interchangeable as triggers of twin sources are.
macro_rules! creature {
    ($name:ident, $text:literal, $power:literal) => {
        static $name: CardDef = card(
            $text,
            &[Face {
                types: Types::CREATURE,
                power: Some($power),
                toughness: Some(1),
                has_mana_cost: true,
                ..Face::EMPTY
            }],
        );
    };
}

creature!(ONE, "Test Vale One", 1);
creature!(TWO, "Test Vale Two", 2);
creature!(THREE, "Test Vale Three", 3);
creature!(FOUR, "Test Vale Four", 4);
creature!(FIVE, "Test Vale Five", 5);
creature!(SIX, "Test Vale Six", 6);

const NAMES: [&str; 6] = [
    "Test Vale One",
    "Test Vale Two",
    "Test Vale Three",
    "Test Vale Four",
    "Test Vale Five",
    "Test Vale Six",
];

static CARDS: CardTable = CardTable::new(&[&LAND, &VALE, &ONE, &TWO, &THREE, &FOUR, &FIVE, &SIX]);

const DECK: &Decklist = &[
    (30, "Test Land"),
    (1, "Test Vale"),
    (1, "Test Vale One"),
    (1, "Test Vale Two"),
    (1, "Test Vale Three"),
    (1, "Test Vale Four"),
    (1, "Test Vale Five"),
    (1, "Test Vale Six"),
];

/// What one player's upkeep asked and put on the stack.
#[derive(Debug, Default)]
struct Upkeep {
    /// The order questions, by the number of triggers each offered.
    orders: Vec<usize>,
    /// The priority decisions each seat was asked while the stack held something.
    priorities: [usize; 2],
    /// The questions whether to pay {1}.
    payments: usize,
    /// The players asked them, in order.
    payers: Vec<Seat>,
    /// The sources and controllers of the triggered abilities the stack held.
    triggered: Vec<(Slot, Seat)>,
}

/// Plays until `active`'s next upkeep has ended, answering each question whether to pay with
/// `pay`, and every other decision with its first answer (a pass, the first trigger, no
/// attackers), and calling
/// `on_stack` once, at the first priority decision of that upkeep with something on the stack.
fn upkeep(g: &mut Game, active: Seat, pay: bool, mut on_stack: impl FnMut(&mut Game)) -> Upkeep {
    let turn = g.s.turn().number();
    let mut seen = Upkeep::default();
    let mut called = false;
    loop {
        let d = g.decide();
        let (now, step) = (g.s.turn(), g.s.turn().step());
        if now.number() > turn && now.active() == active && step > TurnStep::Upkeep {
            return seen;
        }
        let ours = now.number() > turn && now.active() == active && step == TurnStep::Upkeep;
        if ours {
            for entry in g.s.stack() {
                if let StackItem::Triggered { of, .. } = &entry.item {
                    let source = (of.source.unwrap().slot, of.controller.seat());
                    if !seen.triggered.contains(&source) {
                        seen.triggered.push(source);
                    }
                }
            }
        }
        let c = match d.kind {
            DecisionKind::TriggerOrder => {
                if ours {
                    seen.orders.push(d.len());
                }
                Choice(0)
            }
            DecisionKind::YesNo => {
                assert_eq!(d.prompt.purpose, Purpose::UnlessPays, "{d:?}");
                if ours {
                    seen.payments += 1;
                    seen.payers.push(d.player);
                }
                let opt = if pay { Opt::Yes } else { Opt::No };
                super::cast::index_of(&d, opt).unwrap()
            }
            DecisionKind::Priority => {
                if ours && !g.s.stack().is_empty() {
                    seen.priorities[d.player.index()] += 1;
                    if !called {
                        called = true;
                        on_stack(g);
                    }
                }
                Choice(0)
            }
            // Declaring no attackers and no blockers.
            _ => Choice(0),
        };
        g.choose(c);
    }
}

/// A game in the starting player's first main phase with the opponent's Test Vale and one
/// creature and one land of theirs, and the starting player's first `mine` creatures and
/// `lands` lands. The starting player is under full control, asked every priority, and passes
/// on identical triggers if `passes`.
fn game(passes: bool, mine: usize, lands: usize) -> (Game, Vec<Slot>, Slot, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::SMART);
    let (me, them) = (g.me, g.them);
    g.s.set_profile(Profile {
        full_control: Some(me),
        passes_identical_triggers: if passes {
            PlayerSet::EVERYONE
        } else {
            PlayerSet::NOBODY
        },
        ..Profile::SMART
    });
    let vale = g.give(them, "Test Vale", Zone::Battlefield);
    let creatures = NAMES[..mine]
        .iter()
        .map(|name| g.give(me, name, Zone::Battlefield))
        .collect();
    for _ in 0..lands {
        g.give(me, "Test Land", Zone::Battlefield);
    }
    let theirs = g.give(them, "Test Vale Six", Zone::Battlefield);
    g.give(them, "Test Land", Zone::Battlefield);
    (g, creatures, theirs, vale)
}

fn zone(g: &Game, slot: Slot) -> Zone {
    g.s.object(slot).zone()
}

#[test]
fn each_creature_triggers_for_its_controller_at_their_own_upkeep_only() {
    let (mut g, mine, theirs, _) = game(false, 2, 2);
    let (me, them) = (g.me, g.them);

    let seen = upkeep(&mut g, them, true, |_| {});
    assert_eq!(seen.payers, vec![them], "{seen:?}");
    assert_eq!(zone(&g, theirs), Zone::Battlefield);

    let seen = upkeep(&mut g, me, true, |_| {});
    let mut triggered = seen.triggered.clone();
    triggered.sort_unstable();
    let mut expected: Vec<_> = mine.iter().map(|&slot| (slot, me)).collect();
    expected.sort_unstable();
    assert_eq!(triggered, expected, "{seen:?}");
    assert_eq!(seen.payers, vec![me, me]);
    assert!(mine.iter().all(|&slot| zone(&g, slot) == Zone::Battlefield));
}

#[test]
fn a_creature_paid_for_stays_and_one_not_paid_for_is_destroyed() {
    let (mut g, mine, _, _) = game(false, 1, 1);
    let me = g.me;
    upkeep(&mut g, me, true, |_| {});
    assert_eq!(zone(&g, mine[0]), Zone::Battlefield);
    upkeep(&mut g, me, false, |_| {});
    assert_eq!(zone(&g, mine[0]), Zone::Graveyard);
}

#[test]
fn a_creature_whose_controller_cant_pay_is_destroyed_unasked() {
    let (mut g, mine, _, _) = game(false, 1, 0);
    let me = g.me;
    let seen = upkeep(&mut g, me, true, |_| {});
    assert_eq!(seen.payments, 0);
    assert_eq!(zone(&g, mine[0]), Zone::Graveyard);
}

#[test]
fn the_triggers_resolve_after_the_granting_permanent_leaves() {
    let (mut g, mine, _, vale) = game(false, 2, 0);
    let me = g.me;
    let seen = upkeep(&mut g, me, true, |g| {
        g.s.move_object(&mut Sink::off(), vale, Zone::Graveyard, Place::Top)
            .unwrap();
    });
    assert_eq!(zone(&g, vale), Zone::Graveyard);
    assert_eq!(seen.triggered.len(), 2);
    assert!(mine.iter().all(|&slot| zone(&g, slot) == Zone::Graveyard));
}

#[test]
fn a_seat_that_passes_on_identical_triggers_is_asked_no_order_and_one_priority_for_six() {
    let (mut g, mine, _, _) = game(true, 6, 6);
    let me = g.me;
    let seen = upkeep(&mut g, me, true, |_| {});
    assert_eq!(seen.triggered.len(), 6);
    assert!(seen.orders.is_empty(), "{seen:?}");
    assert_eq!(seen.priorities[me.index()], 1, "{seen:?}");
    assert_eq!(seen.payments, 6);
    assert!(mine.iter().all(|&slot| zone(&g, slot) == Zone::Battlefield));
}

#[test]
fn a_seat_that_does_not_pass_on_them_is_asked_their_order_and_each_priority() {
    let (mut g, _, _, _) = game(false, 6, 6);
    let me = g.me;
    let seen = upkeep(&mut g, me, true, |_| {});
    assert_eq!(seen.orders, vec![6, 5, 4, 3, 2], "{seen:?}");
    assert_eq!(seen.priorities[me.index()], 6, "{seen:?}");
    assert_eq!(seen.payments, 6);
}

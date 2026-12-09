//! Delayed triggered abilities with a stated duration ([`Effect::GrantTrigger`]; CR 603.7b):
//! "A delayed triggered ability will trigger only once—the next time its trigger event
//! occurs—unless it has a stated duration, such as “this turn.”" A test-only sorcery says
//! "Until your next turn, whenever a creature attacks you or a planeswalker you control, it
//! gets -1/-0 until end of turn," as Tamiyo, Seasoned Scholar's +2 does.
//!
//! [`Effect::GrantTrigger`]: vellum_card::Effect::GrantTrigger

use vellum_card::effect::build::{grant_trigger, modify, that_card};
use vellum_card::{Duration, Modification};

use super::LAND;
use super::cast::{BEAR, Game, cast};
use crate::facade::card::{Ability, CardDef, Face, Subject, Trigger, TriggerEvent, Types};
use crate::facade::decision::Opt;
use crate::facade::ids::Slot;
use crate::facade::profile::Breakpoint;
use crate::facade::state::{DelayedTrigger, TurnStep, Zone};
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Profile};

/// "Until your next turn, whenever a creature attacks you or a planeswalker you control, it
/// gets -1/-0 until end of turn", for no mana.
static WATCH: CardDef = vellum_card::definition::card(
    "Test Watch",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[
            Ability::spell().effect(&grant_trigger(1)),
            Ability::triggered(
                &Trigger::of(
                    TriggerEvent::Attacks,
                    Subject::AttackingYouOrYourPlaneswalkers,
                )
                .until(Duration::UntilYourNextTurn),
            )
            .effect(&modify(
                that_card(),
                &[Modification::ModifyPt(-1, 0)],
                Duration::EndOfTurn,
            )),
        ])],
);

static WALKER: CardDef = vellum_card::definition::card(
    "Test Walker",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::PLANESWALKER)
        .loyalty(4)],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &BEAR, &WATCH, &WALKER]);
const DECK: &Decklist = &[
    (30, LAND.name),
    (6, BEAR.name),
    (2, WATCH.name),
    (2, WALKER.name),
];

/// A game in the starting player's precombat main phase after they cast `watches` Test
/// Watches and each resolved.
fn watched(watches: usize) -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for _ in 0..watches {
        let watch = g.give(g.me, WATCH.name, Zone::Hand);
        g.pick(cast(watch));
        while !g.s.stack().is_empty() {
            g.choose(Choice(0));
        }
    }
    assert_eq!(g.s.delayed().len(), watches);
    g
}

/// Passes, declares no attackers and plays nothing until the turn after this one begins.
fn to_next_turn(g: &mut Game) {
    let active = g.s.turn().active();
    while g.s.turn().active() == active {
        g.decide();
        g.choose(Choice(0));
    }
}

/// Passes until the active player declares attackers, then declares `attackers`, each
/// attacking `target` (a planeswalker) if one is given, or the player otherwise.
fn attack(g: &mut Game, attackers: &[Slot], target: Option<Slot>) {
    while g.decide().kind != DecisionKind::Attacker {
        g.choose(Choice(0));
    }
    // The game stops with priority in the declare attackers step, where the triggers wait,
    // rather than passing for players who could only pass.
    g.s.set_profile(Profile {
        breakpoint: Some(Breakpoint {
            turn: g.s.turn().number(),
            step: TurnStep::DeclareAttackers,
        }),
        ..Profile::EXACT
    });
    // Attackers are offered in the order of their slots, each after the one picked before.
    let mut attackers = attackers.to_vec();
    attackers.sort_unstable();
    for attacker in attackers {
        g.pick(Opt::attack(attacker));
        if g.decide().kind == DecisionKind::AttackTarget {
            g.pick(Opt::Defender(target));
        }
    }
    // With every creature declared, "Done" is the only answer left, which is given for them.
    if g.decide().kind == DecisionKind::Attacker {
        g.pick(Opt::Done);
    }
    assert_eq!(g.s.turn().step(), TurnStep::DeclareAttackers);
}

/// The objects of the triggered abilities waiting or on the stack.
fn triggered_on(g: &Game) -> Vec<Slot> {
    let waiting = g.s.triggers().iter().map(|trigger| trigger.info.object);
    let stacked =
        g.s.stack()
            .iter()
            .filter_map(|entry| entry.info().map(|i| i.object));
    waiting
        .chain(stacked)
        .map(|object| object.expect("each trigger is about its attacker").slot)
        .collect()
}

/// Resolves everything waiting and on the stack.
fn resolve_all(g: &mut Game) {
    while !g.s.stack().is_empty() || !g.s.triggers().is_empty() {
        g.decide();
        g.choose(Choice(0));
    }
}

#[test]
fn each_creature_that_attacks_triggers_it_once_about_itself() {
    let mut g = watched(1);
    let bears: Vec<Slot> = (0..3)
        .map(|_| g.give(g.them, BEAR.name, Zone::Battlefield))
        .collect();
    to_next_turn(&mut g);
    attack(&mut g, &bears, None);
    let mut on = triggered_on(&g);
    on.sort_unstable();
    let mut expected = bears.clone();
    expected.sort_unstable();
    assert_eq!(on, expected, "one trigger for each attacker");
    resolve_all(&mut g);
    for &bear in &bears {
        assert_eq!(g.s.power(&g.t, bear), 1, "each attacker gets -1/-0");
    }
    assert_eq!(
        g.s.delayed().len(),
        1,
        "it lasts until its controller's next turn"
    );
}

#[test]
fn a_creature_attacking_a_planeswalker_of_its_controller_triggers_it() {
    let mut g = watched(1);
    let walker = g.give(g.me, WALKER.name, Zone::Battlefield);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    to_next_turn(&mut g);
    attack(&mut g, &[bear], Some(walker));
    assert_eq!(g.s.object(bear).attacked_planeswalker(), Some(walker));
    assert_eq!(triggered_on(&g), vec![bear]);
    resolve_all(&mut g);
    assert_eq!(g.s.power(&g.t, bear), 1);
}

#[test]
fn it_ends_as_its_controllers_next_turn_begins() {
    let mut g = watched(1);
    to_next_turn(&mut g);
    assert_eq!(
        g.s.delayed().len(),
        1,
        "the opponent's turn is not its controller's"
    );
    to_next_turn(&mut g);
    assert_eq!(g.s.turn().active(), g.me);
    assert!(g.s.delayed().is_empty());
}

#[test]
fn two_such_abilities_both_trigger() {
    let mut g = watched(2);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    to_next_turn(&mut g);
    attack(&mut g, &[bear], None);
    assert_eq!(triggered_on(&g), vec![bear, bear]);
    resolve_all(&mut g);
    assert_eq!(g.s.power(&g.t, bear), 0);
    assert_eq!(g.s.delayed().len(), 2);
}

/// The duration lives in the card's trigger, so an entry of the delayed-trigger store holds
/// no expiry: its size is what it was before abilities with a duration waited there.
#[test]
fn an_entry_of_the_delayed_trigger_store_holds_no_expiry() {
    assert_eq!(size_of::<DelayedTrigger>(), DELAYED_TRIGGER_BYTES);
}

const DELAYED_TRIGGER_BYTES: usize = 16;

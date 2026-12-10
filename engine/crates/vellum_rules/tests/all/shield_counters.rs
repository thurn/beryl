//! Shield counters ([CR 122.1c]): "One or more shield counters on a permanent create a single
//! replacement effect and a single prevention effect that protect the permanent. These effects
//! are “If this permanent would be destroyed as the result of an effect, instead remove a
//! shield counter from it” and “If damage would be dealt to this permanent, prevent that damage
//! and remove a shield counter from it.”" Swooping Protector's rules-library scenario plays one
//! combat through a card; these cover the rulings no implemented card shows.
//!
//! [CR 122.1c]: https://yawgatog.com/resources/magic-rules/#R1221c

use vellum_card::effect::build::{destroy, target};
use vellum_card::prelude::{Governed, RuleChange, When, card};
use vellum_card::{Amount, Regeneration, Replacement, TargetKind, TargetSpec};

use super::LAND;
use super::cast::{Game, cast};
use super::events::{resolve_all, with_game};
use crate::facade::actions::destroy::{destroy as destroy_now, destroy_all};
use crate::facade::actions::sacrifice::sacrifice;
use crate::facade::card::{Ability, CardDef, Face, Keywords, Players, Types};
use crate::facade::continuous;
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::Recipient;
use crate::facade::state::{Continuous, CounterKind, Duration, LayerChange, Zone};
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile, TurnStep};

/// A 1/4 creature that "enters with a shield counter on it", so the game's table reads shield
/// counters. Tests put it onto the battlefield directly and set its counters themselves.
static PROTECTOR: CardDef = card(
    "Test Protector",
    &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(4),
        has_mana_cost: true,
        abilities: &[Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::Shield,
            &Amount::Fixed(1),
        ))],
        ..Face::EMPTY
    }],
);
static BEAR: CardDef = card(
    "Test Bear",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
static ASSASSIN: CardDef = card(
    "Test Assassin",
    &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        keywords: Keywords::DEATHTOUCH,
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
/// "Damage can't be prevented."
static UNPREVENTABLE: CardDef = card(
    "Test Unpreventable Damage",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::PreventDamage,
            when: When::Never,
        })])],
);
const ANY_CREATURE: &[TargetSpec] = &[TargetSpec::one(
    TargetKind::Permanent,
    Filter::Types(Types::CREATURE),
)];
/// A free instant: "Destroy target creature."
pub(super) static REMOVAL: CardDef = card(
    "Test Removal",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .targeting(ANY_CREATURE)
            .effect(&destroy(target()))])],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &PROTECTOR,
    &BEAR,
    &ASSASSIN,
    &UNPREVENTABLE,
    &REMOVAL,
]);
const DECK: &Decklist = &[
    (20, LAND.name),
    (2, PROTECTOR.name),
    (4, BEAR.name),
    (1, ASSASSIN.name),
    (1, UNPREVENTABLE.name),
    (2, REMOVAL.name),
];

pub(super) fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Puts a Test Protector of the starting player's onto the battlefield with `shields` shield
/// counters.
pub(super) fn protector(g: &mut Game, shields: u8) -> Slot {
    let me = g.me;
    protector_of(g, me, shields)
}

/// Puts a Test Protector of the other player's onto the battlefield with `shields` shield
/// counters.
pub(super) fn their_protector(g: &mut Game, shields: u8) -> Slot {
    let them = g.them;
    protector_of(g, them, shields)
}

fn protector_of(g: &mut Game, player: crate::facade::ids::Seat, shields: u8) -> Slot {
    let slot = g.give(player, PROTECTOR.name, Zone::Battlefield);
    g.s.board()
        .set_counters(slot, CounterKind::Shield, shields)
        .unwrap();
    settle(g);
    slot
}

/// Recomputes the layers after a test put permanents onto the battlefield directly.
pub(super) fn settle(g: &mut Game) {
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
}

pub(super) fn shields(g: &Game, slot: Slot) -> u8 {
    g.s.counters_of(slot, CounterKind::Shield)
}

/// Deals `amount` damage from `source` to the permanent `to` outside combat, as an effect
/// does, and returns how much was dealt.
fn deal(g: &mut Game, source: Slot, to: Slot, amount: u8) -> u8 {
    let to = Recipient::Permanent(g.s.object_ref(to));
    let source = g.s.object_ref(source);
    // The test put the permanents onto the battlefield directly.
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    crate::facade::combat::damage::deal(&mut game, source, to, amount, false).unwrap()
}

#[test]
fn burn_is_prevented_and_one_counter_is_removed() {
    let mut g = game();
    let shielded = protector(&mut g, 1);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    assert_eq!(deal(&mut g, bear, shielded, 3), 0);
    assert_eq!(shields(&g, shielded), 0);
    assert_eq!(g.s.object(shielded).damage(), 0);
    // With no counter left, the next damage is dealt.
    assert_eq!(deal(&mut g, bear, shielded, 3), 3);
    assert_eq!(g.s.object(shielded).damage(), 3);
}

#[test]
fn two_counters_lose_only_one_to_one_burn() {
    let mut g = game();
    let shielded = protector(&mut g, 2);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    // Ruling: "that damage is prevented and only one shield counter is removed."
    assert_eq!(deal(&mut g, bear, shielded, 3), 0);
    assert_eq!(shields(&g, shielded), 1);
}

#[test]
fn unpreventable_damage_is_dealt_and_still_removes_a_counter() {
    let mut g = game();
    g.give(g.them, UNPREVENTABLE.name, Zone::Battlefield);
    let shielded = protector(&mut g, 1);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    // CR 615.12: "any additional effects they have will take place."
    assert_eq!(deal(&mut g, bear, shielded, 3), 3);
    assert_eq!(shields(&g, shielded), 0);
    assert_eq!(g.s.object(shielded).damage(), 3);
}

#[test]
fn deathtouch_damage_prevented_by_the_counter_does_not_destroy() {
    let mut g = game();
    let shielded = protector(&mut g, 1);
    let assassin = g.give(g.them, ASSASSIN.name, Zone::Battlefield);
    assert_eq!(deal(&mut g, assassin, shielded, 1), 0);
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(g.s.object(shielded).zone(), Zone::Battlefield);
    assert_eq!(shields(&g, shielded), 0);
}

#[test]
fn a_creature_that_loses_all_abilities_keeps_the_protection() {
    let mut g = game();
    let shielded = protector(&mut g, 1);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    settle(&mut g);
    let permanent = g.s.permanent_at(shielded).unwrap();
    with_game(&g.t, &mut g.s, &mut g.x, bear, |game, resolution| {
        let change = Continuous::Layer(permanent, LayerChange::LoseAllAbilities);
        continuous::start(game, resolution, change, Duration::EndOfTurn).unwrap();
    });
    // Ruling: "If a creature with a shield counter loses its abilities, the shield counter will
    // still protect it as normal."
    assert_eq!(deal(&mut g, bear, shielded, 3), 0);
    assert_eq!(shields(&g, shielded), 0);
}

#[test]
fn destroy_target_creature_removes_a_counter_instead() {
    let mut g = game();
    let shielded = their_protector(&mut g, 1);
    let removal = g.give(g.me, REMOVAL.name, Zone::Hand);
    // The one creature is the spell's only target, chosen without asking.
    g.pick(cast(removal));
    g.pass_both();
    assert_eq!(g.s.object(removal).zone(), Zone::Graveyard);
    assert_eq!(g.s.object(shielded).zone(), Zone::Battlefield);
    assert_eq!(shields(&g, shielded), 0);
    assert!(!g.s.object(shielded).is_tapped(), "this is no regeneration");
}

#[test]
fn lethal_damage_destroys_a_creature_with_a_counter_by_the_state_based_action() {
    let mut g = game();
    let shielded = protector(&mut g, 1);
    let r = g.s.object_ref(shielded);
    let _ = g.s.mark_damage(r, g.s.permanent(r).unwrap(), 4, false);
    // Ruling: it "may still be destroyed by state-based actions if it has damage marked on it
    // equal to its toughness". CR 704.5g destroys it, which is no effect.
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(g.s.object(shielded).zone(), Zone::Graveyard);
}

#[test]
fn a_sacrifice_is_not_stopped() {
    let mut g = game();
    let shielded = protector(&mut g, 1);
    let r = g.s.object_ref(shielded);
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    let permanent = game.state().permanent(r).unwrap();
    sacrifice(&mut game, permanent).unwrap();
    assert_eq!(g.s.object(shielded).zone(), Zone::Graveyard);
}

#[test]
fn a_destroy_effect_called_directly_is_replaced() {
    let mut g = game();
    let shielded = protector(&mut g, 2);
    let r = g.s.object_ref(shielded);
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    let permanent = game.state().permanent(r).unwrap();
    destroy_now(&mut game, permanent).unwrap();
    assert_eq!(g.s.object(shielded).zone(), Zone::Battlefield);
    assert_eq!(shields(&g, shielded), 1);
}

/// Plays this turn's combat: the active player attacks with `attacker` and every creature in
/// `blockers` blocks it; every other question takes its first answer, until the postcombat main
/// phase.
fn fight(g: &mut Game, attacker: Slot, blockers: &[Slot]) {
    g.at(g.me, TurnStep::BeginningOfCombat);
    let mut declared = false;
    let mut blocking = blockers.iter();
    loop {
        let d = g.decide();
        if g.s.turn().step() == TurnStep::PostcombatMain && g.s.stack().is_empty() {
            return;
        }
        match d.kind {
            DecisionKind::Attacker if !declared => {
                declared = true;
                g.pick(Opt::attack(attacker));
            }
            DecisionKind::Attacker => g.pick(Opt::Done),
            DecisionKind::Blocker => match blocking.next() {
                Some(&blocker) => g.pick(Opt::Block(blocker)),
                None => g.pick(Opt::Done),
            },
            DecisionKind::BlockTarget => g.pick_object(attacker),
            _ => g.choose(Choice(0)),
        }
    }
}

#[test]
fn two_blockers_damage_is_all_prevented_and_one_counter_is_removed() {
    let mut g = game();
    let shielded = protector(&mut g, 1);
    let first = g.give(g.them, BEAR.name, Zone::Battlefield);
    let second = g.give(g.them, ASSASSIN.name, Zone::Battlefield);
    fight(&mut g, shielded, &[first, second]);
    // CR 510.2: the two blockers' damage is dealt simultaneously, and the counters' one
    // prevention effect prevents all of it.
    assert_eq!(g.s.object(shielded).zone(), Zone::Battlefield);
    assert_eq!(g.s.object(shielded).damage(), 0);
    assert_eq!(shields(&g, shielded), 0);
}

#[test]
fn unpreventable_deathtouch_damage_removes_a_counter_and_destroys() {
    let mut g = game();
    g.give(g.them, UNPREVENTABLE.name, Zone::Battlefield);
    let shielded = protector(&mut g, 1);
    let assassin = g.give(g.them, ASSASSIN.name, Zone::Battlefield);
    // Ruling: it "may still be destroyed by state-based actions if it ... has been dealt
    // unpreventable damage by a source with deathtouch."
    assert_eq!(deal(&mut g, assassin, shielded, 1), 1);
    assert_eq!(shields(&g, shielded), 0);
    resolve_all(&g.t, &mut g.s, &mut g.x);
    assert_eq!(g.s.object(shielded).zone(), Zone::Graveyard);
}

#[test]
fn a_destruction_that_forbids_regeneration_still_removes_a_counter() {
    let mut g = game();
    let shielded = protector(&mut g, 1);
    let mut game = crate::facade::game::Game::new(&mut g.s, &g.t, &mut g.x.events);
    let one = game
        .state()
        .permanents_in(crate::facade::bitboard::Bitboard::single(shielded));
    // Ruling: "Removing a shield counter in this way isn't the same as regenerating a
    // creature."
    destroy_all(&mut game, one, Regeneration::Forbidden).unwrap();
    assert_eq!(g.s.object(shielded).zone(), Zone::Battlefield);
    assert_eq!(shields(&g, shielded), 0);
}

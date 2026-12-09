//! Keywords that decide as a permanent enters how many +1/+1 or charge counters it gets:
//! sunburst, which counts the colors of mana spent to cast it, and bloodthirst, which asks
//! whether an opponent was dealt damage this turn.

use vellum_card::effect::build::{create_copy, deal_damage_to_any_target, target, you};
use vellum_card::{
    Amount, Filter, LayerSpec, ManaColor, ManaCost, ManaSet, Modification, Objects, Players,
    Replacement, TargetSpec,
};

use super::LAND;
use super::cast::{Game, ISLAND, cast};
use super::countdowns::{next_turn, settle};
use crate::facade::card::{Ability, CardDef, Face, Types};
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{self, Reason};
use crate::facade::state::{CounterKind, Zone};
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile};

/// "{T}: Add {R}."
static MOUNTAIN: CardDef = vellum_card::definition::card(
    "Test Red Land",
    &[Face {
        types: Types::LAND,
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::Red))],
        ..Face::EMPTY
    }],
);

/// "{T}: Add {C}."
static WASTES: CardDef = vellum_card::definition::card(
    "Test Colorless Land",
    &[Face {
        types: Types::LAND,
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless))],
        ..Face::EMPTY
    }],
);

/// {3}: an artifact with sunburst.
static PRISM: CardDef = vellum_card::definition::card(
    "Test Prism",
    &[Face {
        types: Types::ARTIFACT,
        has_mana_cost: true,
        cost: ManaCost::generic(3),
        abilities: &[Ability::sunburst()],
        ..Face::EMPTY
    }],
);

/// {3}: a 1/1 artifact creature with sunburst.
static ORACLE: CardDef = vellum_card::definition::card(
    "Test Sunburst Creature",
    &[Face {
        types: Types::ARTIFACT.union(Types::CREATURE),
        has_mana_cost: true,
        cost: ManaCost::generic(3),
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::sunburst()],
        ..Face::EMPTY
    }],
);

/// "Each artifact is a 1/1 artifact creature."
static ANIMATOR: CardDef = vellum_card::definition::card(
    "Test Animator",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::static_ability(&LayerSpec {
            affected: Objects::All {
                zone: Zone::Battlefield,
                filter: Filter::Types(Types::ARTIFACT),
            },
            condition: None,
            modifications: &[
                Modification::AddTypes(Types::CREATURE),
                Modification::SetBasePt(&Amount::Fixed(1), &Amount::Fixed(1)),
            ],
        })],
        ..Face::EMPTY
    }],
);

/// {0}: "Create a token that's a copy of target artifact."
static COPIER: CardDef = vellum_card::definition::card(
    "Test Copier",
    &[Face {
        has_mana_cost: true,
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&const { TargetSpec::permanent(Filter::Types(Types::ARTIFACT)) })
            .effect(&const { create_copy(you(), target()) })],
        ..Face::EMPTY
    }],
);

/// {1}: a 1/1 with "Bloodthirst 2".
static BERSERKER: CardDef = vellum_card::definition::card(
    "Test Berserker",
    &[Face {
        types: Types::CREATURE,
        has_mana_cost: true,
        cost: ManaCost::generic(1),
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::bloodthirst(2)],
        ..Face::EMPTY
    }],
);

/// {0}: "This spell deals 1 damage to any target."
static PING: CardDef = vellum_card::definition::card(
    "Test Ping",
    &[Face {
        has_mana_cost: true,
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&const { TargetSpec::any_target() })
            .effect(&const { deal_damage_to_any_target(1) })],
        ..Face::EMPTY
    }],
);

/// A planeswalker with loyalty 3 and no abilities.
static WALKER: CardDef = vellum_card::definition::card(
    "Test Walker",
    &[Face::EMPTY.types(Types::PLANESWALKER).loyalty(3)],
);

/// "Prevent all damage that would be dealt to you."
static SHELTER: CardDef = vellum_card::definition::card(
    "Test Shelter",
    &[Face::EMPTY
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::replacing(
            &const { Replacement::prevents_damage_to(Players::You) },
        )])],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND, &ISLAND, &MOUNTAIN, &WASTES, &PRISM, &ORACLE, &ANIMATOR, &COPIER, &BERSERKER, &PING,
    &WALKER, &SHELTER,
]);

const DECK: &Decklist = &[
    (8, LAND.name),
    (8, ISLAND.name),
    (8, MOUNTAIN.name),
    (8, WASTES.name),
    (2, PRISM.name),
    (2, ORACLE.name),
    (1, ANIMATOR.name),
    (2, COPIER.name),
    (2, BERSERKER.name),
    (4, PING.name),
    (1, WALKER.name),
    (1, SHELTER.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Casts the starting player's `card` with `lands` and resolves it, taking the first payment
/// plan if asked.
fn cast_with(g: &mut Game, lands: &[&CardDef], card: &CardDef) -> Slot {
    for land in lands {
        g.give(g.me, land.name, Zone::Battlefield);
    }
    let slot = g.give(g.me, card.name, Zone::Hand);
    g.pick(cast(slot));
    if g.current().kind == DecisionKind::PaymentPlan {
        g.pick(Opt::Plan(0));
    }
    settle(g);
    slot
}

/// The starting player casts a Test Ping at `at`.
fn ping(g: &mut Game, at: Opt) {
    let ping = g.give(g.me, PING.name, Zone::Hand);
    g.pick(cast(ping));
    g.pick(at);
    settle(g);
}

const THREE_COLORS: [&CardDef; 3] = [&LAND, &ISLAND, &MOUNTAIN];

#[test]
fn sunburst_cast_with_three_colors_enters_with_three_charge_counters() {
    let mut g = game();
    let prism = cast_with(&mut g, &THREE_COLORS, &PRISM);
    assert_eq!(g.s.counters_of(prism, CounterKind::Charge), 3);
    assert_eq!(g.s.counters_of(prism, CounterKind::PlusOne), 0);
}

#[test]
fn sunburst_cast_with_colorless_mana_enters_with_no_counters() {
    let mut g = game();
    let prism = cast_with(&mut g, &[&WASTES, &WASTES, &WASTES], &PRISM);
    assert_eq!(g.s.object(prism).zone(), Zone::Battlefield);
    assert_eq!(g.s.counters_of(prism, CounterKind::Charge), 0);
}

/// CR 702.44b: "Sunburst adds counters only if the object with sunburst is entering the
/// battlefield from the stack as a resolving spell".
#[test]
fn sunburst_put_onto_the_battlefield_by_an_effect_gets_no_counters() {
    let mut g = game();
    let prism = g.give(g.me, PRISM.name, Zone::Hand);
    event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        prism,
        Zone::Battlefield,
        Reason::Effect,
    )
    .unwrap();
    assert_eq!(g.s.object(prism).zone(), Zone::Battlefield);
    assert_eq!(g.s.counters_of(prism, CounterKind::Charge), 0);
}

#[test]
fn a_token_copy_of_a_sunburst_permanent_gets_no_counters() {
    let mut g = game();
    let prism = cast_with(&mut g, &THREE_COLORS, &PRISM);
    let copier = g.give(g.me, COPIER.name, Zone::Hand);
    g.pick(cast(copier));
    if g.current().kind == DecisionKind::Target {
        g.pick_object(prism);
    }
    settle(&mut g);
    let token =
        g.s.battlefield()
            .iter()
            .copied()
            .find(|&slot| slot != prism && g.s.definition_name(&g.t, slot) == PRISM.name)
            .expect("the token copy");
    assert_eq!(g.s.counters_of(token, CounterKind::Charge), 0);
    assert_eq!(g.s.counters_of(prism, CounterKind::Charge), 3);
}

#[test]
fn an_artifact_creature_with_sunburst_gets_plus_one_counters() {
    let mut g = game();
    let oracle = cast_with(&mut g, &THREE_COLORS, &ORACLE);
    assert_eq!(g.s.counters_of(oracle, CounterKind::PlusOne), 3);
    assert_eq!(g.s.counters_of(oracle, CounterKind::Charge), 0);
}

/// Sunburst asks whether the object enters as a creature "ignoring any type-changing effects
/// that would affect it" (CR 702.44a), so an artifact an effect makes a creature as it enters
/// still gets charge counters.
#[test]
fn an_artifact_an_effect_makes_a_creature_still_gets_charge_counters() {
    let mut g = game();
    g.give(g.me, ANIMATOR.name, Zone::Battlefield);
    let prism = cast_with(&mut g, &THREE_COLORS, &PRISM);
    assert!(g.s.derived(prism).types.contains(Types::CREATURE));
    assert_eq!(g.s.counters_of(prism, CounterKind::Charge), 3);
    assert_eq!(g.s.counters_of(prism, CounterKind::PlusOne), 0);
}

#[test]
fn bloodthirst_counts_damage_dealt_to_an_opponent_earlier_this_turn() {
    let mut g = game();
    let them = g.them;
    let fresh = cast_with(&mut g, &[&LAND], &BERSERKER);
    assert_eq!(
        g.s.counters_of(fresh, CounterKind::PlusOne),
        0,
        "no damage yet"
    );
    ping(&mut g, Opt::Player(them));
    let thirsty = cast_with(&mut g, &[&LAND], &BERSERKER);
    assert_eq!(g.s.counters_of(thirsty, CounterKind::PlusOne), 2);
}

#[test]
fn bloodthirst_ignores_damage_to_an_opponents_planeswalker() {
    let mut g = game();
    let walker = g.give(g.them, WALKER.name, Zone::Battlefield);
    ping(&mut g, Opt::Object(walker));
    assert_eq!(g.s.counters_of(walker, CounterKind::Loyalty), 2);
    let berserker = cast_with(&mut g, &[&LAND], &BERSERKER);
    assert_eq!(g.s.counters_of(berserker, CounterKind::PlusOne), 0);
}

#[test]
fn bloodthirst_ignores_damage_prevented_to_nothing() {
    let mut g = game();
    let them = g.them;
    g.give(them, SHELTER.name, Zone::Battlefield);
    ping(&mut g, Opt::Player(them));
    assert_eq!(vellum_kernel::Number::to_i64(g.s.player(them).life()), 20);
    let berserker = cast_with(&mut g, &[&LAND], &BERSERKER);
    assert_eq!(g.s.counters_of(berserker, CounterKind::PlusOne), 0);
}

#[test]
fn bloodthirst_ignores_damage_dealt_on_an_earlier_turn() {
    let mut g = game();
    let them = g.them;
    ping(&mut g, Opt::Player(them));
    next_turn(&mut g);
    let berserker = cast_with(&mut g, &[&LAND], &BERSERKER);
    assert_eq!(g.s.counters_of(berserker, CounterKind::PlusOne), 0);
}

#[test]
fn bloodthirst_ignores_damage_dealt_to_its_controller() {
    let mut g = game();
    let me = g.me;
    ping(&mut g, Opt::Player(me));
    let berserker = cast_with(&mut g, &[&LAND], &BERSERKER);
    assert_eq!(g.s.counters_of(berserker, CounterKind::PlusOne), 0);
}

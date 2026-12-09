//! Earthbend (CR 701.66a): the land becomes a 0/0 creature with haste and counters, and a
//! delayed ability returns it tapped when it dies or is exiled, but not when it goes anywhere
//! else. And "whenever you tap a creature for mana" ([`Tapped::Your`]), which adds mana only
//! for its controller's own taps of a mana ability with {T} in its cost.

use vellum_card::prelude::*;

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::bitboard::Bitboard;
use crate::facade::ids::Slot;
use crate::facade::mana;
use crate::facade::{CardTable, DecisionKind, Decklist, Profile};

static EARTHBEND: CardDef = card(
    "Test Earthbend",
    &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell()
            .target(&earthbend_target())
            .effect(&earthbend(target(), Amount::Fixed(2)))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CUB: CardDef = card(
    "Test Cub",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[
            when_enters(&earthbend(target(), Amount::Fixed(1))).target(&earthbend_target())
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static ANY_PERMANENT: TargetSpec = TargetSpec::permanent(Filter::Any);
static GRAVEYARD_LAND: TargetSpec = TargetSpec::graveyard_card(Filter::Types(Types::LAND));
static KILL: CardDef = card(
    "Test Kill",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&ANY_PERMANENT)
            .effect(&destroy(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
static BANISH: CardDef = card(
    "Test Banish",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&ANY_PERMANENT)
            .effect(&exile(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
static BOUNCE: CardDef = card(
    "Test Bounce",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&ANY_PERMANENT)
            .effect(&return_to_hand(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
static DIG_UP: CardDef = card(
    "Test Dig Up",
    &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .target(&GRAVEYARD_LAND)
            .effect(&exile(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static EXTRA_GREEN: ManaChange = ManaChange::Adds {
    tapped: Tapped::Your(Filter::Types(Types::CREATURE)),
    added: Added::Of(ManaSet::one(ManaColor::Green)),
};
static BONUS: CardDef = card(
    "Test Creature Bonus",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::mana_change(&EXTRA_GREEN)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
static DORK: CardDef = card(
    "Test Dork",
    &[Face {
        types: Types::CREATURE,
        power: Some(1),
        toughness: Some(1),
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::Green))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);
/// A creature whose mana ability has no {T} in its cost, so it is not tapped for mana.
static SPAWN: CardDef = card(
    "Test Sacrifice Dork",
    &[Face {
        types: Types::CREATURE,
        power: Some(0),
        toughness: Some(1),
        abilities: &[Ability::mana(
            Cost::of_parts(&[CostPart::SACRIFICE]),
            ManaSet::one(ManaColor::Green),
        )],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND, &EARTHBEND, &CUB, &KILL, &BANISH, &BOUNCE, &DIG_UP, &BONUS, &DORK, &SPAWN,
]);
const DECK: &Decklist = &[
    (24, "Test Land"),
    (2, "Test Earthbend"),
    (1, "Test Cub"),
    (2, "Test Kill"),
    (1, "Test Banish"),
    (2, "Test Bounce"),
    (1, "Test Dig Up"),
    (1, "Test Creature Bonus"),
    (2, "Test Dork"),
    (1, "Test Sacrifice Dork"),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Casts the card named `name` from hand and resolves it, choosing `target` if asked.
fn resolve(g: &mut Game, name: &str, target: Option<Slot>) {
    let spell = g.give(g.me, name, Zone::Hand);
    g.pick(cast(spell));
    if let Some(target) = target
        && g.current().kind == DecisionKind::Target
    {
        g.pick_object(target);
    }
    g.pass_both();
}

/// A land of mine, earthbent 2 by the sorcery.
fn earthbent(g: &mut Game) -> Slot {
    let land = g.give(g.me, LAND.name, Zone::Battlefield);
    resolve(g, EARTHBEND.name, Some(land));
    land
}

fn is_creature(g: &Game, slot: Slot) -> bool {
    g.s.types(&g.t, slot).contains(Types::CREATURE)
}

#[test]
fn the_land_becomes_a_zero_zero_creature_with_haste_and_counters_and_keeps_its_mana() {
    let mut g = game();
    let land = earthbent(&mut g);
    assert!(is_creature(&g, land));
    assert!(g.s.types(&g.t, land).contains(Types::LAND));
    assert!(g.s.keywords(&g.t, land).contains(Keywords::HASTE));
    assert_eq!(g.s.counters_of(land, CounterKind::PlusOne), 2);
    assert_eq!((g.s.power(&g.t, land), g.s.toughness(&g.t, land)), (2, 2));
    assert_eq!(g.s.delayed().len(), 1);
    // A Plains still taps for {W}, now as a creature.
    g.current();
    let white = ManaCost::new(0, [1, 0, 0, 0, 0, 0]);
    assert!(mana::Funds::of(&g.s, &g.t, g.me).unwrap().pays_for(
        &g.s,
        &g.t,
        white,
        Bitboard::EMPTY,
        mana::Paying::NOTHING
    ));
}

#[test]
fn an_earthbent_land_that_dies_returns_tapped_and_is_no_longer_a_creature() {
    let mut g = game();
    let land = earthbent(&mut g);
    resolve(&mut g, KILL.name, Some(land));
    assert_eq!(g.s.object(land).zone(), Zone::Graveyard);
    assert_eq!(g.s.stack().len(), 1, "the return waits on the stack");
    g.pass_both();
    assert_eq!(g.s.object(land).zone(), Zone::Battlefield);
    assert!(g.s.object(land).is_tapped());
    assert_eq!(g.s.controller(land), g.me);
    assert!(!is_creature(&g, land));
    assert_eq!(g.s.counters_of(land, CounterKind::PlusOne), 0);
    assert!(g.s.delayed().is_empty());
}

#[test]
fn an_earthbent_land_that_is_exiled_returns_tapped() {
    let mut g = game();
    let land = earthbent(&mut g);
    resolve(&mut g, BANISH.name, Some(land));
    assert_eq!(g.s.object(land).zone(), Zone::Exile);
    g.pass_both();
    assert_eq!(g.s.object(land).zone(), Zone::Battlefield);
    assert!(g.s.object(land).is_tapped());
}

#[test]
fn an_earthbent_land_returned_to_hand_stays_there_and_its_ability_ends() {
    let mut g = game();
    let land = earthbent(&mut g);
    resolve(&mut g, BOUNCE.name, Some(land));
    assert_eq!(g.s.object(land).zone(), Zone::Hand);
    assert!(g.s.stack().is_empty());
    assert!(g.s.triggers().is_empty());
    assert!(g.s.delayed().is_empty());
}

#[test]
fn the_land_returns_after_the_creature_that_earthbent_it_has_left() {
    let mut g = game();
    let land = g.give(g.me, LAND.name, Zone::Battlefield);
    let cub = g.give(g.me, CUB.name, Zone::Hand);
    g.pick(cast(cub));
    g.pass_both();
    // The enters trigger targets the only land.
    g.pass_both();
    assert_eq!(g.s.counters_of(land, CounterKind::PlusOne), 1);
    resolve(&mut g, BOUNCE.name, Some(cub));
    assert_eq!(g.s.object(cub).zone(), Zone::Hand);
    resolve(&mut g, KILL.name, Some(land));
    g.pass_both();
    assert_eq!(g.s.object(land).zone(), Zone::Battlefield);
    assert!(g.s.object(land).is_tapped());
}

#[test]
fn a_land_earthbent_twice_is_zero_zero_again_and_returns_once() {
    let mut g = game();
    let land = earthbent(&mut g);
    resolve(&mut g, EARTHBEND.name, Some(land));
    assert_eq!(g.s.counters_of(land, CounterKind::PlusOne), 4);
    assert_eq!((g.s.power(&g.t, land), g.s.toughness(&g.t, land)), (4, 4));
    assert_eq!(g.s.delayed().len(), 2);
    resolve(&mut g, KILL.name, Some(land));
    while !g.s.stack().is_empty() || !g.s.triggers().is_empty() {
        g.pass_both();
    }
    assert_eq!(g.s.object(land).zone(), Zone::Battlefield);
    assert!(!is_creature(&g, land));
    assert!(g.s.delayed().is_empty());
}

#[test]
fn a_land_exiled_from_the_graveyard_before_the_return_resolves_stays_in_exile() {
    let mut g = game();
    let land = earthbent(&mut g);
    resolve(&mut g, KILL.name, Some(land));
    assert_eq!(g.s.stack().len(), 1);
    resolve(&mut g, DIG_UP.name, Some(land));
    assert_eq!(g.s.object(land).zone(), Zone::Exile);
    g.pass_both();
    assert!(g.s.stack().is_empty());
    assert_eq!(g.s.object(land).zone(), Zone::Exile);
}

#[test]
fn whenever_you_tap_a_creature_for_mana_adds_only_for_its_controllers_taps_with_tap_costs() {
    let mut g = game();
    g.give(g.me, BONUS.name, Zone::Battlefield);
    g.give(g.me, DORK.name, Zone::Battlefield);
    g.give(g.them, DORK.name, Zone::Battlefield);
    g.give(g.me, SPAWN.name, Zone::Battlefield);
    g.current();
    let pays = |g: &Game, player, green| {
        let cost = ManaCost::new(0, [0, 0, 0, 0, green, 0]);
        mana::Funds::of(&g.s, &g.t, player).unwrap().pays_for(
            &g.s,
            &g.t,
            cost,
            Bitboard::EMPTY,
            mana::Paying::NOTHING,
        )
    };
    // My creature tapped for {G} adds another; the one I sacrifice for {G} is not tapped.
    assert!(pays(&g, g.me, 3));
    assert!(!pays(&g, g.me, 4));
    // Their creature, tapped by them, adds only its own.
    assert!(pays(&g, g.them, 1));
    assert!(!pays(&g, g.them, 2));
}

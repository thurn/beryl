//! Devoid in each zone and alongside other continuous effects (CR 702.114a, CR 613.3).

use vellum_card::{
    Ability, CardDef, Colors, CopyChange, CopyException, ExceptIx, Face, FaceIx, Filter, Keywords,
    LayerSpec, ManaColor, Modification, Objects, Types, Zone, card, mana,
};
use vellum_kernel::copiable::additions::Addition;

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::{CardTable, Profile};

const CREATURE: Face = Face {
    types: Types::CREATURE,
    cost: mana("{G}"),
    colors: Colors::GREEN,
    power: Some(2),
    toughness: Some(2),
    has_mana_cost: true,
    ..Face::EMPTY
};
static DEVOID: CardDef = card("Test Devoid", &[CREATURE.keywords(Keywords::DEVOID)]);
static PLAIN: CardDef = card(
    "Test Plain Creature",
    &[CREATURE.excepts(&[CopyException(&[CopyChange::Colors(
        vellum_card::ColorWords::new(Colors::RED),
    )])])],
);

const ENCHANTMENT: Face = Face::EMPTY
    .cost(vellum_card::ManaCost::NONE)
    .types(Types::ENCHANTMENT);

const CREATURES: Objects = Objects::All {
    zone: Zone::Battlefield,
    filter: Filter::Types(Types::CREATURE),
};
static BLUE: CardDef = card(
    "Test Blue",
    &[ENCHANTMENT.abilities(&[Ability::static_ability(&LayerSpec {
        affected: Objects::Everywhere(Filter::Types(Types::CREATURE)),
        condition: None,
        modifications: &[Modification::AddColors(Colors::BLUE)],
    })])],
);
static ARTIFACTS: CardDef = card(
    "Test Artifacts",
    &[ENCHANTMENT.abilities(&[Ability::static_ability(&LayerSpec {
        affected: Objects::Everywhere(Filter::Colors(Colors::GREEN)),
        condition: None,
        modifications: &[Modification::AddTypes(Types::ARTIFACT)],
    })])],
);
static REMOVE: CardDef = card(
    "Test Remove",
    &[ENCHANTMENT.abilities(&[Ability::static_ability(&LayerSpec {
        affected: CREATURES,
        condition: None,
        modifications: &[Modification::LoseAllAbilities],
    })])],
);
static GRANT: CardDef = card(
    "Test Grant",
    &[ENCHANTMENT.abilities(&[Ability::static_ability(&LayerSpec {
        affected: CREATURES,
        condition: None,
        modifications: &[Modification::AddKeywords(Keywords::DEVOID)],
    })])],
);

static CARDS: CardTable =
    CardTable::new(&[&LAND, &DEVOID, &PLAIN, &BLUE, &ARTIFACTS, &REMOVE, &GRANT]);

fn game() -> Game {
    Game::with(
        &CARDS,
        &[
            (9, LAND.name),
            (5, DEVOID.name),
            (2, PLAIN.name),
            (1, BLUE.name),
            (1, ARTIFACTS.name),
            (1, REMOVE.name),
            (1, GRANT.name),
        ],
        Profile::EXACT,
    )
}

#[test]
fn devoid_applies_in_every_zone_and_color_changes_apply_after_it() {
    for color_effect in [false, true] {
        let mut g = game();
        if color_effect {
            g.give(g.me, BLUE.name, Zone::Battlefield);
        }
        let library = g.on_top(g.me, DEVOID.name);
        let hand = g.give(g.me, DEVOID.name, Zone::Hand);
        let graveyard = g.give(g.me, DEVOID.name, Zone::Graveyard);
        let exile = g.give(g.me, DEVOID.name, Zone::Exile);
        let colors = if color_effect {
            Colors::BLUE
        } else {
            Colors::NONE
        };

        assert_eq!(g.s.object(hand).zone(), Zone::Hand);
        g.current();
        assert_eq!(g.s.colors(&g.t, hand), colors);
        g.s.add_mana(g.me, None, ManaColor::Green, 1).unwrap();
        g.pick(cast(hand));
        assert_eq!(g.s.object(hand).zone(), Zone::Stack);
        for slot in [library, hand, graveyard, exile] {
            assert_eq!(g.s.colors(&g.t, slot), colors);
            assert!(g.s.keywords(&g.t, slot).contains(Keywords::DEVOID));
        }
        g.pass_both();
        assert_eq!(g.s.object(hand).zone(), Zone::Battlefield);
        assert_eq!(g.s.colors(&g.t, hand), colors);
    }
}

#[test]
fn type_changes_see_the_mana_costs_color_before_layer_five() {
    let mut g = game();
    let permanent = g.give(g.me, DEVOID.name, Zone::Battlefield);
    let card_in_hand = g.give(g.me, DEVOID.name, Zone::Hand);
    g.give(g.me, ARTIFACTS.name, Zone::Battlefield);
    g.current();
    for slot in [permanent, card_in_hand] {
        assert!(g.s.types(&g.t, slot).contains(Types::ARTIFACT));
        assert_eq!(g.s.colors(&g.t, slot), Colors::NONE);
    }
}

#[test]
fn removing_devoid_keeps_the_color_defined_in_layer_five() {
    let mut g = game();
    let devoid = g.give(g.me, DEVOID.name, Zone::Battlefield);
    g.give(g.me, REMOVE.name, Zone::Battlefield);
    g.current();
    assert!(!g.s.keywords(&g.t, devoid).contains(Keywords::DEVOID));
    assert_eq!(g.s.colors(&g.t, devoid), Colors::NONE);
}

#[test]
fn granting_devoid_in_layer_six_leaves_the_color_unchanged() {
    let mut g = game();
    let plain = g.give(g.me, PLAIN.name, Zone::Battlefield);
    g.give(g.me, GRANT.name, Zone::Battlefield);
    g.current();
    assert!(g.s.keywords(&g.t, plain).contains(Keywords::DEVOID));
    assert_eq!(g.s.colors(&g.t, plain), Colors::GREEN);
}

#[test]
fn a_copy_that_sets_color_omits_the_copied_devoid() {
    let mut g = game();
    let devoid = g.give(g.me, DEVOID.name, Zone::Battlefield);
    let plain = g.give(g.me, PLAIN.name, Zone::Battlefield);
    let with_devoid = g.s.copiable(devoid);
    let plain_card = g.s.copiable(plain).record(&g.t).0;
    let permanent = g.s.permanent_at(plain).unwrap();
    g.s.become_copy(&g.t, plain_card, permanent, with_devoid)
        .unwrap();
    g.current();
    assert!(g.s.keywords(&g.t, plain).contains(Keywords::DEVOID));
    assert_eq!(g.s.colors(&g.t, plain), Colors::NONE);

    let red = with_devoid
        .with_addition(Addition::new(plain_card, FaceIx::FRONT, ExceptIx::new(0)))
        .unwrap();
    g.s.become_copy(&g.t, plain_card, permanent, red).unwrap();
    g.current();
    assert!(!g.s.keywords(&g.t, plain).contains(Keywords::DEVOID));
    assert_eq!(g.s.colors(&g.t, plain), Colors::RED);
}

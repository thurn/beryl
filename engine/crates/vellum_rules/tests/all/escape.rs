//! Printed escape costs and their consequences on the battlefield.

use super::LAND;
use super::cast::{Game, index_of};
use super::replace::REST;
use crate::facade::card::{
    Ability, CardDef, CastingKind, CastingOption, Castings, Condition, CostPart, Effect, Face,
    FaceIx, LayerSpec, ManaColor, ManaCost, ManaSet, Modification, Objects, Trigger, Types,
};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{self, Reason};
use crate::facade::state::{Zone, ZoneKey};
use crate::facade::{CardTable, Decklist, Opt, Profile};

static BLUE: CardDef = vellum_card::card(
    "Test Blue Land",
    &[Face::EMPTY
        .types(Types::LAND)
        .abilities(&[Ability::tap_for_mana(ManaSet::one(ManaColor::Blue))])],
);
static GREEN: CardDef = vellum_card::card(
    "Test Green Land",
    &[Face::EMPTY
        .types(Types::LAND)
        .abilities(&[Ability::tap_for_mana(ManaSet::one(ManaColor::Green))])],
);

static CREATURE: CardDef = vellum_card::card(
    "Test Escape Creature",
    &[Face {
        types: Types::CREATURE,
        cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
        power: Some(6),
        toughness: Some(6),
        casting: &[CastingOption::Escape {
            cost: ManaCost::new(0, [0, 2, 0, 0, 2, 0]),
            parts: &[CostPart::exile_other(5, Zone::Graveyard, Filter::Any)],
        }],
        abilities: &[
            Ability::triggered(&Trigger::ENTERS)
                .only_if(&Condition::Not(&Condition::Paid(CastingKind::Escape)))
                .effect(&Effect::Sacrifice(Objects::This)),
            Ability::escape(),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static GRAVEYARD_SUPPORT: CardDef = vellum_card::card(
    "Test Graveyard Support",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[
            Ability::cast_from_graveyard_each_turn(&Filter::Any),
            Ability::static_ability(&LayerSpec {
                affected: Objects::Everywhere(Filter::InZone(Zone::Graveyard)),
                condition: None,
                modifications: &[Modification::GrantEscape],
            }),
        ])],
);

static CARDS: CardTable =
    CardTable::new(&[&LAND, &BLUE, &GREEN, &CREATURE, &REST, &GRAVEYARD_SUPPORT]);
const DECK: &Decklist = &[
    (28, LAND.name),
    (4, BLUE.name),
    (4, GREEN.name),
    (2, CREATURE.name),
    (1, REST.name),
    (1, GRAVEYARD_SUPPORT.name),
];
const ESCAPE: Castings = Castings::only(0);

fn setup(zone: Zone) -> (Game, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let slot = g.give(g.me, CREATURE.name, zone);
    for _ in 0..2 {
        g.give(g.me, BLUE.name, Zone::Battlefield);
        g.give(g.me, GREEN.name, Zone::Battlefield);
    }
    g.give(g.me, LAND.name, Zone::Battlefield);
    (g, slot)
}

fn cast_with(slot: Slot, costs: Castings) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs,
    }
}

#[test]
fn printed_escape_is_paid_from_the_graveyard_and_remembered_on_the_battlefield() {
    let (mut g, slot) = setup(Zone::Graveyard);
    for _ in 0..5 {
        g.give(g.me, LAND.name, Zone::Graveyard);
    }
    let decision = g.current();
    let castable = |player| crate::facade::casting::castable_from_graveyard(&g.s, &g.t, player);
    assert!(castable(g.me).contains(slot));
    assert!(!castable(g.them).contains(slot));
    assert!(index_of(&decision, cast_with(slot, Castings::NONE)).is_none());
    g.pick(cast_with(slot, ESCAPE));

    assert_eq!(g.s.stack()[0].costs(), ESCAPE);
    assert_eq!(g.s.zone(ZoneKey::Of(g.me, Zone::Exile)).count(), 5);
    assert!(g.s.graveyard(g.me).is_empty());

    g.pass_both();
    assert_eq!(g.s.object(slot).zone(), Zone::Battlefield);
    assert!(g.s.memos(slot).paid(CastingKind::Escape));
    assert!(g.s.stack().is_empty());
}

#[test]
fn a_creature_with_printed_escape_cast_from_hand_must_be_sacrificed() {
    let (mut g, slot) = setup(Zone::Hand);
    for _ in 0..5 {
        g.give(g.me, LAND.name, Zone::Graveyard);
    }
    assert!(index_of(&g.current(), cast_with(slot, ESCAPE)).is_none());
    g.pick(cast_with(slot, Castings::NONE));
    g.pass_both();
    assert_eq!(g.s.object(slot).zone(), Zone::Battlefield);
    assert!(!g.s.memos(slot).paid(CastingKind::Escape));
    assert_eq!(
        g.s.stack().len(),
        1,
        "the sacrifice trigger is on the stack"
    );
    g.pass_both();
    assert_eq!(g.s.object(slot).zone(), Zone::Graveyard);
    assert!(g.s.zone(ZoneKey::Of(g.me, Zone::Exile)).is_empty());
}

#[test]
fn printed_escape_cannot_count_the_card_being_cast_or_an_opponents_cards() {
    let (mut g, slot) = setup(Zone::Graveyard);
    for _ in 0..4 {
        g.give(g.me, LAND.name, Zone::Graveyard);
    }
    g.give(g.them, LAND.name, Zone::Graveyard);
    assert!(!g.offers_cast(slot));
    g.give(g.me, LAND.name, Zone::Graveyard);
    assert!(index_of(&g.current(), cast_with(slot, ESCAPE)).is_some());
}

#[test]
fn printed_escape_cannot_use_cards_exiled_instead_of_going_to_the_graveyard() {
    let (mut g, slot) = setup(Zone::Graveyard);
    g.give(g.them, REST.name, Zone::Battlefield);
    g.current();
    for _ in 0..5 {
        let card = g.give(g.me, LAND.name, Zone::Hand);
        event::move_one(
            &mut g.s,
            &g.t,
            &mut g.x.events,
            card,
            Zone::Graveyard,
            Reason::Discard,
        )
        .unwrap();
        assert_eq!(g.s.object(card).zone(), Zone::Exile);
    }
    assert_eq!(g.s.graveyard(g.me), &[slot]);
    assert!(!g.offers_cast(slot));
}

#[test]
fn printed_escape_coexists_with_granted_escape_and_a_graveyard_permission() {
    let (mut g, slot) = setup(Zone::Graveyard);
    let support = g.give(g.me, GRAVEYARD_SUPPORT.name, Zone::Battlefield);
    for _ in 0..5 {
        g.give(g.me, LAND.name, Zone::Graveyard);
    }
    let decision = g.current();
    assert!(index_of(&decision, cast_with(slot, Castings::NONE)).is_some());
    assert!(index_of(&decision, cast_with(slot, Castings::ESCAPE)).is_some());
    g.pick(cast_with(slot, ESCAPE));
    assert!(!g.s.cast_from_graveyard_this_turn(support));
    assert_eq!(g.s.zone(ZoneKey::Of(g.me, Zone::Exile)).count(), 5);
}

#[test]
fn printed_escape_renders_its_cost_and_reminder() {
    let rules = vellum_card::render::render_face(&CREATURE, FaceIx::FRONT);
    assert_eq!(rules.lines().count(), 2);
    assert_eq!(
        rules.lines().last().unwrap(),
        "Escape—{G}{G}{U}{U}, Exile five other cards from your graveyard. \
         (You may cast this card from your graveyard for its escape cost.)"
    );
}

//! Phyrexian mana symbols in a spell's cost ([CR 107.4f]): "A Phyrexian mana symbol represents
//! a cost that can be paid either with one mana of its color or by paying 2 life." Casting
//! asks how many of them are paid with life, once, as the spell's costs are determined.
//!
//! [CR 107.4f]: https://yawgatog.com/resources/magic-rules/#R1074f

use vellum_card::effect::build::{draw, you};
use vellum_card::{Players, RuleChange, SpellCost, mana};

use super::cast::{Game, ISLAND, LOOTER, SNAPBACK, cast, index_of};
use crate::facade::card::{
    Ability, CardDef, Face, ManaColor, ManaSet, Purpose, Subtype, Subtypes, Supertypes, Types,
};
use crate::facade::filter::Filter;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, Decision, DecisionKind, Decklist, Opt, Profile};

static SWAMP: CardDef = CardDef {
    name: "Test Swamp",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        supertypes: Supertypes::BASIC,
        types: Types::LAND,
        subtypes: crate::facade::card::SubtypeWords::new(Subtypes::of(&[Subtype::Swamp])),
        abilities: &[Ability::tap_for_mana(ManaSet::one(ManaColor::Black))],
        ..Face::EMPTY
    }],
};

/// {1}{B/P}{B/P}: "Draw a card."
static RENDER: CardDef = CardDef {
    name: "Test Render",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{1}{B/P}{B/P}"),
        types: Types::INSTANT,
        abilities: &[Ability::spell().effect(&draw(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// {B/P}: "Draw a card."
static PROBE: CardDef = CardDef {
    name: "Test Probe",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: mana("{B/P}"),
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&draw(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// "Spells cost {1} more to cast."
static TAX_RULE: RuleChange =
    RuleChange::spell_costs(Players::EachPlayer, Filter::Any, SpellCost::More(1));
static TAX: CardDef = CardDef {
    name: "Test Phyrexian Tax",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::rule_change(&TAX_RULE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// "Each spell that would cost less than three mana to cast costs three mana to cast."
static FLOOR_RULE: RuleChange =
    RuleChange::spell_costs(Players::EachPlayer, Filter::Any, SpellCost::AtLeast(3));
static FLOOR: CardDef = CardDef {
    name: "Test Phyrexian Floor",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::ARTIFACT,
        abilities: &[Ability::rule_change(&FLOOR_RULE)],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static CARDS: CardTable = CardTable::new(&[
    &SWAMP, &ISLAND, &RENDER, &PROBE, &TAX, &FLOOR, &SNAPBACK, &LOOTER,
]);
const DECK: &Decklist = &[
    (10, "Test Swamp"),
    (5, "Test Island"),
    (2, "Test Render"),
    (2, "Test Probe"),
    (1, "Test Phyrexian Tax"),
    (1, "Test Phyrexian Floor"),
    (1, "Test Snapback"),
    (1, "Test Looter"),
];

/// A game at its starting player's main phase, with `life` life and `swamps` untapped Swamps.
fn game(life: i16, swamps: usize) -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    g.s.board().set_life(g.me, life);
    for _ in 0..swamps {
        g.give(g.me, "Test Swamp", Zone::Battlefield);
    }
    g
}

/// The numbers the Phyrexian question offers.
fn offered(d: &Decision) -> Vec<u8> {
    assert_eq!(
        (d.kind, d.prompt.purpose),
        (DecisionKind::Mode, Purpose::PhyrexianCost),
        "{d:?}"
    );
    (0..d.len())
        .filter_map(|i| match d.candidates.option(Choice(i as u16)) {
            Some(Opt::Number(n)) => Some(n),
            _ => None,
        })
        .collect()
}

/// How many of the starting player's Swamps are untapped.
fn untapped(g: &Game) -> usize {
    super::fixture_slots(g.s.zone(crate::facade::state::ZoneKey::Of(g.me, Zone::Battlefield)))
        .filter(|&slot| {
            g.s.definition_name(&g.t, slot) == "Test Swamp" && !g.s.object(slot).is_tapped()
        })
        .count()
}

/// The mana value is the printed one, three, and the spell is black, however its symbols
/// are paid: a Phyrexian symbol is a colored symbol of its color (see CR 202.3g and CR 105.2).
#[test]
fn a_phyrexian_cost_has_its_printed_mana_value_and_color() {
    let mut g = game(20, 3);
    let render = g.give(g.me, "Test Render", Zone::Hand);
    let face = g.s.copiable(render).face(&g.t);
    assert_eq!(
        (face.cost.mana_value(), face.cost.color_bits()),
        (3, 0b00100)
    );
    g.pick(cast(render));
    g.pick(Opt::Number(2));
    assert_eq!(g.s.object(render).zone(), Zone::Stack);
    let face = g.s.copiable(render).face(&g.t);
    assert_eq!(
        (face.cost.mana_value(), face.cost.color_bits()),
        (3, 0b00100)
    );
}

/// Each symbol is paid with its mana or with 2 life: none, one or both with life, and the
/// rest with mana.
#[test]
fn each_symbol_is_paid_with_mana_or_two_life() {
    for life_symbols in 0..=2u8 {
        let mut g = game(20, 3);
        let render = g.give(g.me, "Test Render", Zone::Hand);
        g.pick(cast(render));
        assert_eq!(offered(&g.decide()), [0, 1, 2]);
        g.pick(Opt::Number(life_symbols));
        assert_eq!(g.s.object(render).zone(), Zone::Stack);
        assert_eq!(g.s.player(g.me).life(), 20 - 2 * i16::from(life_symbols));
        assert_eq!(untapped(&g), usize::from(life_symbols));
    }
}

/// Life pays a symbol only from a life total of at least 2 (see CR 119.4): at 3 life one
/// symbol may be paid with life, and at 1 life none, so nothing is asked and the mana pays.
#[test]
fn a_low_life_total_pays_fewer_symbols_with_life() {
    let mut g = game(3, 3);
    let render = g.give(g.me, "Test Render", Zone::Hand);
    g.pick(cast(render));
    assert_eq!(offered(&g.decide()), [0, 1]);

    let mut g = game(1, 3);
    let render = g.give(g.me, "Test Render", Zone::Hand);
    g.pick(cast(render));
    assert_eq!(g.s.object(render).zone(), Zone::Stack);
    assert_eq!((g.s.player(g.me).life(), untapped(&g)), (1, 0));

    // With 1 life and two Swamps the spell cannot be paid for.
    let mut g = game(1, 2);
    let render = g.give(g.me, "Test Render", Zone::Hand);
    assert!(!g.offers_cast(render));
}

/// Only the numbers after which the rest of the cost can be paid are offered, and one such
/// number is taken without asking: with one Swamp, {1}{B/P}{B/P} is paid with 4 life and the
/// Swamp.
#[test]
fn only_a_payable_number_is_offered() {
    let mut g = game(20, 1);
    let render = g.give(g.me, "Test Render", Zone::Hand);
    g.pick(cast(render));
    assert_eq!(g.s.object(render).zone(), Zone::Stack);
    assert_eq!((g.s.player(g.me).life(), untapped(&g)), (16, 0));
}

/// A cost increase applies to the mana left after the choice: {B/P} paid with life costs {1}
/// under "Spells cost {1} more to cast", which one Swamp pays.
#[test]
fn a_cost_increase_applies_to_the_mana_left() {
    let mut g = game(20, 1);
    g.give(g.me, "Test Phyrexian Tax", Zone::Battlefield);
    let probe = g.give(g.me, "Test Probe", Zone::Hand);
    g.pick(cast(probe));
    assert_eq!(g.s.object(probe).zone(), Zone::Stack);
    assert_eq!((g.s.player(g.me).life(), untapped(&g)), (18, 0));
}

/// A minimum applies to the mana left after the choice: {B/P} paid with life costs {0}, which
/// "Each spell that would cost less than three mana to cast costs three mana" makes {3}; paid
/// with mana it is {B}, made {2}{B}. Either takes three Swamps.
#[test]
fn a_cost_minimum_applies_to_the_mana_left() {
    for life_symbols in 0..=1u8 {
        let mut g = game(20, 3);
        g.give(g.me, "Test Phyrexian Floor", Zone::Battlefield);
        let probe = g.give(g.me, "Test Probe", Zone::Hand);
        g.pick(cast(probe));
        assert_eq!(offered(&g.decide()), [0, 1]);
        g.pick(Opt::Number(life_symbols));
        assert_eq!(g.s.object(probe).zone(), Zone::Stack);
        let life = 20 - 2 * i16::from(life_symbols);
        assert_eq!((g.s.player(g.me).life(), untapped(&g)), (life, 0));
    }
    let mut g = game(20, 2);
    g.give(g.me, "Test Phyrexian Floor", Zone::Battlefield);
    let probe = g.give(g.me, "Test Probe", Zone::Hand);
    assert!(!g.offers_cast(probe));
}

/// A card cast with flashback for its mana cost still has the symbols, so the choice is made;
/// a card cast without paying its mana cost has no cost to choose for.
#[test]
fn flashback_asks_and_a_free_cast_does_not() {
    let mut g = game(20, 1);
    g.give(g.me, "Test Island", Zone::Battlefield);
    let probe = g.give(g.me, "Test Probe", Zone::Graveyard);
    let snapback = g.give(g.me, "Test Snapback", Zone::Hand);
    // Its one target, the card in the graveyard, is chosen without asking.
    g.pick(cast(snapback));
    g.pass_both();
    assert!(g.offers_cast(probe));
    g.pick(cast(probe));
    assert_eq!(offered(&g.decide()), [0, 1]);
    g.pick(Opt::Number(1));
    assert_eq!(g.s.object(probe).zone(), Zone::Stack);
    assert_eq!((g.s.player(g.me).life(), untapped(&g)), (18, 1));

    let mut g = game(20, 0);
    g.give(g.me, "Test Island", Zone::Battlefield);
    let probe = g.give(g.me, "Test Probe", Zone::Hand);
    let looter = g.give(g.me, "Test Looter", Zone::Hand);
    g.pick(cast(looter));
    g.pass_both();
    let offer = g.current();
    assert_eq!(offer.kind, DecisionKind::CastOffer, "{offer:?}");
    let free = index_of(&offer, cast(probe)).expect("the free cast");
    g.choose(free);
    assert_eq!(g.s.object(probe).zone(), Zone::Stack);
    assert_eq!(g.s.player(g.me).life(), 20);
}

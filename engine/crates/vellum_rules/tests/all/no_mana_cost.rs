//! A card with no mana cost has an unpayable cost (see CR 118.6), so it is never cast for {0}
//! from its owner's hand, and an effect that lets it be cast without paying its mana cost
//! still casts it (see CR 118.6a), as Ancestral Vision is cast once suspend ends.
//!
//! Implements: none. Exercises the casting options offered for a face with no mana cost.

use vellum_card::definition::Shape;
use vellum_card::effect::build::{cards_in, gain_life, may_cast_free, you};
use vellum_card::{Ability, CardDef, Face, Filter, Types};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::state::Zone;
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile};

/// A sorcery with no mana cost, as Ancestral Vision and Living End are: "You gain 1 life."
static NO_COST: CardDef = CardDef {
    name: "Test No Cost",
    shape: Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::SORCERY,
        has_mana_cost: false,
        abilities: &[Ability::spell().effect(&gain_life(you(), 1))],
        ..Face::EMPTY
    }],
};

/// An instant costing {0}: "You may cast a sorcery card from your hand without paying its
/// mana cost."
static FREE_CAST: CardDef = CardDef {
    name: "Test Free Cast",
    shape: Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::INSTANT,
        has_mana_cost: true,
        abilities: &[Ability::spell().effect(&may_cast_free(
            you(),
            cards_in(Zone::Hand, &you(), Filter::Types(Types::SORCERY)),
        ))],
        ..Face::EMPTY
    }],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &NO_COST, &FREE_CAST]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (4, "Test No Cost"),
    (4, "Test Free Cast"),
];

#[test]
fn a_card_with_no_mana_cost_is_not_cast_from_hand() {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let spell = game.give(game.me, NO_COST.name, Zone::Hand);
    assert!(!game.offers_cast(spell));
}

#[test]
fn a_card_with_no_mana_cost_is_cast_without_paying_its_mana_cost() {
    let mut game = Game::with(&CARDS, DECK, Profile::EXACT);
    let spell = game.give(game.me, NO_COST.name, Zone::Hand);
    let caster = game.give(game.me, FREE_CAST.name, Zone::Hand);
    let life = game.s.player(game.me).life();
    game.pick(cast(caster));
    game.pass_both();
    let offer = game.current();
    assert_eq!(offer.kind, DecisionKind::CastOffer, "{offer:?}");
    let choice = (0..offer.len())
        .map(|i| crate::facade::Choice(u16::try_from(i).expect("a few options")))
        .find(|&c| matches!(offer.candidates.option(c), Some(Opt::Cast { slot, .. }) if slot == spell))
        .unwrap_or_else(|| panic!("no free cast of the card offered in {offer:?}"));
    game.choose(choice);
    game.pass_both();
    assert_eq!(game.s.object(spell).zone(), Zone::Graveyard);
    assert_eq!(game.s.player(game.me).life(), life + 1);
}

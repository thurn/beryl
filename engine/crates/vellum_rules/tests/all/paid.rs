//! What an activated ability's cost took ([`Objects::Paid`]), with test-only cards: a
//! sacrificed creature is read as it last existed on the battlefield (CR 608.2h).

use vellum_card::prelude::*;

use super::LAND;
use super::cast::Game;
use crate::facade::ids::Slot;
use crate::facade::state::CounterKind;
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile};
use vellum_card::ObjectAbility;

/// "Sacrifice a creature: You gain life equal to the sacrificed creature's toughness." and
/// "Sacrifice a creature: You gain life equal to the sacrificed creature's mana value."
static ALTAR: CardDef = card(
    "Test Altar",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::activated(Cost::part(&SACRIFICE_A_CREATURE)).effect(&Effect::GainLife {
                player: Players::You,
                amount: Amount::Toughness(Objects::Paid(CostAction::Sacrifice)),
            }),
            Ability::activated(Cost::part(&SACRIFICE_A_CREATURE)).effect(&Effect::GainLife {
                player: Players::You,
                amount: Amount::ManaValue(Objects::Paid(CostAction::Sacrifice)),
            }),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

const SACRIFICE_A_CREATURE: CostPart = CostPart::sacrifice(Filter::Types(Types::CREATURE));

/// A 2/3 for {1}{G}.
static BODY: CardDef = card(
    "Test Body",
    &[Face {
        types: Types::CREATURE,
        cost: ManaCost::new(1, [0, 0, 0, 0, 1, 0]),
        power: Some(2),
        toughness: Some(3),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &ALTAR, &BODY]);
const DECK: &Decklist = &[(30, "Test Land"), (2, "Test Altar"), (4, "Test Body")];

fn sacrifices(g: &mut Game, altar: Slot, ability: u8, body: Slot) {
    g.pick(Opt::Activate {
        slot: altar,
        ability: ObjectAbility::own(ability),
    });
    if g.current().kind == DecisionKind::ChooseObject {
        g.pick_object(body);
    }
    assert_eq!(g.s.object(body).zone(), Zone::Graveyard);
    g.pass_both();
}

#[test]
fn a_sacrificed_creatures_last_known_toughness_is_gained() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let altar = g.give(me, ALTAR.name, Zone::Battlefield);
    let body = g.give(me, BODY.name, Zone::Battlefield);
    // Pumped to 4/5 on the battlefield; a 2/3 card in the graveyard.
    g.s.board()
        .set_counters(body, CounterKind::PlusOne, 2)
        .unwrap();
    sacrifices(&mut g, altar, 0, body);
    assert_eq!(g.s.player(me).life(), 25);
}

#[test]
fn a_sacrificed_creatures_mana_value_is_gained() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let altar = g.give(me, ALTAR.name, Zone::Battlefield);
    let body = g.give(me, BODY.name, Zone::Battlefield);
    sacrifices(&mut g, altar, 1, body);
    assert_eq!(g.s.player(me).life(), 22);
}

#[test]
fn the_card_table_keeps_what_one_object_of_an_activation_cost_took() {
    use vellum_kernel::payable::keeps_paid_object;
    assert!(keeps_paid_object(&ALTAR.faces[0].abilities[0]));
    assert!(!keeps_paid_object(&Ability::crew(1)));
}

//! Activating an ability from a hidden zone (CR 602.2a).

use vellum_card::effect::build::{discard, put_onto_battlefield};
use vellum_card::{Objects, Players, PutOnto};
use vellum_kernel::Observation;

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::card::{Ability, CardDef, Cost, Face, ManaCost, ObjectAbility, Types};
use crate::facade::ids::Slot;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, Decklist, Opt, Profile};

/// "{4}: Put this card from your hand onto the battlefield."
static GATE: CardDef = CardDef {
    name: "Test Gate",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face::EMPTY
        .types(Types::LAND)
        .abilities(&[Ability::activated(Cost::mana(ManaCost::generic(4)))
            .in_hand()
            .effect(&put_onto_battlefield(&PutOnto {
                objects: Objects::This,
                under: None,
                tapped: false,
                linked: false,
                attacking: None,
                counters: None,
            }))])],
    tokens: &[],
};

static DISCARD: CardDef = CardDef {
    name: "Test Discard",
    shape: vellum_card::definition::Shape::Single,
    faces: &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell().effect(&discard(Players::EachOpponent, 1))])],
    tokens: &[],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &GATE, &DISCARD]);
const DECK: &Decklist = &[(38, LAND.name), (1, GATE.name), (1, DISCARD.name)];

fn game() -> (Game, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for _ in 0..4 {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    let gate = g.give(g.me, GATE.name, Zone::Hand);
    (g, gate)
}

fn activate(g: &mut Game, gate: Slot) {
    g.pick(Opt::Activate {
        slot: gate,
        ability: ObjectAbility::own(0),
    });
}

#[test]
fn hand_activation_reveals_its_source_and_puts_it_onto_the_battlefield_without_a_land_play() {
    let (mut g, gate) = game();
    assert_eq!(Observation::new(&g.s, g.them).card(gate), None);

    activate(&mut g, gate);
    assert_eq!(g.s.stack().len(), 1);
    let opponent = Observation::new(&g.s, g.them);
    assert_eq!(opponent.object(gate).zone(), Zone::Hand);
    let own_card = Observation::new(&g.s, g.me).card(gate).unwrap();
    assert_eq!(opponent.card(gate), Some(own_card));

    g.pass_both();
    assert_eq!(g.s.object(gate).zone(), Zone::Battlefield);
    assert_eq!(g.s.player(g.me).lands_played(), 0);
}

#[test]
fn hand_activation_does_nothing_if_its_source_was_discarded() {
    let (mut g, gate) = game();
    let discard = g.give(g.them, DISCARD.name, Zone::Hand);
    activate(&mut g, gate);
    g.choose(Choice(0));
    g.pick(cast(discard));
    g.pass_both();
    assert_eq!(g.s.object(gate).zone(), Zone::Graveyard);
    assert_eq!(g.s.stack().len(), 1);

    g.pass_both();
    assert!(g.s.stack().is_empty());
    assert_eq!(g.s.object(gate).zone(), Zone::Graveyard);
}

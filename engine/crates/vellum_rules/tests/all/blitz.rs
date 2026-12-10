//! Blitz ([`Ability::blitz`]): a creature cast for its blitz cost has haste, draws its
//! controller a card when it dies, and is sacrificed at the next end step; and the permission to
//! cast a card from a graveyard only for its blitz cost ([`Ability::cast_self_using`]).

use vellum_card::prelude::*;

use super::LAND;
use super::cast::{Game, index_of};
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{self, Reason};
use crate::facade::state::ZoneKey;
use crate::facade::{CardTable, Choice, Decklist, Opt, Profile};

/// A {1}{W} 3/2 with "Blitz—{W}, Pay 2 life." and "You may cast this card from your graveyard
/// using its blitz ability."
static BLITZER: CardDef = card(
    "Test Blitzer",
    &[Face {
        cost: ManaCost::new(1, [1, 0, 0, 0, 0, 0]),
        types: Types::CREATURE,
        power: Some(3),
        toughness: Some(2),
        casting: &[CastingOption::Blitz {
            cost: ManaCost::new(0, [1, 0, 0, 0, 0, 0]),
            parts: &[CostPart::Life(2)],
        }],
        abilities: &[
            Ability::blitz(),
            Ability::BLITZ_DRAW,
            Ability::cast_self_using(Zone::Graveyard, OptionKind::Blitz),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &BLITZER]);
const DECK: &Decklist = &[(35, "Test Land"), (5, "Test Blitzer")];
const BLITZ: Castings = Castings::only(0);

fn setup(zone: Zone) -> (Game, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let slot = g.give(g.me, BLITZER.name, zone);
    for _ in 0..2 {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    // A legal land play gives the game a decision in each player's main phase.
    g.give(g.me, LAND.name, Zone::Hand);
    g.give(g.them, LAND.name, Zone::Hand);
    (g, slot)
}

fn cast_with(slot: Slot, costs: Castings) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs,
    }
}

fn cast_and_resolve(g: &mut Game, slot: Slot, costs: Castings) {
    g.pick(cast_with(slot, costs));
    assert_eq!(g.s.stack()[0].costs(), costs);
    g.pass_both();
    assert_eq!(g.s.object(slot).zone(), Zone::Battlefield);
}

/// Passes until the active player changes, through any end-step trigger.
fn to_next_turn(g: &mut Game) {
    let active = g.s.turn().active();
    while g.s.turn().active() == active {
        g.decide();
        if g.s.turn().active() == active {
            g.choose(Choice(0));
        }
    }
}

fn hand(g: &Game) -> u32 {
    g.s.hand_size(g.me)
}

/// Destroys the creature in `slot` as an effect would, then plays on until a player is asked
/// something with an empty stack, so that any ability that triggered has resolved.
fn destroy(g: &mut Game, slot: Slot) {
    event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        slot,
        Zone::Graveyard,
        Reason::Destroy,
    )
    .unwrap();
    g.decide();
    while !g.s.stack().is_empty() {
        g.pass_both();
    }
}

#[test]
fn a_blitzed_creature_has_haste_and_is_sacrificed_at_the_next_end_step_drawing_a_card() {
    let (mut g, slot) = setup(Zone::Hand);
    cast_and_resolve(&mut g, slot, BLITZ);
    assert_eq!(g.s.player(g.me).life(), 18, "the blitz cost's 2 life");
    assert!(g.s.keywords(&g.t, slot).contains(Keywords::HASTE));
    assert_eq!(g.s.delayed().len(), 1);
    let before = hand(&g);
    to_next_turn(&mut g);
    assert_eq!(g.s.object(slot).zone(), Zone::Graveyard);
    assert_eq!(hand(&g), before + 1, "its dies trigger drew a card");
    assert!(g.s.delayed().is_empty());
}

#[test]
fn a_blitzed_creature_that_dies_early_draws_a_card() {
    let (mut g, slot) = setup(Zone::Hand);
    cast_and_resolve(&mut g, slot, BLITZ);
    let before = hand(&g);
    destroy(&mut g, slot);
    assert_eq!(hand(&g), before + 1);
}

#[test]
fn a_creature_cast_for_its_mana_cost_has_no_haste_and_draws_nothing() {
    let (mut g, slot) = setup(Zone::Hand);
    assert!(index_of(&g.decide(), cast_with(slot, BLITZ)).is_some());
    cast_and_resolve(&mut g, slot, Castings::NONE);
    assert!(!g.s.keywords(&g.t, slot).contains(Keywords::HASTE));
    assert!(g.s.delayed().is_empty());
    let before = hand(&g);
    destroy(&mut g, slot);
    assert_eq!(hand(&g), before);
}

#[test]
fn the_end_step_sacrifice_spares_a_creature_that_left_and_came_back() {
    let (mut g, slot) = setup(Zone::Hand);
    cast_and_resolve(&mut g, slot, BLITZ);
    for zone in [Zone::Exile, Zone::Battlefield] {
        event::move_one(&mut g.s, &g.t, &mut g.x.events, slot, zone, Reason::Effect).unwrap();
    }
    to_next_turn(&mut g);
    assert!(g.s.delayed().is_empty());
    assert_eq!(g.s.object(slot).zone(), Zone::Battlefield);
    assert!(!g.s.keywords(&g.t, slot).contains(Keywords::HASTE));
}

#[test]
fn a_card_in_the_graveyard_is_cast_only_for_its_blitz_cost() {
    let (mut g, slot) = setup(Zone::Graveyard);
    let d = g.decide();
    assert!(
        index_of(&d, cast_with(slot, Castings::NONE)).is_none(),
        "not for its mana cost"
    );
    assert!(index_of(&d, cast_with(slot, BLITZ)).is_some());
    cast_and_resolve(&mut g, slot, BLITZ);
    assert_eq!(g.s.player(g.me).life(), 18);
    assert!(g.s.keywords(&g.t, slot).contains(Keywords::HASTE));
    to_next_turn(&mut g);
    assert!(g.s.zone(ZoneKey::Of(g.me, Zone::Graveyard)).contains(slot));
}

#[test]
fn blitz_renders_its_keyword_line_and_the_graveyard_permission() {
    assert_eq!(
        vellum_card::render::render_face(&BLITZER, FaceIx::FRONT),
        "Blitz\u{2014}{W}, Pay 2 life. (If you cast this spell for its blitz cost, it gains haste \
         and \"When this creature dies, draw a card.\" Sacrifice it at the beginning of the next \
         end step.)\nYou may cast this card from your graveyard using its blitz ability."
    );
}

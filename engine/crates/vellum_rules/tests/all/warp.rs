//! Warp through ordinary casting and end-step decisions.

use super::LAND;
use super::cast::{Game, index_of};
use crate::facade::card::{
    CardDef, CastingOption, Castings, Face, FaceIx, Keywords, ManaCost, Types,
};
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{self, Reason};
use crate::facade::state::{TurnStep, Zone};
use crate::facade::{CardTable, Choice, Decklist, Opt, Profile};

static WARPER: CardDef = CardDef {
    name: "Test Warper",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::new(1, [1, 0, 0, 0, 0, 0]),
        types: Types::CREATURE,
        // Without flash an end-step cast would fail even if warp allowed it that turn.
        keywords: Keywords::FLASH,
        power: Some(2),
        toughness: Some(2),
        casting: &[CastingOption::Warp(ManaCost::new(0, [1, 0, 0, 0, 0, 0]))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &WARPER]);
const DECK: &Decklist = &[(35, "Test Land"), (5, "Test Warper")];
const WARP: Castings = Castings::only(0);

fn cast_with(slot: Slot, costs: Castings) -> Opt {
    Opt::Cast {
        slot,
        face: FaceIx::FRONT,
        costs,
    }
}

fn warp_from_hand() -> (Game, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let slot = g.give(g.me, WARPER.name, Zone::Hand);
    g.give(g.me, LAND.name, Zone::Battlefield);
    let decision = g.decide();
    assert!(index_of(&decision, cast_with(slot, Castings::NONE)).is_none());
    g.pick(cast_with(slot, WARP));
    assert_eq!(g.s.stack()[0].costs(), WARP);
    g.pass_both();
    assert_eq!(g.s.object(slot).zone(), Zone::Battlefield);
    assert_eq!(g.s.delayed().len(), 1);
    (g, slot)
}

fn resolve_at_end_step(g: &mut Game) {
    while g.s.stack().is_empty() {
        assert!(g.s.turn().step() < TurnStep::End);
        g.current();
        g.choose(Choice(0));
    }
    assert_eq!(g.s.turn().step(), TurnStep::End);
    g.pass_both();
}

fn to_next_turn(g: &mut Game) {
    let turn = g.s.turn().number();
    for _ in 0..40 {
        g.decide();
        if g.s.turn().number() != turn {
            return;
        }
        g.choose(Choice(0));
        if g.s.turn().number() != turn {
            return;
        }
    }
    panic!("the test did not reach the next turn");
}

#[test]
fn warp_exiles_and_allows_only_its_owner_to_recast_on_a_later_turn() {
    let (mut g, slot) = warp_from_hand();
    for _ in 0..2 {
        // Give each player enough mana to cast the card at instant speed.
        g.give(g.me, LAND.name, Zone::Battlefield);
        g.give(g.them, LAND.name, Zone::Battlefield);
    }
    // The opponent controls the permanent as it is exiled.
    g.s.board().set_controller(slot, g.them);
    resolve_at_end_step(&mut g);

    assert_eq!(g.s.object(slot).zone(), Zone::Exile);
    let permission = g.s.cast_permissions().next().unwrap();
    assert_eq!(permission.terms.player, g.me);
    assert_eq!(permission.card, g.s.object_ref(slot));
    g.s.board().set_priority(g.me);
    assert!(!g.offers_cast(slot));
    // An otherwise identical creature in hand demonstrates that flash and mana suffice.
    let in_hand = g.give(g.me, WARPER.name, Zone::Hand);
    assert!(index_of(&g.current(), cast_with(in_hand, Castings::NONE)).is_some());

    to_next_turn(&mut g);
    g.main(g.them);
    assert!(!g.offers_cast(slot));
    g.s.board().set_priority(g.me);
    assert!(index_of(&g.current(), cast_with(slot, Castings::NONE)).is_some());

    to_next_turn(&mut g);
    g.main(g.me);
    assert!(index_of(&g.current(), cast_with(slot, WARP)).is_none());
    g.pick(cast_with(slot, Castings::NONE));
    g.pass_both();
    assert_eq!(g.s.object(slot).zone(), Zone::Battlefield);
    assert!(g.s.cast_permissions().next().is_none());
    assert!(g.s.delayed().is_empty());
    to_next_turn(&mut g);
    assert_eq!(g.s.object(slot).zone(), Zone::Battlefield);
}

#[test]
fn warp_does_not_exile_a_permanent_that_died() {
    let (mut g, slot) = warp_from_hand();
    event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        slot,
        Zone::Graveyard,
        Reason::Effect,
    )
    .unwrap();
    resolve_at_end_step(&mut g);
    assert_eq!(g.s.object(slot).zone(), Zone::Graveyard);
    assert!(g.s.cast_permissions().next().is_none());
}

#[test]
fn warp_does_not_exile_a_permanent_that_left_and_returned() {
    let (mut g, slot) = warp_from_hand();
    for zone in [Zone::Exile, Zone::Battlefield] {
        event::move_one(&mut g.s, &g.t, &mut g.x.events, slot, zone, Reason::Effect).unwrap();
    }
    resolve_at_end_step(&mut g);
    assert_eq!(g.s.object(slot).zone(), Zone::Battlefield);
    assert!(g.s.cast_permissions().next().is_none());
}

#[test]
fn warp_renders_its_cost_and_reminder() {
    assert_eq!(
        vellum_card::render::render_face(&WARPER, FaceIx::FRONT),
        "Flash\nWarp {W} (You may cast this card from your hand for its warp cost. \
         Exile this creature at the beginning of the next end step, then you may cast \
         it from exile on a later turn.)"
    );
}

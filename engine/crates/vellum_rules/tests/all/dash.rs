//! Dash costs, haste and the delayed return, through normal casting and turn decisions.

use super::LAND;
use super::cast::{Game, index_of};
use crate::facade::bitboard::Bitboard;
use crate::facade::card::{
    Ability, CardDef, CastingOption, Castings, Face, FaceIx, Keywords, ManaCost, Types,
};
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{self, Reason};
use crate::facade::state::{TurnStep, Zone, ZoneKey};
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};

static RUNNER: CardDef = CardDef {
    name: "Test Runner",
    shape: vellum_card::definition::Shape::Single,
    tokens: &[],
    faces: &[Face {
        cost: ManaCost::new(1, [1, 0, 0, 0, 0, 0]),
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        casting: &[CastingOption::Dash(ManaCost::new(0, [1, 0, 0, 0, 0, 0]))],
        abilities: &[Ability::dash()],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static CARDS: CardTable = CardTable::new(&[&LAND, &RUNNER]);
const DECK: &Decklist = &[(35, "Test Land"), (5, "Test Runner")];
const DASH: Castings = Castings::only(0);

fn setup() -> (Game, Slot) {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let slot = g.give(g.me, RUNNER.name, Zone::Hand);
    g.give(g.me, LAND.name, Zone::Battlefield);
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

#[test]
fn dash_uses_its_cost_attacks_and_can_be_cast_again() {
    let (mut g, slot) = setup();
    assert!(index_of(&g.decide(), cast_with(slot, Castings::NONE)).is_none());
    cast_and_resolve(&mut g, slot, DASH);
    assert!(g.s.keywords(&g.t, slot).contains(Keywords::HASTE));
    assert_eq!(g.s.delayed().len(), 1);

    let attack = Opt::Attack { slot, band: None };
    loop {
        let decision = g.decide();
        if decision.kind == DecisionKind::Attacker {
            g.choose(index_of(&decision, attack).expect("the dashed creature can attack"));
            break;
        }
        assert!(g.s.turn().step() < TurnStep::DeclareAttackers);
        g.choose(Choice(0));
    }
    to_next_turn(&mut g);
    assert_eq!(g.s.player(g.them).life(), 18);
    assert!(g.s.zone(ZoneKey::Of(g.me, Zone::Hand)).contains(slot));
    assert!(g.s.delayed().is_empty());

    to_next_turn(&mut g);
    cast_and_resolve(&mut g, slot, DASH);
    to_next_turn(&mut g);
    assert!(g.s.zone(ZoneKey::Of(g.me, Zone::Hand)).contains(slot));
    assert!(g.s.delayed().is_empty());
}

#[test]
fn dash_has_no_effect_when_the_mana_cost_was_paid() {
    let (mut g, slot) = setup();
    g.give(g.me, LAND.name, Zone::Battlefield);
    let decision = g.decide();
    assert!(index_of(&decision, cast_with(slot, DASH)).is_some());
    cast_and_resolve(&mut g, slot, Castings::NONE);
    assert!(!g.s.keywords(&g.t, slot).contains(Keywords::HASTE));
    assert!(g.s.delayed().is_empty());
    to_next_turn(&mut g);
    assert_eq!(g.s.object(slot).zone(), Zone::Battlefield);
}

#[test]
fn dash_returns_the_permanent_to_its_owner_after_control_changes() {
    let (mut g, slot) = setup();
    cast_and_resolve(&mut g, slot, DASH);
    g.s.board().set_controller(slot, g.them);
    g.current();
    assert_eq!(g.s.controller(slot), g.them);
    to_next_turn(&mut g);
    assert!(g.s.zone(ZoneKey::Of(g.me, Zone::Hand)).contains(slot));
}

#[test]
fn dash_does_not_return_a_permanent_that_left_and_came_back() {
    let (mut g, slot) = setup();
    cast_and_resolve(&mut g, slot, DASH);
    for zone in [Zone::Exile, Zone::Battlefield] {
        event::move_one(&mut g.s, &g.t, &mut g.x.events, slot, zone, Reason::Effect).unwrap();
    }
    assert_eq!(g.s.delayed().len(), 1);
    to_next_turn(&mut g);
    assert!(g.s.delayed().is_empty());
    assert_eq!(g.s.object(slot).zone(), Zone::Battlefield);
    assert!(!g.s.keywords(&g.t, slot).contains(Keywords::HASTE));
}

#[test]
fn dash_does_not_return_a_phased_out_permanent() {
    let (mut g, slot) = setup();
    cast_and_resolve(&mut g, slot, DASH);
    g.s.phase_out(&g.t, g.s.permanents_in(Bitboard::single(slot)))
        .unwrap();
    to_next_turn(&mut g);
    assert!(g.s.delayed().is_empty());
    assert!(g.s.phased_out().contains(slot));
    to_next_turn(&mut g);
    assert!(g.s.permanent_at(slot).is_some());
}

#[test]
fn dash_renders_the_keyword_and_its_reminder() {
    assert_eq!(
        vellum_card::render::render_face(&RUNNER, FaceIx::FRONT),
        "Dash {W} (You may cast this spell for its dash cost. If you do, it gains haste, \
         and it's returned from the battlefield to its owner's hand at the beginning of the next end step.)"
    );
}

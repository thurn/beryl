//! Revolt: whether a permanent a player controlled left the battlefield this turn, moving from
//! the battlefield to another zone ([CR 603.6c]): "Leaves-the-battlefield abilities trigger when a
//! permanent moves from the battlefield to another zone". Why it left and where it went do not
//! matter, and a token counts. A permanent that phases out does not leave ([CR 702.26d]): "The
//! phasing event doesn't actually cause a permanent to change zones or control". It is noted for
//! the player who controlled the permanent, the turn clears it, and it is kept only in a game
//! with a card that reads it.
//!
//! [CR 603.6c]: https://yawgatog.com/resources/magic-rules/#R6036c
//! [CR 702.26d]: https://yawgatog.com/resources/magic-rules/#R70226d

use vellum_card::definition::Shape;
use vellum_card::effect::build::{
    create_tokens, draw, exile, gain_life, if_then, return_to_hand, target, you,
};
use vellum_card::{Condition, Cost, CostPart, Filter, Players, TargetSpec};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::bitboard::Bitboard;
use crate::facade::card::{Ability, CardDef, Face, ObjectAbility, Types};
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::{TurnFlag, TurnStep, Zone, ZoneKey};
use crate::facade::table::Capability;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};

/// A land with "Sacrifice this land: Draw a card", sacrificed as a fetchland is.
static FETCH: CardDef = CardDef {
    name: "Test Fetch",
    shape: Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::LAND,
        abilities: &[Ability::activated(Cost::part(&CostPart::SACRIFICE)).effect(&draw(you(), 1))],
        ..Face::EMPTY
    }],
};

/// A vanilla 2/2 for no mana.
static BEAR: CardDef = CardDef {
    name: "Test Bear",
    shape: Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static SERVO: CardDef = CardDef {
    name: "Test Servo",
    shape: Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::ARTIFACT.union(Types::CREATURE),
        power: Some(1),
        toughness: Some(1),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// "Create a 1/1 Servo artifact creature token", for no mana.
static FABRICATE: CardDef = CardDef {
    name: "Test Fabricate",
    shape: Shape::Single,
    tokens: &[&SERVO],
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&create_tokens(you(), &SERVO, 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// "Return target permanent to its owner's hand", for no mana.
static BOUNCE: CardDef = CardDef {
    name: "Test Bounce",
    shape: Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::permanent(Filter::Any)])
            .effect(&return_to_hand(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// "Exile target permanent", for no mana.
static BANISH: CardDef = CardDef {
    name: "Test Banish",
    shape: Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::INSTANT,
        abilities: &[Ability::spell()
            .targeting(&[TargetSpec::permanent(Filter::Any)])
            .effect(&exile(target()))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

/// "Revolt — If a permanent left the battlefield under your control this turn, you gain 10
/// life", for no mana.
static REBEL: CardDef = CardDef {
    name: "Test Rebel",
    shape: Shape::Single,
    tokens: &[],
    faces: &[Face {
        types: Types::SORCERY,
        abilities: &[Ability::spell().effect(&if_then(
            Condition::PermanentLeftBattlefield(Players::You),
            &gain_life(you(), 10),
        ))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
};

static CARDS: CardTable =
    CardTable::new(&[&LAND, &FETCH, &BEAR, &FABRICATE, &BOUNCE, &BANISH, &REBEL]);
const READING: &Decklist = &[
    (15, "Test Land"),
    (5, "Test Fetch"),
    (5, "Test Bear"),
    (5, "Test Fabricate"),
    (5, "Test Bounce"),
    (5, "Test Banish"),
    (5, "Test Rebel"),
];
/// The same cards but the one that reads revolt.
const NOT_READING: &Decklist = &[
    (20, "Test Land"),
    (5, "Test Fetch"),
    (5, "Test Bear"),
    (5, "Test Fabricate"),
    (5, "Test Bounce"),
    (5, "Test Banish"),
];

/// Casts the card named `name` from `player`'s library, aimed at `target` if it has one, and
/// lets it resolve.
fn cast_from_library(g: &mut Game, player: Seat, name: &str, target: Option<Slot>) {
    let slot = g.give(player, name, Zone::Hand);
    g.pick(cast(slot));
    if let Some(target) = target
        && g.current().kind != DecisionKind::Priority
    {
        g.pick_object(target);
    }
    g.pass_both();
    assert_eq!(g.s.object(slot).zone(), Zone::Graveyard);
}

fn revolt(g: &Game, player: Seat) -> bool {
    g.s.turn_flagged(TurnFlag::LeftBattlefield, player)
}

/// Whether the Rebel, cast now by `player`, gains them 10 life.
fn rebel_gains(g: &mut Game, player: Seat) -> bool {
    let before = g.s.player(player).life();
    cast_from_library(g, player, "Test Rebel", None);
    g.s.player(player).life() == before + 10
}

/// Passes priority until it is `active`'s precombat main phase of the next turn.
fn next_main(g: &mut Game, active: Seat) {
    let turn = g.s.turn().number();
    while g.s.turn().number() == turn || g.s.turn().step() != TurnStep::PrecombatMain {
        let d = g.decide();
        if d.kind == DecisionKind::Attacker {
            g.pick(Opt::Done);
        } else {
            assert_eq!(d.kind, DecisionKind::Priority);
            g.choose(Choice(0));
        }
    }
    assert_eq!(g.s.turn().active(), active);
}

fn game() -> Game {
    let g = Game::with(&CARDS, READING, Profile::EXACT);
    assert!(g.t.can(Capability::LeftBattlefield));
    g
}

#[test]
fn a_land_sacrificed_to_its_own_cost_turns_revolt_on_until_the_turn_ends() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    // Nothing has left the battlefield: revolt is off.
    assert!(!rebel_gains(&mut g, me));

    let fetch = g.give(me, "Test Fetch", Zone::Battlefield);
    g.pick(Opt::Activate {
        slot: fetch,
        ability: ObjectAbility::own(0),
    });
    assert_eq!(g.s.object(fetch).zone(), Zone::Graveyard);
    assert!(revolt(&g, me));
    assert!(!revolt(&g, them));
    g.pass_both();
    assert!(rebel_gains(&mut g, me));
    assert_eq!(g.s.check_invariants(&g.t), Ok(()));

    // The next turn begins with nothing having left.
    next_main(&mut g, them);
    assert!(!revolt(&g, me));
    assert!(!rebel_gains(&mut g, them));
}

#[test]
fn a_bounced_an_exiled_and_a_token_permanent_each_turn_revolt_on() {
    let mut g = game();
    let me = g.me;
    let bear = g.give(me, "Test Bear", Zone::Battlefield);
    cast_from_library(&mut g, me, "Test Bounce", Some(bear));
    assert_eq!(g.s.object(bear).zone(), Zone::Hand);
    assert!(rebel_gains(&mut g, me));

    let mut g = game();
    let me = g.me;
    let bear = g.give(me, "Test Bear", Zone::Battlefield);
    cast_from_library(&mut g, me, "Test Banish", Some(bear));
    assert_eq!(g.s.object(bear).zone(), Zone::Exile);
    assert!(rebel_gains(&mut g, me));

    // A token returned to a hand leaves the battlefield before it ceases to exist.
    let mut g = game();
    let me = g.me;
    cast_from_library(&mut g, me, "Test Fabricate", None);
    let token = crate::fixture_slots(g.s.zone(ZoneKey::Of(me, Zone::Battlefield)))
        .find(|&slot| g.s.object(slot).is_token())
        .expect("the Servo token");
    assert!(!revolt(&g, me));
    cast_from_library(&mut g, me, "Test Bounce", Some(token));
    assert!(revolt(&g, me));
    assert!(rebel_gains(&mut g, me));
    assert_eq!(g.s.check_invariants(&g.t), Ok(()));
}

#[test]
fn a_permanent_an_opponent_controlled_leaving_turns_on_only_their_revolt() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let bear = g.give(them, "Test Bear", Zone::Battlefield);
    cast_from_library(&mut g, me, "Test Bounce", Some(bear));
    assert_eq!(g.s.object(bear).zone(), Zone::Hand);
    assert!(revolt(&g, them));
    assert!(!revolt(&g, me));
    assert!(!rebel_gains(&mut g, me));
}

#[test]
fn a_permanent_phasing_out_does_not_turn_revolt_on() {
    let mut g = game();
    let me = g.me;
    let bear = g.give(me, "Test Bear", Zone::Battlefield);
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    g.s.phase_out(&g.t, g.s.permanents_in(Bitboard::single(bear)))
        .unwrap();
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
    assert_eq!(g.s.phased_out(), Bitboard::single(bear));
    assert!(!revolt(&g, me));
    assert!(!rebel_gains(&mut g, me));
}

#[test]
fn revolt_is_not_kept_in_a_game_with_no_card_that_reads_it() {
    let mut g = Game::with(&CARDS, NOT_READING, Profile::EXACT);
    let me = g.me;
    assert!(!g.t.can(Capability::LeftBattlefield));
    let bear = g.give(me, "Test Bear", Zone::Battlefield);
    cast_from_library(&mut g, me, "Test Banish", Some(bear));
    assert_eq!(g.s.object(bear).zone(), Zone::Exile);
    assert!(!revolt(&g, me));
}

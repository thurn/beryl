//! Station ([`Ability::station`]) and the station symbol ([`LayerSpec::stationed`]) with
//! test-only cards: what the tapped creature's power puts on the Spacecraft, and what it is at
//! and below its threshold.

use vellum_card::prelude::*;

use super::LAND;
use super::cast::Game;
use crate::facade::ids::Slot;
use crate::facade::state::CounterKind;
use crate::facade::{CardTable, DecisionKind, Decklist, Opt, Profile};
use vellum_card::ObjectAbility;

/// An artifact Spacecraft with "Station" and "6+ | Flying" as a 4/3.
static SHIP: CardDef = card(
    "Test Ship",
    &[Face {
        types: Types::ARTIFACT,
        abilities: &[
            Ability::station(),
            Ability::static_ability(&LayerSpec::stationed::<6>(&[
                Modification::AddTypes(Types::CREATURE),
                Modification::SetBasePt(&Amount::Fixed(4), &Amount::Fixed(3)),
                Modification::AddKeywords(Keywords::FLYING),
            ])),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// A vanilla 3/3.
static OX: CardDef = card(
    "Test Ox",
    &[Face {
        types: Types::CREATURE,
        power: Some(3),
        toughness: Some(3),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

/// A vanilla 0/1.
static WALL: CardDef = card(
    "Test Wall",
    &[Face {
        types: Types::CREATURE,
        power: Some(0),
        toughness: Some(1),
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &SHIP, &OX, &WALL]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Ship"),
    (4, "Test Ox"),
    (2, "Test Wall"),
];

const fn station(slot: Slot) -> Opt {
    Opt::Activate {
        slot,
        ability: ObjectAbility::own(0),
    }
}

/// Stations the Ship in `ship` with the creature in `with`, picked where the payment asks.
fn stations(g: &mut Game, ship: Slot, with: Slot) {
    g.pick(station(ship));
    let d = g.current();
    if d.kind == DecisionKind::ChooseObject {
        assert_eq!(d.prompt.purpose, Purpose::Station, "{d:?}");
        g.pick_object(with);
    }
    assert!(g.s.object(with).is_tapped());
    g.pass_both();
}

fn charge(g: &Game, slot: Slot) -> u8 {
    g.s.counters_of(slot, CounterKind::Charge)
}

fn is_creature(g: &mut Game, slot: Slot) -> bool {
    g.current();
    g.s.derived(slot).types.contains(Types::CREATURE)
}

#[test]
fn station_with_a_0_power_creature_adds_no_counters() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let ship = g.give(me, SHIP.name, Zone::Battlefield);
    let wall = g.give(me, WALL.name, Zone::Battlefield);
    stations(&mut g, ship, wall);
    assert_eq!(charge(&g, ship), 0);
}

#[test]
fn counters_past_the_threshold_make_a_4_3_flier() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let ship = g.give(me, SHIP.name, Zone::Battlefield);
    let first = g.give(me, OX.name, Zone::Battlefield);
    let second = g.give(me, OX.name, Zone::Battlefield);
    stations(&mut g, ship, first);
    assert_eq!(charge(&g, ship), 3);
    assert!(!is_creature(&mut g, ship), "below 6 it is no creature");
    stations(&mut g, ship, second);
    assert_eq!(charge(&g, ship), 6);
    assert!(is_creature(&mut g, ship));
    let derived = *g.s.derived(ship);
    assert!(derived.types.contains(Types::ARTIFACT));
    assert!(derived.keywords.contains(Keywords::FLYING));
    assert_eq!(g.s.power(&g.t, ship), 4);
    assert_eq!(g.s.toughness(&g.t, ship), 3);
}

#[test]
fn a_ship_that_became_a_creature_this_turn_can_attack_only_if_controlled_since_the_turn_began() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let ship = g.give(me, SHIP.name, Zone::Battlefield);
    g.s.board().set_sick(ship, true);
    let first = g.give(me, OX.name, Zone::Battlefield);
    let second = g.give(me, OX.name, Zone::Battlefield);
    stations(&mut g, ship, first);
    stations(&mut g, ship, second);
    assert!(is_creature(&mut g, ship));
    let refusal = crate::facade::combat::attack_refusal(
        crate::facade::Observation::new(&g.s, me),
        &g.t,
        ship,
    );
    assert!(refusal.is_some(), "a summoning-sick Ship can't attack");
}

#[test]
fn the_tapped_creatures_power_is_read_as_the_ability_resolves() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let ship = g.give(me, SHIP.name, Zone::Battlefield);
    let ox = g.give(me, OX.name, Zone::Battlefield);
    let _other = g.give(me, WALL.name, Zone::Battlefield);
    g.pick(station(ship));
    if g.current().kind == DecisionKind::ChooseObject {
        g.pick_object(ox);
    }
    // Pumped in response, with two +1/+1 counters.
    g.s.board()
        .set_counters(ox, CounterKind::PlusOne, 2)
        .unwrap();
    g.pass_both();
    assert_eq!(charge(&g, ship), 5);
}

#[test]
fn a_tapped_creature_that_left_is_read_as_it_last_existed() {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    let ship = g.give(me, SHIP.name, Zone::Battlefield);
    let ox = g.give(me, OX.name, Zone::Battlefield);
    g.s.board()
        .set_counters(ox, CounterKind::PlusOne, 1)
        .unwrap();
    g.pick(station(ship));
    crate::facade::replacement::event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        ox,
        Zone::Graveyard,
        crate::facade::replacement::event::Reason::Effect,
    )
    .unwrap();
    g.pass_both();
    assert_eq!(
        charge(&g, ship),
        4,
        "its power as it left, with its counter"
    );
}

#[test]
fn station_renders_its_keyword_and_symbol() {
    assert_eq!(
        vellum_card::render::render_face(&SHIP, vellum_card::FaceIx::FRONT),
        "Station\n6+ | Flying"
    );
}

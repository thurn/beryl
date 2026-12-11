//! Reconfigure (CR 702.151): an Equipment creature that attaches to another creature with one
//! of its abilities and stops being a creature until it becomes unattached, and the rules that
//! keep or end that.

use vellum_card::prelude::*;

use super::LAND;
use super::cast::{Game, index_of};
use crate::facade::card::ObjectAbility;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::Sink;
use crate::facade::state::{Continuous, Duration, LayerChange};
use crate::facade::zone::Place;
use crate::facade::{CardTable, DecisionKind, Opt, Profile};

/// A 1/1 Equipment Cat creature: "Equipped creature gets +1/+1." and "Reconfigure {1}".
static RECONFIGURER: CardDef = card(
    "Test Reconfigurer",
    &[Face::EMPTY
        .cost(mana("{1}"))
        .types(Types::ARTIFACT.union(Types::CREATURE))
        .subtypes(Subtypes::of(&[Subtype::Equipment, Subtype::Cat]))
        .power_toughness(1, 1)
        .abilities(&[
            Ability::static_ability(&LayerSpec {
                affected: Objects::AttachedTo,
                condition: None,
                modifications: &[Modification::ModifyPt(1, 1)],
            }),
            Ability::reconfigure_attach(mana("{1}")),
            Ability::reconfigure_unattach(mana("{1}")),
        ])],
);

/// A 2/2 creature.
static BEAR: CardDef = card(
    "Test Bear",
    &[Face::EMPTY
        .cost(mana("{1}"))
        .types(Types::CREATURE)
        .power_toughness(2, 2)],
);

/// An Equipment that is no creature: "Equipped creature gets +1/+1." and "Equip {1}".
static CLAMP: CardDef = card(
    "Test Clamp",
    &[Face::EMPTY
        .cost(mana("{1}"))
        .types(Types::ARTIFACT)
        .subtypes(Subtypes::of(&[Subtype::Equipment]))
        .abilities(&[
            Ability::static_ability(&LayerSpec {
                affected: Objects::AttachedTo,
                condition: None,
                modifications: &[Modification::ModifyPt(1, 1)],
            }),
            Ability::equip(mana("{1}")),
        ])],
);

/// An Aura with "Enchant creature".
static AURA: CardDef = card(
    "Test Aura",
    &[Face::EMPTY
        .cost(mana("{1}"))
        .types(Types::ENCHANTMENT)
        .subtypes(Subtypes::of(&[Subtype::Aura]))
        .abilities(&[Ability::spell().targeting(&[TargetSpec::permanent(creature())])])],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &RECONFIGURER, &BEAR, &CLAMP, &AURA]);

fn game() -> Game {
    let mut g = Game::with(
        &CARDS,
        &[
            (12, LAND.name),
            (2, RECONFIGURER.name),
            (2, BEAR.name),
            (1, CLAMP.name),
            (1, AURA.name),
        ],
        Profile::EXACT,
    );
    for _ in 0..4 {
        g.give(g.me, LAND.name, Zone::Battlefield);
    }
    g
}

const ATTACH: u8 = 1;
const UNATTACH: u8 = 2;

fn ability(slot: Slot, i: u8) -> Opt {
    Opt::Activate {
        slot,
        ability: ObjectAbility::own(i),
    }
}

fn offers(g: &mut Game, slot: Slot, i: u8) -> bool {
    let d = g.current();
    d.kind == DecisionKind::Priority && index_of(&d, ability(slot, i)).is_some()
}

/// Activates reconfigure's first ability of `gear`, targeting `host` where there is a choice,
/// and resolves it.
fn reconfigure(g: &mut Game, gear: Slot, host: Slot) {
    g.pick(ability(gear, ATTACH));
    if g.current().kind == DecisionKind::Target {
        g.pick_object(host);
    }
    g.pass_both();
    g.decide();
}

fn unattach(g: &mut Game, gear: Slot) {
    g.pick(ability(gear, UNATTACH));
    g.pass_both();
    g.decide();
}

fn is_creature(g: &mut Game, slot: Slot) -> bool {
    g.current();
    g.s.derived(slot).types.contains(Types::CREATURE)
}

fn is_cat(g: &mut Game, slot: Slot) -> bool {
    g.current();
    g.s.derived(slot)
        .subtypes
        .contains(g.t.subtypes(), Subtype::Cat)
}

fn pt(g: &mut Game, slot: Slot) -> (i64, i64) {
    use vellum_kernel::Number as _;
    g.current();
    let d = g.s.derived(slot);
    (d.power.to_i64(), d.toughness.to_i64())
}

fn host_of(g: &Game, slot: Slot) -> Option<Slot> {
    g.s.object(slot).attached_to()
}

/// Starts an effect that makes the permanent in `slot` an artifact creature, as March of the
/// Machines does, with the next timestamp.
fn make_creature(g: &mut Game, slot: Slot) {
    let permanent = g.s.permanent_at(slot).unwrap();
    let source = g.s.card_really_is(slot);
    let change = Continuous::Layer(permanent, LayerChange::AddTypes(Types::CREATURE));
    g.s.start_effect(source, change, Duration::EndOfTurn)
        .unwrap();
}

#[test]
fn reconfiguring_onto_a_creature_makes_it_a_noncreature_equipment_without_its_creature_types() {
    let mut g = game();
    let gear = g.give(g.me, RECONFIGURER.name, Zone::Battlefield);
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    assert!(is_creature(&mut g, gear) && is_cat(&mut g, gear));
    reconfigure(&mut g, gear, bear);
    assert_eq!(host_of(&g, gear), Some(bear));
    assert!(!is_creature(&mut g, gear), "CR 702.151b: not a creature");
    assert!(!is_cat(&mut g, gear), "a creature type goes with the type");
    assert_eq!(pt(&mut g, bear), (3, 3));
}

#[test]
fn unattaching_makes_it_a_creature_that_can_attack_when_under_control_since_the_turn_began() {
    let mut g = game();
    let gear = g.give(g.me, RECONFIGURER.name, Zone::Battlefield);
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    assert!(
        !offers(&mut g, gear, UNATTACH),
        "not offered while unattached"
    );
    reconfigure(&mut g, gear, bear);
    assert!(offers(&mut g, gear, UNATTACH));
    unattach(&mut g, gear);
    assert_eq!(host_of(&g, gear), None);
    assert!(is_creature(&mut g, gear) && is_cat(&mut g, gear));
    assert_eq!(pt(&mut g, bear), (2, 2));
    // CR 302.6: it has been under its controller's control since the turn began.
    g.at(g.me, TurnStep::BeginningOfCombat);
    loop {
        let d = g.decide();
        if d.kind == DecisionKind::Attacker {
            let c = index_of(&d, Opt::attack(gear)).expect("offered as an attacker");
            g.choose(c);
            break;
        }
        g.choose(crate::facade::Choice(0));
    }
    assert!(g.s.object(gear).is_attacking());
}

#[test]
fn it_cannot_reconfigure_onto_itself() {
    let mut g = game();
    let gear = g.give(g.me, RECONFIGURER.name, Zone::Battlefield);
    assert!(
        !offers(&mut g, gear, ATTACH),
        "no other creature to target: CR 301.5c, an Equipment can't equip itself"
    );
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    assert!(offers(&mut g, gear, ATTACH));
    reconfigure(&mut g, gear, bear);
    assert_eq!(host_of(&g, gear), Some(bear));
}

#[test]
fn a_tapped_equipment_reconfigures_and_stays_tapped() {
    let mut g = game();
    let gear = g.give(g.me, RECONFIGURER.name, Zone::Battlefield);
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    g.s.board().set_tapped(gear, true);
    assert!(offers(&mut g, gear, ATTACH));
    reconfigure(&mut g, gear, bear);
    assert_eq!(host_of(&g, gear), Some(bear));
    assert!(
        g.s.object(gear).is_tapped(),
        "becoming attached doesn't untap it"
    );
    unattach(&mut g, gear);
    assert!(g.s.object(gear).is_tapped());
}

#[test]
fn losing_its_abilities_while_attached_keeps_it_a_noncreature() {
    let mut g = game();
    let gear = g.give(g.me, RECONFIGURER.name, Zone::Battlefield);
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    reconfigure(&mut g, gear, bear);
    let permanent = g.s.permanent_at(gear).unwrap();
    let source = g.s.card_really_is(bear);
    let change = Continuous::Layer(permanent, LayerChange::LoseAllAbilities);
    g.s.start_effect(source, change, Duration::EndOfTurn)
        .unwrap();
    g.decide();
    assert_eq!(host_of(&g, gear), Some(bear));
    assert!(!is_creature(&mut g, gear));
}

#[test]
fn becoming_a_creature_after_it_attached_unattaches_it_but_before_does_not() {
    let mut g = game();
    let early = g.give(g.me, RECONFIGURER.name, Zone::Battlefield);
    let late = g.give(g.me, RECONFIGURER.name, Zone::Battlefield);
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    let other_bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    // An earlier effect loses to the later reconfigure effect by timestamp (CR 613.7).
    make_creature(&mut g, early);
    reconfigure(&mut g, early, bear);
    assert_eq!(host_of(&g, early), Some(bear));
    assert!(!is_creature(&mut g, early));
    // A later one wins, and an Equipment that is a creature becomes unattached (CR 704.5n).
    reconfigure(&mut g, late, other_bear);
    assert_eq!(host_of(&g, late), Some(other_bear));
    make_creature(&mut g, late);
    g.decide();
    assert_eq!(host_of(&g, late), None);
    assert!(is_creature(&mut g, late));
    assert_eq!(host_of(&g, early), Some(bear));
}

#[test]
fn it_is_a_creature_again_when_the_creature_it_equips_leaves() {
    let mut g = game();
    let gear = g.give(g.me, RECONFIGURER.name, Zone::Battlefield);
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    reconfigure(&mut g, gear, bear);
    g.s.move_object(&mut Sink::off(), bear, Zone::Graveyard, Place::Top)
        .unwrap();
    g.decide();
    assert_eq!(host_of(&g, gear), None);
    assert!(is_creature(&mut g, gear) && is_cat(&mut g, gear));
}

#[test]
fn auras_and_equipment_on_it_fall_off_as_it_stops_being_a_creature() {
    let mut g = game();
    let gear = g.give(g.me, RECONFIGURER.name, Zone::Battlefield);
    let bear = g.give(g.me, BEAR.name, Zone::Battlefield);
    let clamp = g.give(g.me, CLAMP.name, Zone::Battlefield);
    let aura = g.give(g.me, AURA.name, Zone::Battlefield);
    let on_gear = g.s.permanent_at(gear).unwrap();
    for attachment in [clamp, aura] {
        let attachment = g.s.permanent_at(attachment).unwrap();
        g.s.attach(attachment, on_gear);
    }
    assert_eq!(pt(&mut g, gear), (2, 2));
    reconfigure(&mut g, gear, bear);
    assert_eq!(host_of(&g, gear), Some(bear));
    // CR 704.5n: the Equipment stays on the battlefield, unattached. CR 704.5m: the Aura,
    // attached to an illegal object, goes to its owner's graveyard.
    assert_eq!(host_of(&g, clamp), None);
    assert_eq!(g.s.object(clamp).zone(), Zone::Battlefield);
    assert_eq!(g.s.object(aura).zone(), Zone::Graveyard);
}

#[test]
fn neither_of_reconfigures_abilities_is_an_equip_ability() {
    let abilities = RECONFIGURER.faces[0].abilities;
    let (attach, unattach) = (
        abilities[usize::from(ATTACH)],
        abilities[usize::from(UNATTACH)],
    );
    assert!(attach.is_reconfigure() && !attach.is_equip());
    assert!(unattach.is_reconfigure() && !unattach.is_equip());
    assert!(CLAMP.faces[0].abilities[1].is_equip());
}

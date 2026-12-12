//! Battles ([CR 310]) with test-only cards: a Siege enters with defense counters and an
//! opponent as its protector, its controller attacks it, only its protector's creatures block
//! for it, damage removes its defense counters, and its last counter exiles it and offers its
//! back face as a free cast.
//!
//! [CR 310]: https://yawgatog.com/resources/magic-rules/#R310

use vellum_card::card_with_shape;
use vellum_card::definition::Shape;
use vellum_card::effect::build::deal_damage_to_any_target;

use super::LAND;
use super::cast::{Game, cast};
use super::countdowns::settle;
use crate::facade::card::{
    Ability, CardDef, Face, FaceIx, Keywords, ManaCost, Subtype, Subtypes, TargetSpec, Types,
};
use crate::facade::ids::Slot;
use crate::facade::replacement::event::{self, Reason};
use crate::facade::state::{AttackTarget, CounterKind, Zone};
use crate::facade::zone::Place;
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Opt, Profile};

/// A {3}{G} Battle — Siege with defense 3, whose back face is a 4/4 creature.
static SIEGE: CardDef = card_with_shape(
    "Test Siege",
    Shape::Transforming,
    &[
        Face::EMPTY
            .named("Test Siege")
            .cost(ManaCost::new(3, [0, 0, 0, 0, 1, 0]))
            .types(Types::BATTLE)
            .subtypes(Subtypes::of(&[Subtype::Siege]))
            .defense(3)
            .abilities(&[Ability::siege()])
            .for_shape(Shape::Transforming, FaceIx::FRONT),
        Face::EMPTY
            .named("Test Awakened Siege")
            .types(Types::CREATURE)
            .power_toughness(4, 4)
            .for_shape(Shape::Transforming, FaceIx::BACK),
    ],
);

/// The face of a creature with no mana cost, power and toughness `power` and `keywords`.
const fn creature(name: &'static str, power: i8, keywords: Keywords) -> Face {
    Face::EMPTY
        .named(name)
        .cost(ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(power, power)
        .keywords(keywords)
}

static OGRE: CardDef = vellum_card::card("Test Ogre", &[creature("Test Ogre", 3, Keywords::NONE)]);
static BEAR: CardDef = vellum_card::card("Test Bear", &[creature("Test Bear", 2, Keywords::NONE)]);
static WURM: CardDef =
    vellum_card::card("Test Wurm", &[creature("Test Wurm", 5, Keywords::TRAMPLE)]);
static CLERIC: CardDef = vellum_card::card(
    "Test Cleric",
    &[creature("Test Cleric", 2, Keywords::LIFELINK)],
);

/// A planeswalker with loyalty 3 and no abilities, so an attacker has a choice of targets.
static WALKER: CardDef = vellum_card::card(
    "Test Walker",
    &[Face::EMPTY.types(Types::PLANESWALKER).loyalty(3)],
);

/// {0}: "This spell deals 2 damage to any target."
static SHOCK: CardDef = vellum_card::card(
    "Test Shock",
    &[Face::EMPTY
        .cost(ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .target(&const { TargetSpec::any_target() })
            .effect(&const { deal_damage_to_any_target(2) })])],
);

static CARDS: CardTable =
    CardTable::new(&[&LAND, &SIEGE, &OGRE, &BEAR, &WURM, &CLERIC, &WALKER, &SHOCK]);

const DECK: &Decklist = &[
    (20, LAND.name),
    (2, SIEGE.name),
    (2, OGRE.name),
    (2, BEAR.name),
    (2, WURM.name),
    (2, CLERIC.name),
    (2, WALKER.name),
    (4, SHOCK.name),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

/// Puts the starting player's Siege onto the battlefield from their hand as an effect does,
/// so it enters as any permanent does.
fn siege(g: &mut Game) -> Slot {
    let slot = g.give(g.me, SIEGE.name, Zone::Hand);
    event::move_one(
        &mut g.s,
        &g.t,
        &mut g.x.events,
        slot,
        Zone::Battlefield,
        Reason::Effect,
    )
    .unwrap();
    slot
}

/// Passes priority until a decision of `kind` comes up.
fn until(g: &mut Game, kind: DecisionKind) {
    for _ in 0..40 {
        let d = g.decide();
        if d.kind == kind {
            return;
        }
        assert_eq!(d.kind, DecisionKind::Priority, "{d:?} before {kind:?}");
        g.pick(Opt::Pass);
    }
    panic!("no {kind:?} decision");
}

/// Declares `attacker` attacking `target`, then finishes declaring attackers.
fn attack(g: &mut Game, attacker: Slot, target: Slot) {
    until(g, DecisionKind::Attacker);
    g.pick(Opt::attack(attacker));
    g.pick(Opt::Defender(Some(target)));
    if g.decide().kind == DecisionKind::Attacker {
        g.pick(Opt::Done);
    }
}

fn defense(g: &Game, slot: Slot) -> u8 {
    g.s.counters_of(slot, CounterKind::Defense)
}

fn zone(g: &Game, slot: Slot) -> Zone {
    g.s.object(slot).zone()
}

/// Lets combat finish with no blocks, then lets the stack resolve.
fn no_blocks(g: &mut Game) {
    if g.decide().kind == DecisionKind::Blocker {
        g.pick(Opt::Done);
    }
}

/// CR 310.4b and 310.12a: a Siege enters with its printed defense in defense counters, and
/// its controller chooses an opponent to protect it.
#[test]
fn a_siege_enters_with_defense_and_an_opponent_as_its_protector() {
    let mut g = game();
    let slot = siege(&mut g);
    assert_eq!(defense(&g, slot), 3);
    assert_eq!(g.s.protector(slot), Some(g.them));
}

/// CR 310.9b: a Siege can be attacked by its own controller, and the protector blocks for it,
/// as the protector's creatures are the only ones that can.
#[test]
fn its_controller_attacks_it_and_only_the_protector_blocks() {
    let mut g = game();
    let slot = siege(&mut g);
    let ogre = g.give(g.me, OGRE.name, Zone::Battlefield);
    let own = g.give(g.me, BEAR.name, Zone::Battlefield);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    attack(&mut g, ogre, slot);
    assert_eq!(
        g.s.object(ogre).attack_target(),
        Some(AttackTarget::Battle(slot))
    );
    // "Defending player" means the battle's protector (CR 506.2).
    assert_eq!(g.s.defending_player(ogre), Some(g.them));
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::Blocker, "{d:?}");
    let options: Vec<Opt> = (0..d.len())
        .filter_map(|i| d.candidates.option(Choice(i as u16)))
        .collect();
    assert!(!options.contains(&Opt::Block(own)), "{options:?}");
    g.pick(Opt::Block(bear));
    settle(&mut g);
    until(&mut g, DecisionKind::Priority);
    while g.s.turn().step() != crate::facade::TurnStep::PostcombatMain {
        g.pick(Opt::Pass);
    }
    assert_eq!(defense(&g, slot), 3);
    assert_eq!(zone(&g, slot), Zone::Battlefield);
}

/// CR 310.9b: "A battle's protector can never attack it."
#[test]
fn a_player_cannot_attack_a_battle_they_protect() {
    let mut g = game();
    let slot = siege(&mut g);
    let walker = g.give(g.me, WALKER.name, Zone::Battlefield);
    let ogre = g.give(g.them, OGRE.name, Zone::Battlefield);
    g.main(g.them);
    until(&mut g, DecisionKind::Attacker);
    g.pick(Opt::attack(ogre));
    let d = g.decide();
    assert_eq!(d.kind, DecisionKind::AttackTarget, "{d:?}");
    let options: Vec<Opt> = (0..d.len())
        .filter_map(|i| d.candidates.option(Choice(i as u16)))
        .collect();
    assert!(
        options.contains(&Opt::Defender(Some(walker))),
        "{options:?}"
    );
    assert!(!options.contains(&Opt::Defender(Some(slot))), "{options:?}");
}

/// CR 120.3h: damage dealt to a battle removes that many defense counters from it.
#[test]
fn damage_removes_defense_counters() {
    let mut g = game();
    let slot = siege(&mut g);
    let shock = g.give(g.them, SHOCK.name, Zone::Hand);
    g.main(g.them);
    g.pick(cast(shock));
    g.pick(Opt::Object(slot));
    settle(&mut g);
    assert_eq!(defense(&g, slot), 1);
    assert_eq!(zone(&g, slot), Zone::Battlefield);
}

/// CR 310.7: a Siege with no defense stays on the battlefield while its defeated trigger has
/// not left the stack; CR 310.12b: the trigger exiles it, and its controller may decline the
/// cast, which leaves the card in exile.
#[test]
fn the_last_counter_exiles_it_and_its_controller_may_decline_the_cast() {
    let mut g = game();
    let slot = siege(&mut g);
    let ogre = g.give(g.me, OGRE.name, Zone::Battlefield);
    attack(&mut g, ogre, slot);
    no_blocks(&mut g);
    // The trigger is waiting or on the stack, and the Siege is still on the battlefield.
    let d = g.decide();
    if d.kind == DecisionKind::Priority {
        assert_eq!(defense(&g, slot), 0);
        assert_eq!(zone(&g, slot), Zone::Battlefield);
    }
    // The resolution is replayed from its start with the answer, so the exile shows only
    // once the offer is answered.
    until(&mut g, DecisionKind::CastOffer);
    g.pick(Opt::Pass);
    settle(&mut g);
    assert_eq!(zone(&g, slot), Zone::Exile);
}

#[test]
fn its_controller_casts_its_back_face_for_free() {
    let mut g = game();
    let slot = siege(&mut g);
    let ogre = g.give(g.me, OGRE.name, Zone::Battlefield);
    attack(&mut g, ogre, slot);
    no_blocks(&mut g);
    until(&mut g, DecisionKind::CastOffer);
    g.pick(Opt::Cast {
        slot,
        face: FaceIx::BACK,
        costs: crate::facade::card::Castings::NONE,
    });
    settle(&mut g);
    assert_eq!(zone(&g, slot), Zone::Battlefield);
    assert_eq!(g.s.definition_name(&g.t, slot), SIEGE.name);
    assert!(g.s.types(&g.t, slot).contains(Types::CREATURE));
}

/// CR 310.7: a Siege with no defense that is the source of no trigger goes to its owner's
/// graveyard, as when its counters went away without being removed.
#[test]
fn a_siege_with_no_defense_and_no_trigger_goes_to_the_graveyard() {
    let mut g = game();
    let slot = siege(&mut g);
    g.s.board()
        .set_counters(slot, CounterKind::Defense, 0)
        .unwrap();
    let _ = g.decide();
    assert_eq!(zone(&g, slot), Zone::Graveyard);
}

/// CR 702.19c: a trampler blocked by the protector's creature assigns the rest of its damage
/// to the battle it attacks.
#[test]
fn trample_assigns_its_excess_damage_to_the_battle() {
    let mut g = game();
    let slot = siege(&mut g);
    let wurm = g.give(g.me, WURM.name, Zone::Battlefield);
    let bear = g.give(g.them, BEAR.name, Zone::Battlefield);
    attack(&mut g, wurm, slot);
    g.pick(Opt::Block(bear));
    until(&mut g, DecisionKind::CastOffer);
    g.pick(Opt::Pass);
    settle(&mut g);
    assert_eq!(zone(&g, bear), Zone::Graveyard);
    assert_eq!(zone(&g, slot), Zone::Exile);
}

/// CR 702.15b: damage a lifelinker deals to a battle gains its controller that much life.
#[test]
fn lifelink_damage_to_a_battle_gains_life() {
    let mut g = game();
    let slot = siege(&mut g);
    let cleric = g.give(g.me, CLERIC.name, Zone::Battlefield);
    attack(&mut g, cleric, slot);
    no_blocks(&mut g);
    while g.s.turn().step() != crate::facade::TurnStep::PostcombatMain {
        g.pick(Opt::Pass);
    }
    assert_eq!(defense(&g, slot), 1);
    assert_eq!(g.s.player(g.me).life(), 22);
    assert_eq!(g.s.player(g.them).life(), 20);
}

/// CR 506.4: a battle that leaves the battlefield leaves combat, and its attackers go on
/// attacking nothing, with no defending player.
#[test]
fn a_battle_that_leaves_combat_leaves_its_attackers_attacking_nothing() {
    let mut g = game();
    let slot = siege(&mut g);
    let ogre = g.give(g.me, OGRE.name, Zone::Battlefield);
    attack(&mut g, ogre, slot);
    g.s.move_object(
        &mut crate::facade::replacement::event::Sink::off(),
        slot,
        Zone::Graveyard,
        Place::Top,
    )
    .unwrap();
    let _ = g.decide();
    assert_eq!(
        g.s.object(ogre).attack_target(),
        Some(AttackTarget::Removed)
    );
    assert_eq!(g.s.defending_player(ogre), None);
}

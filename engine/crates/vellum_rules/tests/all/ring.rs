//! The Ring tempts you (CR 701.54): each temptation gives or levels up the emblem named The
//! Ring and makes a creature its holder chooses their Ring-bearer. Test-only cards say "The
//! Ring tempts you." for no mana, "Whenever the Ring tempts you, you gain 1 life.", "Gain
//! control of target creature.", "Create a token that's a copy of target creature.", "If the
//! Ring has tempted you two or more times this game, you gain 5 life." and "Sacrifice this
//! creature: The Ring tempts you."

use vellum_card::designations::RING_LEVELS;
use vellum_card::effect::build::{
    create_copy, gain_life, if_then, modify, ring_tempts, target, you,
};
use vellum_card::{Condition, Cost, CostPart, Duration, Modification, Players, Supertypes};

use super::LAND;
use super::cast::{BEAR, Game, cast};
use crate::facade::card::{
    Ability, CardDef, Face, Purpose, Subject, TargetSpec, Trigger, TriggerEvent, Types,
};
use crate::facade::decision::Opt;
use crate::facade::filter::Filter;
use crate::facade::ids::{Seat, Slot};
use crate::facade::state::{TurnStep, Zone, ZoneKey};
use crate::facade::{CardTable, Choice, DecisionKind, Decklist, Profile};

static TEMPT: CardDef = vellum_card::definition::card(
    "Test Temptation",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&ring_tempts(you()))])],
)
.creating(&RING_LEVELS);

/// "Whenever the Ring tempts you, you gain 1 life."
static WATCHER: CardDef = vellum_card::definition::card(
    "Test Watcher",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ENCHANTMENT)
        .abilities(&[Ability::triggered(
            &Trigger::of(TriggerEvent::RingTempts, Subject::A(Filter::Any)).whose(Players::You),
        )
        .effect(&gain_life(you(), 1))])],
);

static STEAL: CardDef = vellum_card::definition::card(
    "Test Steal",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::permanent(Filter::Types(Types::CREATURE)))
            .effect(&modify(
                target(),
                &[Modification::Control],
                Duration::Indefinite,
            ))])],
);

static MIRROR: CardDef = vellum_card::definition::card(
    "Test Mirror",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::permanent(Filter::Types(Types::CREATURE)))
            .effect(&create_copy(you(), target()))])],
);

/// "If the Ring has tempted you two or more times this game, you gain 5 life."
static ELDER: CardDef = vellum_card::definition::card(
    "Test Elder",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&if_then(
            Condition::RingTempted {
                players: Players::You,
                at_least: 2,
            },
            &gain_life(you(), 5),
        ))])],
);

/// A 1/1: "Sacrifice this creature: The Ring tempts you."
static MARTYR: CardDef = vellum_card::definition::card(
    "Test Martyr",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(1, 1)
        .abilities(&[
            Ability::activated(Cost::of_parts(&[CostPart::SACRIFICE])).effect(&ring_tempts(you()))
        ])],
)
.creating(&RING_LEVELS);

/// A 3/3, with greater power than the Bear.
static OGRE: CardDef = vellum_card::definition::card(
    "Test Ogre",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(3, 3)],
);

/// A 0/4, which survives blocking the Bear.
static WALL: CardDef = vellum_card::definition::card(
    "Test Wall",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(0, 4)],
);

static CARDS: CardTable = CardTable::new(&[
    &LAND, &BEAR, &TEMPT, &WATCHER, &STEAL, &MIRROR, &ELDER, &MARTYR, &OGRE, &WALL,
]);
const DECK: &Decklist = &[
    (30, LAND.name),
    (6, BEAR.name),
    (12, TEMPT.name),
    (1, WATCHER.name),
    (2, STEAL.name),
    (1, MIRROR.name),
    (3, ELDER.name),
    (1, MARTYR.name),
    (2, OGRE.name),
    (1, WALL.name),
];

/// A game of test decks. Each player holds a land they never play, so each of their main
/// phases asks them something.
fn game() -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    for player in [g.me, g.them] {
        g.give(player, LAND.name, Zone::Hand);
    }
    g
}

/// Resolves everything waiting and on the stack, choosing `bearer` whenever the Ring asks for
/// a Ring-bearer and the first answer to anything else.
fn resolve_all(g: &mut Game, bearer: Option<Slot>) {
    while !g.s.stack().is_empty() || !g.s.triggers().is_empty() {
        let d = g.decide();
        match bearer {
            Some(slot) if d.prompt.purpose == Purpose::RingBearer => g.pick_object(slot),
            _ => g.choose(Choice(0)),
        }
    }
}

/// `player` casts `card` in their own main phase, with targets `targets` where it has them,
/// and it resolves.
fn cast_now(g: &mut Game, player: Seat, card: &CardDef, bearer: Option<Slot>) {
    g.main(player);
    let slot = g.give(player, card.name, Zone::Hand);
    g.pick(cast(slot));
    resolve_all(g, bearer);
}

/// The Ring tempts `player`, who chooses `bearer` if asked.
fn tempt(g: &mut Game, player: Seat, bearer: Option<Slot>) {
    cast_now(g, player, &TEMPT, bearer);
}

/// `player` casts a one-target sorcery at `target`.
fn cast_at(g: &mut Game, player: Seat, card: &CardDef, target: Slot) {
    g.main(player);
    let slot = g.give(player, card.name, Zone::Hand);
    g.pick(cast(slot));
    if g.decide().kind == DecisionKind::Target {
        g.pick_object(target);
    }
    resolve_all(g, None);
}

/// The emblems named The Ring `player` has.
fn rings(g: &Game, player: Seat) -> usize {
    (g.s.player(player).emblems().iter())
        .filter(|&&card| g.t.ring_level_of(card).is_some())
        .count()
}

fn is_legendary(g: &mut Game, slot: Slot) -> bool {
    refresh(g);
    g.s.derived(slot).supertypes.contains(Supertypes::LEGENDARY)
}

/// Brings the layer results up to date with the permanents the test put on the battlefield.
fn refresh(g: &mut Game) {
    crate::facade::continuous::layers::refresh(&mut g.s, &g.t, &mut g.x.events).unwrap();
}

#[test]
fn the_ring_tempts_a_player_with_no_creature_and_still_triggers() {
    let mut g = game();
    let me = g.me;
    g.give(me, WATCHER.name, Zone::Battlefield);
    let life = g.s.player(me).life();
    tempt(&mut g, me, None);
    assert_eq!(
        g.s.ring_level(&g.t, me),
        1,
        "CR 701.54d: the emblem is still gained"
    );
    assert_eq!(g.s.ring_bearer(me), None);
    assert_eq!(
        g.s.player(me).life(),
        life + 1,
        "the Ring tempted them all the same"
    );
    tempt(&mut g, me, None);
    assert_eq!(g.s.ring_level(&g.t, me), 2);
    assert_eq!(
        rings(&g, me),
        1,
        "one emblem, which gained its next ability"
    );
    assert_eq!(g.s.player(me).life(), life + 2);
}

#[test]
fn the_ring_bearer_is_legendary_and_choosing_it_again_keeps_it() {
    let mut g = game();
    let me = g.me;
    let bear = g.give(me, BEAR.name, Zone::Battlefield);
    let other = g.give(me, OGRE.name, Zone::Battlefield);
    assert!(!is_legendary(&mut g, bear));
    tempt(&mut g, me, Some(bear));
    assert_eq!(g.s.ring_bearer(me), Some(bear));
    assert!(
        is_legendary(&mut g, bear),
        "CR 701.54c: your Ring-bearer is legendary"
    );
    assert!(!is_legendary(&mut g, other));
    tempt(&mut g, me, Some(bear));
    assert_eq!(
        g.s.ring_bearer(me),
        Some(bear),
        "the same creature, chosen again"
    );
    assert_eq!(g.s.ring_level(&g.t, me), 2);
}

#[test]
fn a_new_ring_bearer_replaces_the_old_one() {
    let mut g = game();
    let me = g.me;
    let bear = g.give(me, BEAR.name, Zone::Battlefield);
    let ogre = g.give(me, OGRE.name, Zone::Battlefield);
    tempt(&mut g, me, Some(bear));
    tempt(&mut g, me, Some(ogre));
    assert_eq!(g.s.ring_bearer(me), Some(ogre));
    assert!(
        !is_legendary(&mut g, bear),
        "the old Ring-bearer is no longer legendary"
    );
    assert!(is_legendary(&mut g, ogre));
}

/// CR 701.54a: it is the Ring-bearer "until ... another player gains control of it." Getting
/// it back does not make it the Ring-bearer again.
#[test]
fn a_control_change_ends_the_designation_for_good() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let bear = g.give(me, BEAR.name, Zone::Battlefield);
    tempt(&mut g, me, Some(bear));
    cast_at(&mut g, them, &STEAL, bear);
    assert_eq!(g.s.controller(bear), them);
    assert_eq!(g.s.ring_bearer(me), None);
    assert_eq!(
        g.s.ring_bearer(them),
        None,
        "it is no Ring-bearer of the new controller"
    );
    assert!(!is_legendary(&mut g, bear));
    cast_at(&mut g, me, &STEAL, bear);
    assert_eq!(g.s.controller(bear), me);
    assert_eq!(
        g.s.ring_bearer(me),
        None,
        "regaining control does not restore it"
    );
    assert!(!is_legendary(&mut g, bear));
}

/// Only the Ring-bearer of two namesakes is legendary, so the legend rule (CR 704.5j) leaves
/// both: it applies to two or more legendary permanents with the same name.
#[test]
fn a_ring_bearer_with_a_namesake_is_the_only_legendary_one() {
    let mut g = game();
    let me = g.me;
    let bears = [
        g.give(me, BEAR.name, Zone::Battlefield),
        g.give(me, BEAR.name, Zone::Battlefield),
    ];
    tempt(&mut g, me, Some(bears[0]));
    assert!(is_legendary(&mut g, bears[0]));
    assert!(!is_legendary(&mut g, bears[1]));
    let on_battlefield = g.s.zone(ZoneKey::Of(me, Zone::Battlefield));
    assert!(bears.iter().all(|&bear| on_battlefield.contains(bear)));
}

#[test]
fn a_creature_with_greater_power_cant_block_the_ring_bearer() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let bearer = g.give(me, BEAR.name, Zone::Battlefield);
    tempt(&mut g, me, Some(bearer));
    let ogre = g.give(them, OGRE.name, Zone::Battlefield);
    let bear = g.give(them, BEAR.name, Zone::Battlefield);
    let attacker = g.s.permanent_at(bearer).unwrap();
    g.s.declare_attacker(attacker, them);
    refresh(&mut g);
    let can_block = |blocker| crate::facade::combat::can_block(&g.s, &g.t, blocker, bearer);
    assert!(!can_block(ogre), "a 3/3 can't block a 2/2 Ring-bearer");
    assert!(can_block(bear), "a 2/2 has no greater power");
}

/// Passes until the active player declares attackers, then attacks the other player with
/// `attacker`.
fn attack(g: &mut Game, attacker: Slot) {
    while g.decide().kind != DecisionKind::Attacker {
        g.choose(Choice(0));
    }
    g.pick(Opt::attack(attacker));
    if g.decide().kind == DecisionKind::AttackTarget {
        g.pick(Opt::Defender(None));
    }
    if g.decide().kind == DecisionKind::Attacker {
        g.pick(Opt::Done);
    }
}

/// Passes to the next turn of `player`'s, passing everything on the way.
fn to_turn_of(g: &mut Game, player: Seat) {
    while g.s.turn().active() == player {
        g.decide();
        g.choose(Choice(0));
    }
    while g.s.turn().active() != player {
        g.decide();
        g.choose(Choice(0));
    }
}

#[test]
fn at_level_two_the_ring_bearer_loots_as_it_attacks() {
    let mut g = game();
    let me = g.me;
    let bearer = g.give(me, BEAR.name, Zone::Battlefield);
    tempt(&mut g, me, Some(bearer));
    tempt(&mut g, me, Some(bearer));
    to_turn_of(&mut g, me);
    let hand = g.s.zone(ZoneKey::Of(me, Zone::Hand)).count();
    let graveyard = g.s.zone(ZoneKey::Of(me, Zone::Graveyard)).count();
    attack(&mut g, bearer);
    resolve_all(&mut g, None);
    assert_eq!(
        g.s.zone(ZoneKey::Of(me, Zone::Hand)).count(),
        hand,
        "drew one, discarded one"
    );
    assert_eq!(
        g.s.zone(ZoneKey::Of(me, Zone::Graveyard)).count(),
        graveyard + 1
    );
}

#[test]
fn at_level_three_each_creature_blocking_the_ring_bearer_is_sacrificed_at_end_of_combat() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let bearer = g.give(me, BEAR.name, Zone::Battlefield);
    for _ in 0..3 {
        tempt(&mut g, me, Some(bearer));
    }
    let blocker = g.give(them, WALL.name, Zone::Battlefield);
    to_turn_of(&mut g, me);
    attack(&mut g, bearer);
    while g.decide().kind != DecisionKind::Blocker {
        g.choose(Choice(0));
    }
    g.pick(Opt::Block(blocker));
    if g.decide().kind == DecisionKind::BlockTarget {
        g.pick_object(bearer);
    }
    if g.decide().kind == DecisionKind::Blocker {
        g.pick(Opt::Done);
    }
    // The 0/4 survives the Bear's damage, so only the Ring's delayed ability takes it, as
    // combat ends.
    while g.s.turn().step() != TurnStep::PostcombatMain {
        g.decide();
        g.choose(Choice(0));
    }
    resolve_all(&mut g, None);
    let theirs = g.s.zone(ZoneKey::Of(them, Zone::Battlefield));
    assert!(!theirs.contains(blocker), "the blocker is sacrificed");
    assert_eq!(g.s.object(bearer).damage(), 0, "a 0/4 deals no damage");
    assert!(g.s.delayed().is_empty());
}

#[test]
fn at_level_four_combat_damage_to_a_player_makes_each_opponent_lose_3_life() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    let bearer = g.give(me, BEAR.name, Zone::Battlefield);
    for _ in 0..4 {
        tempt(&mut g, me, Some(bearer));
    }
    to_turn_of(&mut g, me);
    let life = g.s.player(them).life();
    attack(&mut g, bearer);
    while g.s.player(them).life() == life {
        g.decide();
        g.choose(Choice(0));
    }
    resolve_all(&mut g, None);
    assert_eq!(g.s.player(them).life(), life - 2 - 3);
}

#[test]
fn five_temptations_stay_at_level_four_and_count_for_the_condition() {
    let mut g = game();
    let me = g.me;
    let life = g.s.player(me).life();
    cast_now(&mut g, me, &ELDER, None);
    assert_eq!(g.s.player(me).life(), life, "never tempted");
    tempt(&mut g, me, None);
    cast_now(&mut g, me, &ELDER, None);
    assert_eq!(g.s.player(me).life(), life, "tempted once");
    for _ in 0..4 {
        tempt(&mut g, me, None);
    }
    assert_eq!(g.s.ring_level(&g.t, me), 4);
    assert_eq!(rings(&g, me), 1);
    cast_now(&mut g, me, &ELDER, None);
    assert_eq!(g.s.player(me).life(), life + 5);
}

/// CR 701.54b: "Being a Ring-bearer is not a copiable value."
#[test]
fn a_copy_of_the_ring_bearer_is_no_ring_bearer() {
    let mut g = game();
    let me = g.me;
    let bear = g.give(me, BEAR.name, Zone::Battlefield);
    tempt(&mut g, me, Some(bear));
    cast_at(&mut g, me, &MIRROR, bear);
    let copies: Vec<Slot> = (g.s.battlefield().iter().copied())
        .filter(|&slot| slot != bear && g.s.object(slot).is_token())
        .collect();
    assert_eq!(copies.len(), 1);
    assert_eq!(g.s.ring_bearer(me), Some(bear));
    assert!(
        !is_legendary(&mut g, copies[0]),
        "the copy is not legendary"
    );
}

/// A creature sacrificed to pay for the ability that makes the Ring tempt is gone before the
/// Ring-bearer is chosen.
#[test]
fn a_creature_sacrificed_as_a_cost_is_not_a_candidate() {
    let mut g = game();
    let me = g.me;
    let martyr = g.give(me, MARTYR.name, Zone::Battlefield);
    let bear = g.give(me, BEAR.name, Zone::Battlefield);
    g.main(me);
    let d = g.decide();
    let activate = (0..d.len())
        .map(|i| Choice(i as u16))
        .find(|&c| matches!(d.candidates.option(c), Some(Opt::Activate { slot, .. }) if slot == martyr))
        .expect("the Martyr's ability is offered");
    g.choose(activate);
    let mut asked = Vec::new();
    while !g.s.stack().is_empty() || !g.s.triggers().is_empty() {
        let d = g.decide();
        if d.prompt.purpose == Purpose::RingBearer {
            asked.extend((0..d.len()).filter_map(|i| d.candidates.object(Choice(i as u16))));
        }
        g.choose(Choice(0));
    }
    assert!(
        !asked.contains(&martyr),
        "the sacrificed creature is not offered"
    );
    assert_eq!(g.s.ring_bearer(me), Some(bear));
}

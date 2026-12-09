//! Flanking and bushido N, the keyword abilities that trigger on blocking pairs, each shown
//! with test cards: who triggers, how many times, and what the blocker and the blocked
//! creature get.

use vellum_card::continuous::{LayerSpec, Modification};
use vellum_card::effect::Players;
use vellum_card::phrases::creature_you_control;

use super::LAND;
use super::begin;
use super::events::{put, resolve_all};
use crate::facade::card::{Ability, CardDef, Face, Keywords, Objects, Types};
use crate::facade::filter::Filter;
use crate::facade::ids::Slot;
use crate::facade::replacement::event::Sink;
use crate::facade::state::{TurnStep, Zone};
use crate::facade::{CardTable, Decklist, GameTable, Profile, Scratch, Seat, State};
use vellum_kernel::format::Format;
use vellum_kernel::two_player::TwoPlayerSeat as _;

/// A creature card of the test pool, with its keywords, abilities and grants.
macro_rules! creature {
    ($name:expr, $power:expr, $toughness:expr, $keywords:expr, $abilities:expr $(,)?) => {
        creature!($name, $power, $toughness, $keywords, $abilities, &[])
    };
    ($name:expr, $power:expr, $toughness:expr, $keywords:expr, $abilities:expr, $grants:expr $(,)?) => {
        vellum_card::definition::card(
            $name,
            &[Face {
                types: Types::CREATURE,
                power: Some($power),
                toughness: Some($toughness),
                keywords: $keywords,
                abilities: $abilities,
                grants: $grants,
                has_mana_cost: true,
                ..Face::EMPTY
            }],
        )
    };
}

static CAVALRY: CardDef = creature!(
    "Test Cavalry",
    2,
    2,
    Keywords::FLANKING,
    &[Ability::flanking()],
);
/// Two instances of flanking, each of which triggers (CR 702.25b).
static DOUBLE_CAVALRY: CardDef = creature!(
    "Test Double Cavalry",
    2,
    3,
    Keywords::FLANKING,
    &[Ability::flanking(), Ability::flanking()],
);
static SAMURAI: CardDef = creature!("Test Samurai", 2, 2, Keywords::NONE, &[Ability::bushido(1)]);
/// Bushido 2 and bushido 1, each of which triggers (CR 702.45b).
static DOUBLE_SAMURAI: CardDef = creature!(
    "Test Double Samurai",
    1,
    1,
    Keywords::NONE,
    &[Ability::bushido(2), Ability::bushido(1)],
);
/// "Creatures you control have flanking": a grant of both of flanking's halves, as Jabari's
/// Banner gives them to one creature until end of turn.
static BANNER: CardDef = creature!(
    "Test Banner",
    0,
    4,
    Keywords::NONE,
    &[Ability::static_ability(&LayerSpec {
        affected: Objects::All {
            zone: Zone::Battlefield,
            filter: creature_you_control(),
        },
        condition: None,
        modifications: &[
            Modification::AddKeywords(Keywords::FLANKING),
            Modification::grant(0),
        ],
    })],
    &[Ability::flanking()],
);
/// "Creatures your opponents control lose all abilities", so a blocker loses its flanking.
static SILENCER: CardDef = creature!(
    "Test Silencer",
    0,
    4,
    Keywords::NONE,
    &[Ability::static_ability(&LayerSpec {
        affected: Objects::All {
            zone: Zone::Battlefield,
            filter: Filter::All(&[
                Filter::Types(Types::CREATURE),
                Filter::Whose(&Players::EachOpponent),
            ]),
        },
        condition: None,
        modifications: &[Modification::LoseAllAbilities],
    })],
);
static BEAR: CardDef = creature!("Test Bear", 2, 2, Keywords::NONE, &[]);
static SQUIRE: CardDef = creature!("Test Squire", 1, 1, Keywords::NONE, &[]);
static WALL: CardDef = creature!("Test Wall", 0, 4, Keywords::NONE, &[]);

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &CAVALRY,
    &DOUBLE_CAVALRY,
    &SAMURAI,
    &DOUBLE_SAMURAI,
    &BANNER,
    &SILENCER,
    &BEAR,
    &SQUIRE,
    &WALL,
]);

const DECK: &Decklist = &[
    (30, LAND.name),
    (2, CAVALRY.name),
    (2, DOUBLE_CAVALRY.name),
    (2, SAMURAI.name),
    (2, DOUBLE_SAMURAI.name),
    (2, BANNER.name),
    (2, SILENCER.name),
    (4, BEAR.name),
    (4, SQUIRE.name),
    (2, WALL.name),
];

fn game() -> (GameTable, State, Seat, Scratch) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut s = State::new(&t, 7, Profile::EXACT).unwrap();
    begin(&t, &mut s);
    let p = s.turn().active();
    (t, s, p, Scratch::new())
}

/// `attacker`, which `me` controls, attacks and each of `blockers` blocks it, and the
/// declaration of blockers is complete. Returns the attacker and the blockers.
fn attack_into(
    t: &GameTable,
    s: &mut State,
    x: &mut Scratch,
    me: Seat,
    attacker: &str,
    blockers: &[&str],
) -> (Slot, Vec<Slot>) {
    let them = me.opponent();
    let slot = put(t, s, x, me, attacker);
    let attacker = s.permanent_at(slot).unwrap();
    s.declare_attacker(attacker, them);
    let mut slots = Vec::new();
    for &name in blockers {
        let blocker = put(t, s, x, them, name);
        slots.push(blocker);
        let blocker = s.permanent_at(blocker).unwrap();
        s.declare_blocker(blocker);
        s.block(blocker, attacker).unwrap();
    }
    crate::facade::combat::finish_blocks(s, t, &mut Sink::off()).unwrap();
    (slot, slots)
}

fn pt(t: &GameTable, s: &State, slot: Slot) -> (i64, i64) {
    (i64::from(s.power(t, slot)), i64::from(s.toughness(t, slot)))
}

#[test]
fn flanking_gives_each_blocker_without_flanking_minus_one() {
    let (t, mut s, me, mut x) = game();
    let (cavalry, blockers) = attack_into(
        &t,
        &mut s,
        &mut x,
        me,
        CAVALRY.name,
        &[BEAR.name, BEAR.name],
    );
    assert_eq!(s.triggers().len(), 2, "once for each blocker");
    resolve_all(&t, &mut s, &mut x);
    for blocker in blockers {
        assert_eq!(pt(&t, &s, blocker), (1, 1));
    }
    assert_eq!(pt(&t, &s, cavalry), (2, 2), "the attacker gets nothing");
}

#[test]
fn a_blocker_with_flanking_gets_nothing() {
    let (t, mut s, me, mut x) = game();
    let (_, blockers) = attack_into(&t, &mut s, &mut x, me, CAVALRY.name, &[CAVALRY.name]);
    assert!(s.triggers().is_empty());
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(pt(&t, &s, blockers[0]), (2, 2));
}

#[test]
fn a_blocker_that_lost_flanking_is_a_creature_without_flanking() {
    let (t, mut s, me, mut x) = game();
    put(&t, &mut s, &mut x, me, SILENCER.name);
    let (_, blockers) = attack_into(&t, &mut s, &mut x, me, CAVALRY.name, &[CAVALRY.name]);
    assert_eq!(
        s.triggers().len(),
        1,
        "the attacker's flanking sees no flanking"
    );
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(pt(&t, &s, blockers[0]), (1, 1));
}

#[test]
fn a_blocker_that_dies_to_flanking_leaves_the_attacker_blocked() {
    let (t, mut s, me, mut x) = game();
    let them = me.opponent();
    let (cavalry, blockers) = attack_into(&t, &mut s, &mut x, me, CAVALRY.name, &[SQUIRE.name]);
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(s.object(blockers[0]).zone(), Zone::Graveyard, "a 0/0");
    assert!(s.object(cavalry).is_blocked(), "see CR 509.1h");
    let life = s.player(them).life();
    s.board().set_step(TurnStep::CombatDamage);
    crate::facade::combat::begin_damage(&mut s, &t, &mut x.events).unwrap();
    assert_eq!(
        s.player(them).life(),
        life,
        "a blocked creature without trample"
    );
}

#[test]
fn two_instances_of_flanking_each_trigger() {
    let (t, mut s, me, mut x) = game();
    let (_, blockers) = attack_into(&t, &mut s, &mut x, me, DOUBLE_CAVALRY.name, &[WALL.name]);
    assert_eq!(s.triggers().len(), 2);
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(pt(&t, &s, blockers[0]), (-2, 2));
}

#[test]
fn granted_flanking_triggers_and_protects() {
    let (t, mut s, me, mut x) = game();
    put(&t, &mut s, &mut x, me, BANNER.name);
    let (_, blockers) = attack_into(&t, &mut s, &mut x, me, BEAR.name, &[BEAR.name]);
    assert_eq!(s.triggers().len(), 1, "the bear has flanking");
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(pt(&t, &s, blockers[0]), (1, 1));

    // A blocker with granted flanking is no creature without flanking.
    let (t, mut s, me, mut x) = game();
    put(&t, &mut s, &mut x, me.opponent(), BANNER.name);
    attack_into(&t, &mut s, &mut x, me, CAVALRY.name, &[BEAR.name]);
    assert!(s.triggers().is_empty());
}

#[test]
fn bushido_triggers_once_however_many_block_it() {
    let (t, mut s, me, mut x) = game();
    let (samurai, _) = attack_into(
        &t,
        &mut s,
        &mut x,
        me,
        SAMURAI.name,
        &[BEAR.name, BEAR.name],
    );
    assert_eq!(s.triggers().len(), 1);
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(pt(&t, &s, samurai), (3, 3));
}

#[test]
fn bushido_triggers_once_blocking_two_attackers() {
    let (t, mut s, me, mut x) = game();
    let them = me.opponent();
    let samurai = put(&t, &mut s, &mut x, them, SAMURAI.name);
    let blocker = s.permanent_at(samurai).unwrap();
    s.declare_blocker(blocker);
    for _ in 0..2 {
        let attacker = put(&t, &mut s, &mut x, me, BEAR.name);
        let attacker = s.permanent_at(attacker).unwrap();
        s.declare_attacker(attacker, them);
        s.block(blocker, attacker).unwrap();
    }
    crate::facade::combat::finish_blocks(&mut s, &t, &mut Sink::off()).unwrap();
    assert_eq!(s.triggers().len(), 1);
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(pt(&t, &s, samurai), (3, 3));
}

#[test]
fn each_instance_of_bushido_triggers() {
    let (t, mut s, me, mut x) = game();
    let (samurai, _) = attack_into(&t, &mut s, &mut x, me, DOUBLE_SAMURAI.name, &[BEAR.name]);
    assert_eq!(s.triggers().len(), 2);
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(pt(&t, &s, samurai), (4, 4));
}

#[test]
fn flanking_has_both_halves_or_its_definition_is_refused() {
    use vellum_card::check::Malformed;
    let bit_only = CardDef {
        name: "Test Half Cavalry",
        shape: vellum_card::definition::Shape::Single,
        faces: &const {
            [Face::EMPTY
                .cost(vellum_card::ManaCost::NONE)
                .types(Types::CREATURE)
                .keywords(Keywords::FLANKING)]
        },
        tokens: &[],
    };
    assert_eq!(bit_only.check(), Err(Malformed::Flanking));
    assert_eq!(CAVALRY.check(), Ok(()));
    assert_eq!(BANNER.check(), Ok(()));
}

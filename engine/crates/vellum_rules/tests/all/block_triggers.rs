//! Abilities that trigger on blocking pairs: "becomes blocked" once for each attacker (CR
//! 509.3c), "becomes blocked by a creature" once for each blocker (CR 509.3d), and "blocks or
//! becomes blocked" on either side of a pair, each shown with test cards.

use vellum_card::effect::build::{gain_life, you};

use super::LAND;
use super::begin;
use super::events::{put, resolve_all};
use crate::facade::card::{
    Ability, Amount, CardDef, Effect, Face, Keywords, Objects, Recipients, Trigger, Types,
};
use crate::facade::filter::Filter;
use crate::facade::replacement::event::{EventKind, Sink};
use crate::facade::state::{Memo, Zone};
use crate::facade::{CardTable, Decklist, GameTable, Profile, Scratch, Seat, State};
use vellum_kernel::format::Format;
use vellum_kernel::two_player::TwoPlayerSeat as _;

/// A creature card of the test pool, with its abilities.
macro_rules! creature {
    ($name:expr, $power:expr, $toughness:expr, $keywords:expr, $abilities:expr $(,)?) => {
        vellum_card::definition::card(
            $name,
            &[Face {
                types: Types::CREATURE,
                power: Some($power),
                toughness: Some($toughness),
                keywords: $keywords,
                abilities: $abilities,
                ..Face::EMPTY
            }],
        )
    };
}

const CREATURE: Filter = Filter::Types(Types::CREATURE);

/// "Whenever this creature becomes blocked, you gain 1 life."
static WARRIOR: CardDef = creature!(
    "Test Warrior",
    2,
    2,
    Keywords::NONE,
    &[Ability::triggered(&Trigger::BECOMES_BLOCKED).effect(&gain_life(you(), 1))],
);
/// "Whenever this creature becomes blocked by a creature, you gain 1 life."
static SOWER: CardDef = creature!(
    "Test Sower",
    2,
    2,
    Keywords::NONE,
    &[
        Ability::triggered(&const { Trigger::becomes_blocked_by(&CREATURE) })
            .effect(&gain_life(you(), 1)),
    ],
);
/// "Whenever this creature blocks or becomes blocked, you gain 1 life."
static FENCER: CardDef = creature!(
    "Test Fencer",
    2,
    4,
    Keywords::NONE,
    &[Ability::triggered(&Trigger::BLOCKS_OR_BECOMES_BLOCKED).effect(&gain_life(you(), 1))],
);
/// "Whenever this creature blocks or becomes blocked by a creature, this creature deals 1
/// damage to that creature."
static HOUND: CardDef = creature!(
    "Test Hound",
    2,
    4,
    Keywords::NONE,
    &[
        Ability::triggered(&const { Trigger::blocks_or_becomes_blocked_by(&CREATURE) }).effect(
            &Effect::DealDamage {
                to: Recipients::Permanents(Objects::TriggeredOn),
                amount: Amount::Fixed(1),
            },
        ),
    ],
);
static BEAR: CardDef = creature!("Test Bear", 2, 2, Keywords::NONE, &[]);
static SQUIRE: CardDef = creature!("Test Squire", 1, 1, Keywords::NONE, &[]);
static BANDER: CardDef = creature!("Test Bander", 1, 1, Keywords::BANDING, &[]);
/// In the deck only for its menace, which makes the game check blocking requirements, so
/// banding spreads blocks once the declaration is complete.
static MENACER: CardDef = creature!("Test Menacer", 1, 1, Keywords::MENACE, &[]);

static CARDS: CardTable = CardTable::new(&[
    &LAND, &WARRIOR, &SOWER, &FENCER, &HOUND, &BEAR, &SQUIRE, &BANDER, &MENACER,
]);

const DECK: &Decklist = &[
    (30, LAND.name),
    (2, WARRIOR.name),
    (2, SOWER.name),
    (2, FENCER.name),
    (2, HOUND.name),
    (4, BEAR.name),
    (4, SQUIRE.name),
];

const BANDING_DECK: &Decklist = &[
    (30, LAND.name),
    (2, WARRIOR.name),
    (4, BEAR.name),
    (2, BANDER.name),
    (2, MENACER.name),
];

fn game_of(deck: &'static Decklist) -> (GameTable, State, Seat, Scratch) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [deck, deck]).unwrap();
    let mut s = State::new(&t, 7, Profile::EXACT).unwrap();
    begin(&t, &mut s);
    let p = s.turn().active();
    (t, s, p, Scratch::new())
}

fn game() -> (GameTable, State, Seat, Scratch) {
    game_of(DECK)
}

/// `attacker`, which `me` controls, attacks and each of `blockers` blocks it, and the
/// declaration of blockers is complete.
fn attack_into(
    t: &GameTable,
    s: &mut State,
    x: &mut Scratch,
    me: Seat,
    attacker: &str,
    blockers: &[&str],
) -> crate::facade::ids::Slot {
    let them = me.opponent();
    let slot = put(t, s, x, me, attacker);
    let attacker = s.permanent_at(slot).unwrap();
    s.declare_attacker(attacker, them);
    for &name in blockers {
        let blocker = put(t, s, x, them, name);
        let blocker = s.permanent_at(blocker).unwrap();
        s.declare_blocker(blocker);
        s.block(blocker, attacker).unwrap();
    }
    crate::facade::combat::finish_blocks(s, t, &mut Sink::off()).unwrap();
    slot
}

#[test]
fn becomes_blocked_triggers_once_and_by_a_creature_once_for_each_blocker() {
    let (t, mut s, me, mut x) = game();
    let warrior = attack_into(
        &t,
        &mut s,
        &mut x,
        me,
        WARRIOR.name,
        &[BEAR.name, BEAR.name],
    );
    assert_eq!(s.triggers().len(), 1, "once however many block it");
    assert_eq!(s.triggers()[0].info.object, Some(s.object_ref(warrior)));
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(s.player(me).life(), 21);

    let (t, mut s, me, mut x) = game();
    attack_into(&t, &mut s, &mut x, me, SOWER.name, &[BEAR.name, BEAR.name]);
    assert_eq!(s.triggers().len(), 2, "once for each blocker");
    let blockers: Vec<_> = s.triggers().iter().map(|tr| tr.info.object).collect();
    assert_ne!(blockers[0], blockers[1], "each names its own blocker");
    assert!(
        blockers
            .iter()
            .all(|&b| b.is_some_and(|b| s.object(b.slot).is_blocking()))
    );
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(s.player(me).life(), 22);
}

#[test]
fn an_attacker_that_loses_its_blockers_stays_blocked_and_does_not_trigger_again() {
    let (t, mut s, me, mut x) = game();
    let warrior = attack_into(&t, &mut s, &mut x, me, WARRIOR.name, &[BEAR.name]);
    resolve_all(&t, &mut s, &mut x);
    let blocker = s
        .battlefield()
        .iter()
        .copied()
        .find(|&slot| s.object(slot).is_blocking())
        .unwrap();
    s.remove_from_combat(s.permanent_at(blocker).unwrap());
    assert!(s.object(warrior).is_blocked(), "see CR 509.1h");
    assert!(s.triggers().is_empty());
    assert_eq!(s.player(me).life(), 21);
}

#[test]
fn a_blocker_removed_from_combat_is_still_that_creature() {
    let (t, mut s, me, mut x) = game();
    attack_into(&t, &mut s, &mut x, me, HOUND.name, &[SQUIRE.name]);
    assert_eq!(s.triggers().len(), 1);
    let squire = s.triggers()[0].info.object.unwrap();
    s.remove_from_combat(s.permanent_at(squire.slot).unwrap());
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(
        s.object(squire.slot).zone(),
        Zone::Graveyard,
        "dealt 1 damage"
    );
}

#[test]
fn blocks_or_becomes_blocked_on_a_blocker_of_two_attackers() {
    for (name, triggers) in [(FENCER.name, 1), (HOUND.name, 2)] {
        let (t, mut s, me, mut x) = game();
        let them = me.opponent();
        let blocker = put(&t, &mut s, &mut x, them, name);
        let blocker = s.permanent_at(blocker).unwrap();
        s.declare_blocker(blocker);
        for _ in 0..2 {
            let attacker = put(&t, &mut s, &mut x, me, BEAR.name);
            let attacker = s.permanent_at(attacker).unwrap();
            s.declare_attacker(attacker, them);
            s.block(blocker, attacker).unwrap();
        }
        crate::facade::combat::finish_blocks(&mut s, &t, &mut Sink::off()).unwrap();
        assert_eq!(s.triggers().len(), triggers, "{name}");
        assert!(
            s.triggers()
                .iter()
                .all(|tr| tr.of.source == Some(blocker.into())),
            "{name}"
        );
    }
}

#[test]
fn blocks_or_becomes_blocked_on_an_attacker_of_two_blockers() {
    for (name, triggers) in [(FENCER.name, 1), (HOUND.name, 2)] {
        let (t, mut s, me, mut x) = game();
        attack_into(&t, &mut s, &mut x, me, name, &[BEAR.name, BEAR.name]);
        assert_eq!(s.triggers().len(), triggers, "{name}");
    }
}

#[test]
fn a_block_banding_spreads_triggers_after_the_final_assignment() {
    let (t, mut s, me, mut x) = game_of(BANDING_DECK);
    let them = me.opponent();
    let bander = put(&t, &mut s, &mut x, me, BANDER.name);
    let warrior = put(&t, &mut s, &mut x, me, WARRIOR.name);
    for slot in [bander, warrior] {
        s.declare_attacker(s.permanent_at(slot).unwrap(), them);
        s.remember(slot, Memo::CombatBand(bander)).unwrap();
    }
    let blocker = put(&t, &mut s, &mut x, them, BEAR.name);
    let blocker = s.permanent_at(blocker).unwrap();
    s.declare_blocker(blocker);
    s.block(blocker, s.permanent_at(bander).unwrap()).unwrap();
    assert!(!s.object(warrior).is_blocked());
    crate::facade::combat::finish_blocks(&mut s, &t, &mut Sink::off()).unwrap();
    assert!(s.object(warrior).is_blocked(), "see CR 702.22h");
    assert_eq!(s.triggers().len(), 1);
    assert_eq!(s.triggers()[0].of.source, Some(s.object_ref(warrior)));
}

#[test]
fn decks_without_block_triggers_have_no_blocked_listeners() {
    // The bits the kernel's layout gives these kinds of event.
    assert_eq!(EventKind::Blocked as u8, 23);
    assert_eq!(EventKind::CountersRemoved as u8, 24);
    let (t, _, _) = super::events::game();
    assert!(!t.listens_anywhere().hears(EventKind::Blocked));
    let (t, ..) = game();
    assert!(t.listens_anywhere().hears(EventKind::Blocked));
}

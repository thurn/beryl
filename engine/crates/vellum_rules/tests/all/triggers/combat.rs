//! Triggers on the attached permanent leaving, declaring a blocker, and combat damage.

use vellum_card::effect::build::{gain_life, you};

use super::{BEAR, LAND, begin, put, resolve_all};
use crate::facade::bitboard::Bitboard;
use crate::facade::card::{
    Ability, CardDef, Face, Subject, Subtype, Subtypes, Trigger, TriggerEvent, Types,
};
use crate::facade::game::Game;
use crate::facade::replacement::event::{self, Entry, EventKind, Reason, Recipient, Sink};
use crate::facade::state::{CounterKind, Zone};
use crate::facade::{CardTable, Decklist, GameTable, Profile, Scratch, Seat, State};
use vellum_kernel::format::Format;
use vellum_kernel::two_player::TwoPlayerSeat as _;

static EQUIPMENT: CardDef = vellum_card::definition::card(
    "Test Equipment",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::ARTIFACT)
        .subtypes(Subtypes::of(&[Subtype::Equipment]))
        .abilities(&[
            Ability::triggered(&Trigger::of(TriggerEvent::Dies, Subject::AttachedTo))
                .effect(&gain_life(you(), 1)),
        ])],
);

static BLOCKER: CardDef = vellum_card::definition::card(
    "Test Blocker",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(4),
        abilities: &[Ability::triggered(&Trigger::BLOCKS).effect(&gain_life(you(), 1))],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static STRIKER: CardDef = vellum_card::definition::card(
    "Test Striker",
    &[Face {
        types: Types::CREATURE,
        power: Some(2),
        toughness: Some(2),
        abilities: &[
            Ability::triggered(&Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER_OR_PLANESWALKER)
                .effect(&gain_life(you(), 1)),
            Ability::triggered(&Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER)
                .effect(&gain_life(you(), 2)),
        ],
        has_mana_cost: true,
        ..Face::EMPTY
    }],
);

static WALKER: CardDef = vellum_card::definition::card(
    "Test Walker",
    &[Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::PLANESWALKER)
        .loyalty(4)],
);

static CARDS: CardTable = CardTable::new(&[&LAND, &BEAR, &EQUIPMENT, &BLOCKER, &STRIKER, &WALKER]);

const DECK: &Decklist = &[
    (32, LAND.name),
    (4, BEAR.name),
    (1, EQUIPMENT.name),
    (1, BLOCKER.name),
    (1, STRIKER.name),
    (1, WALKER.name),
];

fn game() -> (GameTable, State, Seat, Scratch) {
    let t = GameTable::new(Format::CONSTRUCTED, &CARDS, [DECK, DECK]).unwrap();
    let mut s = State::new(&t, 7, Profile::EXACT).unwrap();
    begin(&t, &mut s);
    let p = s.turn().active();
    (t, s, p, Scratch::new())
}

#[test]
fn only_the_equipment_attached_when_the_creature_died_triggers() {
    let (t, mut s, me, mut x) = game();
    let them = me.opponent();
    let original = put(&t, &mut s, &mut x, me, BEAR.name);
    let equipped = put(&t, &mut s, &mut x, me, BEAR.name);
    let unrelated = put(&t, &mut s, &mut x, me, BEAR.name);
    let first = put(&t, &mut s, &mut x, me, EQUIPMENT.name);
    let second = put(&t, &mut s, &mut x, them, EQUIPMENT.name);
    let permanent = |s: &State, slot| s.permanent_at(slot).unwrap();
    s.attach(permanent(&s, first), permanent(&s, original));
    s.attach(permanent(&s, second), permanent(&s, equipped));
    s.attach(permanent(&s, first), permanent(&s, equipped));

    for other in [original, unrelated] {
        event::move_one(
            &mut s,
            &t,
            &mut x.events,
            other,
            Zone::Graveyard,
            Reason::Destroy,
        )
        .unwrap();
        assert!(s.triggers().is_empty());
    }

    let died = s.object_ref(equipped);
    event::move_batch(
        &mut s,
        &t,
        &mut x.events,
        Bitboard::single(equipped) | Bitboard::single(first),
        Zone::Graveyard,
        Reason::Destroy,
        Entry::default(),
    )
    .unwrap();

    assert_eq!(s.triggers().len(), 2);
    assert!(
        s.triggers()
            .iter()
            .all(|trigger| trigger.info.object == Some(died))
    );
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(s.player(me).life(), 21);
    assert_eq!(s.player(them).life(), 21);
}

#[test]
fn one_blocker_triggers_once_when_it_blocks_two_attackers() {
    let (t, mut s, me, mut x) = game();
    let them = me.opponent();
    let blocker = put(&t, &mut s, &mut x, them, BLOCKER.name);
    let held_back = put(&t, &mut s, &mut x, me, BLOCKER.name);
    let mut sink = Sink::off();
    let blocker = s.permanent_at(blocker).unwrap();
    s.declare_blocker(blocker);
    for _ in 0..2 {
        let attacker = put(&t, &mut s, &mut x, me, BEAR.name);
        let attacker = s.permanent_at(attacker).unwrap();
        s.declare_attacker(attacker, them);
        s.block(blocker, attacker).unwrap();
    }
    crate::facade::combat::finish_blocks(&mut s, &t, &mut sink).unwrap();

    assert_eq!(s.triggers().len(), 1);
    assert_eq!(s.triggers()[0].info.object, Some(blocker.into()));
    assert!(!s.object(held_back).is_blocking());
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(s.player(me).life(), 20);
    assert_eq!(s.player(them).life(), 21);
}

#[test]
fn combat_damage_to_a_planeswalker_only_fires_the_widened_trigger() {
    let (t, mut s, me, mut x) = game();
    let them = me.opponent();
    let striker = put(&t, &mut s, &mut x, me, STRIKER.name);
    let walker = put(&t, &mut s, &mut x, them, WALKER.name);
    let bear = put(&t, &mut s, &mut x, them, BEAR.name);
    let striker = s.object_ref(striker);
    let walker_ref = s.object_ref(walker);
    let bear = s.object_ref(bear);
    let mut game = Game::new(&mut s, &t, &mut x.events);
    for (target, combat) in [(walker_ref, false), (bear, true)] {
        assert_eq!(
            crate::facade::combat::damage::deal(
                &mut game,
                striker,
                Recipient::Permanent(target),
                1,
                combat
            )
            .unwrap(),
            1
        );
        assert!(game.state().triggers().is_empty());
    }
    assert_eq!(
        crate::facade::combat::damage::deal(
            &mut game,
            striker,
            Recipient::Permanent(walker_ref),
            2,
            true
        )
        .unwrap(),
        2
    );
    assert_eq!(s.counters_of(walker, CounterKind::Loyalty), 1);
    assert_eq!(s.triggers().len(), 1);
    assert_eq!(s.triggers()[0].info.player(), them);
    assert_eq!(s.triggers()[0].info.amount, 2);
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(s.player(me).life(), 21);

    let mut game = Game::new(&mut s, &t, &mut x.events);
    crate::facade::combat::damage::deal(&mut game, striker, Recipient::Player(them), 1, true)
        .unwrap();
    assert_eq!(s.triggers().len(), 2);
    resolve_all(&t, &mut s, &mut x);
    assert_eq!(s.player(me).life(), 24);
}

#[test]
fn decks_without_the_new_triggers_have_no_new_listeners() {
    let (t, _, _) = super::game();
    let listens = t.listens_anywhere();
    assert!(!listens.hears(EventKind::Block));
    assert!(!listens.hears(EventKind::Damage));
}

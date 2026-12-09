//! Persist, undying, modular and soulshift: dies triggers that read their permanent as it
//! last existed on the battlefield (CR 603.10a) and find the card it became in the graveyard
//! (CR 400.7e).

use vellum_card::prelude::*;

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::{CardTable, DecisionKind, Decklist, Profile, Slot};

const fn creature(power: i8, toughness: i8, abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::CREATURE,
        power: Some(power),
        toughness: Some(toughness),
        has_mana_cost: true,
        abilities,
        ..Face::EMPTY
    }
}

static PERSISTER: CardDef = card("Test Persister", &[creature(3, 2, &[Ability::persist()])]);
static UNDYER: CardDef = card("Test Undyer", &[creature(2, 2, &[Ability::undying()])]);
static OTHER_UNDYER: CardDef = card(
    "Test Other Undyer",
    &[creature(2, 2, &[Ability::undying()])],
);
static MODULAR: CardDef = card(
    "Test Modular",
    &[Face {
        types: Types::ARTIFACT.union(Types::CREATURE),
        ..creature(0, 0, &[Ability::modular(1), Ability::modular_dies()])
    }],
);
static ARTIFACT_CREATURE: CardDef = card(
    "Test Artifact Creature",
    &[Face {
        types: Types::ARTIFACT.union(Types::CREATURE),
        ..creature(1, 1, &[])
    }],
);
static SOULSHIFTER: CardDef = card(
    "Test Soulshifter",
    &[creature(2, 2, &[Ability::soulshift(3)])],
);
static SMALL_SPIRIT: CardDef = card(
    "Test Small Spirit",
    &[creature(1, 1, &[])
        .subtypes(Subtypes::of(&[Subtype::Spirit]))
        .cost(mana("{2}"))],
);
static BIG_SPIRIT: CardDef = card(
    "Test Big Spirit",
    &[creature(4, 4, &[])
        .subtypes(Subtypes::of(&[Subtype::Spirit]))
        .cost(mana("{4}"))],
);

const fn sorcery(abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::SORCERY,
        has_mana_cost: true,
        abilities,
        ..Face::EMPTY
    }
}

const fn instant(abilities: &'static [Ability]) -> Face {
    Face {
        types: Types::INSTANT,
        ..sorcery(abilities)
    }
}

static KILL: CardDef = card(
    "Test Kill",
    &[instant(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&destroy(target()))])],
);
static SWEEP: CardDef = card(
    "Test Sweep",
    &[sorcery(&[Ability::spell().effect(&destroy(
        Objects::All {
            zone: Zone::Battlefield,
            filter: Filter::Types(Types::CREATURE),
        },
    ))])],
);
static GROW: CardDef = card(
    "Test Grow",
    &[instant(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&add_counters(
            target(),
            CounterKind::PlusOne,
            1,
        ))])],
);
static BANISH: CardDef = card(
    "Test Banish",
    &[instant(&[Ability::spell()
        .target(&TargetSpec::graveyard_card(Filter::Any))
        .effect(&exile(target()))])],
);
static UNDYING_TOKEN: CardDef = card(
    "Test Undying Token",
    &[creature(1, 1, &[Ability::undying()])],
);
static MAKE_TOKEN: CardDef = CardDef {
    tokens: &[&UNDYING_TOKEN],
    ..card(
        "Test Make Token",
        &[sorcery(&[Ability::spell().effect(&create_tokens(
            Players::You,
            &UNDYING_TOKEN,
            1,
        ))])],
    )
};

static CARDS: CardTable = CardTable::new(&[
    &LAND,
    &PERSISTER,
    &UNDYER,
    &OTHER_UNDYER,
    &MODULAR,
    &ARTIFACT_CREATURE,
    &SOULSHIFTER,
    &SMALL_SPIRIT,
    &BIG_SPIRIT,
    &KILL,
    &SWEEP,
    &GROW,
    &BANISH,
    &MAKE_TOKEN,
    &UNDYING_TOKEN,
]);
const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Persister"),
    (1, "Test Undyer"),
    (1, "Test Other Undyer"),
    (2, "Test Modular"),
    (2, "Test Artifact Creature"),
    (1, "Test Soulshifter"),
    (1, "Test Small Spirit"),
    (1, "Test Big Spirit"),
    (3, "Test Kill"),
    (1, "Test Sweep"),
    (2, "Test Grow"),
    (1, "Test Banish"),
    (1, "Test Make Token"),
];

fn game() -> Game {
    Game::with(&CARDS, DECK, Profile::EXACT)
}

fn counters(g: &Game, slot: Slot, kind: CounterKind) -> u32 {
    g.s.counters_of(slot, kind).into()
}

fn set_counters(g: &mut Game, slot: Slot, kind: CounterKind, n: u8) {
    g.s.board().set_counters(slot, kind, n).unwrap();
}

/// Casts `name` from `me`'s hand, choosing `target` for it if given and asked, without
/// resolving it.
fn cast_at(g: &mut Game, name: &str, target: Option<Slot>) {
    let slot = g.give(g.me, name, Zone::Hand);
    cast_held(g, slot, target);
}

/// Casts the card in `slot` from `me`'s hand, choosing `target` for it if given and asked. A
/// card held in hand before a trigger goes on the stack keeps the engine from passing
/// priority silently while it waits there.
fn cast_held(g: &mut Game, slot: Slot, target: Option<Slot>) {
    g.pick(cast(slot));
    if let Some(target) = target {
        pick_target(g, target);
    }
}

/// Chooses `target` if the open decision asks for a target: a single legal choice is made
/// without asking.
fn pick_target(g: &mut Game, target: Slot) {
    if g.decide().kind == DecisionKind::Target {
        g.pick_object(target);
    }
}

/// Casts `name`, as [`cast_at`], and resolves it and what it makes trigger, as [`settle`].
fn resolve(g: &mut Game, name: &str, target: Option<Slot>) {
    cast_at(g, name, target);
    settle(g);
}

/// Resolves what is on the stack, answering yes to every "may" and taking the first target
/// offered, until the stack is empty, then gives `me` priority in their main phase again.
fn settle(g: &mut Game) {
    for _ in 0..20 {
        let d = g.decide();
        match d.kind {
            DecisionKind::Priority if g.s.stack().is_empty() => {
                g.main(g.me);
                return;
            }
            DecisionKind::Priority => g.pass_both(),
            _ => g.choose(crate::facade::Choice(0)),
        }
    }
    panic!("the stack did not empty");
}

fn zone(g: &Game, slot: Slot) -> Zone {
    g.s.object(slot).zone()
}

#[test]
fn undying_returns_a_creature_with_no_plus_counters_once() {
    let mut g = game();
    let undyer = g.give(g.me, UNDYER.name, Zone::Battlefield);
    resolve(&mut g, KILL.name, Some(undyer));
    settle(&mut g);
    assert_eq!(zone(&g, undyer), Zone::Battlefield);
    assert_eq!(counters(&g, undyer, CounterKind::PlusOne), 1);

    // The returned creature has a +1/+1 counter, so it stays dead the second time.
    resolve(&mut g, KILL.name, Some(undyer));
    settle(&mut g);
    assert_eq!(zone(&g, undyer), Zone::Graveyard);
}

#[test]
fn persist_reads_counters_as_it_died() {
    let mut g = game();
    let persister = g.give(g.me, PERSISTER.name, Zone::Battlefield);
    set_counters(&mut g, persister, CounterKind::MinusOne, 1);
    resolve(&mut g, KILL.name, Some(persister));
    settle(&mut g);
    assert_eq!(
        zone(&g, persister),
        Zone::Graveyard,
        "it had a -1/-1 counter as it died"
    );
}

#[test]
fn persist_returns_a_new_object_with_a_minus_counter() {
    let mut g = game();
    let persister = g.give(g.me, PERSISTER.name, Zone::Battlefield);
    let before = g.s.object(persister).incarnation();
    resolve(&mut g, KILL.name, Some(persister));
    settle(&mut g);
    assert_eq!(zone(&g, persister), Zone::Battlefield);
    assert_eq!(counters(&g, persister, CounterKind::MinusOne), 1);
    let o = g.s.object(persister);
    assert!(o.incarnation() > before + 1, "a new object (CR 400.7)");
    assert!(
        o.is_summoning_sick(),
        "the new object has summoning sickness"
    );
}

/// A +1/+1 and a -1/-1 counter on one permanent annihilate (CR 704.5q), so a persist creature
/// that returned and then got a +1/+1 counter has neither as it dies, and returns again.
#[test]
fn persist_returns_again_once_its_counters_annihilate() {
    let mut g = game();
    let persister = g.give(g.me, PERSISTER.name, Zone::Battlefield);
    resolve(&mut g, KILL.name, Some(persister));
    settle(&mut g);
    resolve(&mut g, GROW.name, Some(persister));
    settle(&mut g);
    assert_eq!(counters(&g, persister, CounterKind::MinusOne), 0);
    assert_eq!(counters(&g, persister, CounterKind::PlusOne), 0);
    resolve(&mut g, KILL.name, Some(persister));
    settle(&mut g);
    assert_eq!(zone(&g, persister), Zone::Battlefield);
    assert_eq!(counters(&g, persister, CounterKind::MinusOne), 1);
}

/// A persist creature exiled from the graveyard while its trigger waits is a new object in
/// exile, which the trigger does not find (CR 400.7).
#[test]
fn persist_does_not_follow_a_card_that_left_the_graveyard() {
    let mut g = game();
    let persister = g.give(g.me, PERSISTER.name, Zone::Battlefield);
    let banish = g.give(g.me, BANISH.name, Zone::Hand);
    cast_at(&mut g, KILL.name, Some(persister));
    assert_eq!(zone(&g, persister), Zone::Graveyard);
    assert_eq!(g.s.stack().len(), 1, "persist is on the stack");
    cast_held(&mut g, banish, Some(persister));
    settle(&mut g);
    assert_eq!(zone(&g, persister), Zone::Exile);
}

/// A token with undying goes to the graveyard and ceases to exist there (CR 704.5d), so it
/// does not return.
#[test]
fn undying_does_not_return_a_token() {
    let mut g = game();
    resolve(&mut g, MAKE_TOKEN.name, None);
    let token =
        *g.s.battlefield()
            .iter()
            .find(|&&slot| g.s.object(slot).is_token())
            .expect("the token");
    resolve(&mut g, KILL.name, Some(token));
    settle(&mut g);
    assert!(
        !g.s.battlefield()
            .iter()
            .any(|&slot| g.s.object(slot).is_token())
    );
}

/// A sweeper puts one trigger per creature on the stack, and each returns its own creature.
#[test]
fn a_sweeper_returns_each_persist_and_undying_creature() {
    let mut g = game();
    let first = g.give(g.me, PERSISTER.name, Zone::Battlefield);
    let second = g.give(g.me, PERSISTER.name, Zone::Battlefield);
    let undyer = g.give(g.me, UNDYER.name, Zone::Battlefield);
    let theirs = g.give(g.them, OTHER_UNDYER.name, Zone::Battlefield);
    resolve(&mut g, SWEEP.name, None);
    settle(&mut g);
    for slot in [first, second, undyer, theirs] {
        assert_eq!(zone(&g, slot), Zone::Battlefield);
    }
    assert_eq!(counters(&g, first, CounterKind::MinusOne), 1);
    assert_eq!(counters(&g, undyer, CounterKind::PlusOne), 1);
    assert_eq!(g.s.controller(theirs), g.them, "under its owner's control");
}

#[test]
fn modular_enters_with_its_counters() {
    let mut g = game();
    let modular = g.give(g.me, MODULAR.name, Zone::Hand);
    g.pick(cast(modular));
    settle(&mut g);
    assert_eq!(zone(&g, modular), Zone::Battlefield);
    assert_eq!(counters(&g, modular, CounterKind::PlusOne), 1);
}

/// Modular moves every +1/+1 counter the creature had as it died: one printed and two from
/// elsewhere.
#[test]
fn modular_moves_all_three_counters() {
    let mut g = game();
    let modular = g.give(g.me, MODULAR.name, Zone::Battlefield);
    set_counters(&mut g, modular, CounterKind::PlusOne, 3);
    let target = g.give(g.me, ARTIFACT_CREATURE.name, Zone::Battlefield);
    cast_at(&mut g, KILL.name, Some(modular));
    pick_target(&mut g, target);
    settle(&mut g);
    assert_eq!(counters(&g, target, CounterKind::PlusOne), 3);
}

/// Modular whose target has left before it resolves does nothing (CR 608.2b): no other
/// creature gets the counter.
#[test]
fn modular_with_an_illegal_target_does_nothing() {
    let mut g = game();
    let modular = g.give(g.me, MODULAR.name, Zone::Battlefield);
    set_counters(&mut g, modular, CounterKind::PlusOne, 1);
    let target = g.give(g.me, ARTIFACT_CREATURE.name, Zone::Battlefield);
    let other = g.give(g.me, UNDYER.name, Zone::Battlefield);
    let second_kill = g.give(g.me, KILL.name, Zone::Hand);
    cast_at(&mut g, KILL.name, Some(modular));
    g.pass_both();
    assert_eq!(zone(&g, modular), Zone::Graveyard);
    assert_eq!(
        g.s.stack().len(),
        1,
        "modular is on the stack, targeting the artifact"
    );
    cast_held(&mut g, second_kill, Some(target));
    settle(&mut g);
    assert_eq!(zone(&g, target), Zone::Graveyard);
    assert_eq!(counters(&g, other, CounterKind::PlusOne), 0);
}

/// A modular creature cannot target itself once it has died: with no other artifact
/// creature, its trigger is removed from the stack (CR 603.3d).
#[test]
fn modular_with_no_other_artifact_creature_does_not_go_on_the_stack() {
    let mut g = game();
    let modular = g.give(g.me, MODULAR.name, Zone::Battlefield);
    set_counters(&mut g, modular, CounterKind::PlusOne, 1);
    cast_at(&mut g, KILL.name, Some(modular));
    while g.decide().kind == DecisionKind::Priority && !g.s.stack().is_empty() {
        g.pass_both();
    }
    let d = g.decide();
    assert_eq!(
        d.kind,
        DecisionKind::Priority,
        "no target to ask for: {d:?}"
    );
    assert!(g.s.stack().is_empty());
}

/// Soulshift 3 returns a Spirit card with mana value 3 or less, and not one above. The
/// soulshifter here is not a Spirit, so the small Spirit is the only legal target.
#[test]
fn soulshift_returns_only_a_spirit_up_to_its_number() {
    let mut g = game();
    let shifter = g.give(g.me, SOULSHIFTER.name, Zone::Battlefield);
    let small = g.give(g.me, SMALL_SPIRIT.name, Zone::Graveyard);
    let big = g.give(g.me, BIG_SPIRIT.name, Zone::Graveyard);
    resolve(&mut g, KILL.name, Some(shifter));
    settle(&mut g);
    assert_eq!(zone(&g, small), Zone::Hand);
    assert_eq!(zone(&g, big), Zone::Graveyard);
}

/// Soulshift with no legal Spirit card is removed from the stack as it would be put there
/// (CR 603.3d): the only Spirit card has a mana value above its number.
#[test]
fn soulshift_with_no_legal_spirit_card_does_not_go_on_the_stack() {
    let mut g = game();
    let big = g.give(g.me, BIG_SPIRIT.name, Zone::Graveyard);
    let shifter = g.give(g.me, SOULSHIFTER.name, Zone::Battlefield);
    resolve(&mut g, KILL.name, Some(shifter));
    assert_eq!(zone(&g, big), Zone::Graveyard);
    assert_eq!(zone(&g, shifter), Zone::Graveyard);
}

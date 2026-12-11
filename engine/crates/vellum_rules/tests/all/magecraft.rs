//! "Whenever you cast or copy an instant or sorcery spell" (magecraft): it triggers on each
//! spell its controller casts and on each copy of a spell put on the stack under their control
//! (CR 707.10), and on nothing the opponent casts or copies.
//!
//! The apprentice gains its controller 10 life each time it triggers, so a life total counts
//! the triggers.

use vellum_card::effect::build::{gain_life, you};
use vellum_card::phrases::instant_or_sorcery;
use vellum_card::{
    Ability, Amount, CardDef, Effect, Face, Filter, Objects, Players, SpecIx, TargetKind,
    TargetSpec, Trigger, Types,
};

use super::LAND;
use super::cast::{Game, cast};
use crate::facade::ids::Seat;
use crate::facade::state::Zone;
use crate::facade::{CardTable, Choice, Decklist, Profile};

const fn card(name: &'static str, face: &'static Face) -> CardDef {
    vellum_card::prelude::card(name, std::slice::from_ref(face))
}

/// Witherbloom Apprentice's shape: "Magecraft — Whenever you cast or copy an instant or
/// sorcery spell, you gain 10 life."
static APPRENTICE: CardDef = card(
    "Test Apprentice",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(2, 2)
        .abilities(&[Ability::triggered(
            &const { Trigger::casts_or_copies(Players::You, instant_or_sorcery()) },
        )
        .effect(&gain_life(you(), 10))
        .magecraft()]),
);

/// "You gain 1 life."
static SOOTHE: CardDef = card(
    "Test Magecraft Soothe",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::SORCERY)
        .abilities(&[Ability::spell().effect(&gain_life(you(), 1))]),
);

/// "Copy target spell."
static COPY: CardDef = card(
    "Test Magecraft Copy",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::INSTANT)
        .abilities(&[Ability::spell()
            .target(&TargetSpec::one(TargetKind::Spell, Filter::Any))
            .effect(&Effect::CopySpell {
                spells: Objects::Target(SpecIx::new(0)),
                count: Amount::Fixed(1),
                except: None,
                new_targets: false,
            })]),
);

/// A 2/2 creature with nothing else.
static BEAR: CardDef = card(
    "Test Magecraft Bear",
    &Face::EMPTY
        .cost(vellum_card::ManaCost::NONE)
        .types(Types::CREATURE)
        .power_toughness(2, 2),
);

static CARDS: CardTable = CardTable::new(&[&LAND, &APPRENTICE, &SOOTHE, &COPY, &BEAR]);

const DECK: &Decklist = &[
    (30, "Test Land"),
    (2, "Test Apprentice"),
    (4, "Test Magecraft Soothe"),
    (2, "Test Magecraft Copy"),
    (2, "Test Magecraft Bear"),
];

fn game() -> Game {
    let mut g = Game::with(&CARDS, DECK, Profile::EXACT);
    let me = g.me;
    g.give(me, APPRENTICE.name, Zone::Battlefield);
    g
}

fn life(g: &Game, player: Seat) -> i64 {
    vellum_kernel::Number::to_i64(g.s.player(player).life())
}

/// Both players pass until the stack is empty.
fn settle(g: &mut Game) {
    while !g.s.stack().is_empty() {
        g.pass_both();
    }
}

/// `player` casts `name` from their library onto the stack, leaving priority with them.
fn cast_one(g: &mut Game, player: Seat, name: &str) {
    let spell = g.give(player, name, Zone::Hand);
    g.pick(cast(spell));
}

#[test]
fn casting_an_instant_or_sorcery_triggers_it() {
    let mut g = game();
    let me = g.me;
    cast_one(&mut g, me, SOOTHE.name);
    settle(&mut g);
    assert_eq!(life(&g, me), 31);
}

#[test]
fn copying_a_spell_triggers_it_for_the_cast_and_for_the_copy() {
    let mut g = game();
    let me = g.me;
    cast_one(&mut g, me, SOOTHE.name);
    // The trigger of the first cast resolves, with the spell still on the stack.
    g.pass_both();
    assert_eq!(life(&g, me), 30);
    // The spell is the copy spell's one legal target, which the game takes.
    cast_one(&mut g, me, COPY.name);
    settle(&mut g);
    assert_eq!(
        life(&g, me),
        20 + 10 + 10 + 10 + 1 + 1,
        "three triggers: the spell, the copy spell, the copy; the spell and its copy gain 1 each"
    );
}

#[test]
fn a_creature_spell_does_not_trigger_it() {
    let mut g = game();
    let me = g.me;
    cast_one(&mut g, me, BEAR.name);
    settle(&mut g);
    assert_eq!(life(&g, me), 20);
}

#[test]
fn a_copy_the_opponent_makes_of_my_spell_does_not_trigger_it() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    cast_one(&mut g, me, SOOTHE.name);
    g.pass_both();
    assert_eq!(life(&g, me), 30);
    // I pass with my spell on the stack, and the opponent copies it.
    g.choose(Choice(0));
    cast_one(&mut g, them, COPY.name);
    settle(&mut g);
    assert_eq!(life(&g, me), 31, "only my own cast triggered it");
    assert_eq!(life(&g, them), 21, "their copy gained them 1");
}

#[test]
fn a_copy_i_make_of_the_opponents_spell_triggers_it() {
    let mut g = game();
    let (me, them) = (g.me, g.them);
    g.main(them);
    cast_one(&mut g, them, SOOTHE.name);
    // They pass, and their spell waits for an answer from me.
    g.choose(Choice(0));
    cast_one(&mut g, me, COPY.name);
    settle(&mut g);
    assert_eq!(
        life(&g, me),
        20 + 10 + 10 + 1,
        "the copy spell, and the copy I control"
    );
    assert_eq!(life(&g, them), 21);
}

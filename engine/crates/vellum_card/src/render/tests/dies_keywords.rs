//! Persist, undying, modular and soulshift as their keywords with Oracle's reminder text,
//! against Kitchen Finks, Geralf's Messenger, Arcbound Worker, Arcbound Ravager and Venerable
//! Kumo.

use super::{one_face, render};
use crate::prelude::{Ability, CardDef, Face, Types};

/// Kitchen Finks: "Persist (When this creature dies, if it had no -1/-1 counters on it,
/// return it to the battlefield under its owner's control with a -1/-1 counter on it.)"
#[test]
fn persist_renders_as_its_keyword() {
    static FINKS: CardDef = one_face(
        "Test Finks",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .power_toughness(2, 2)
            .abilities(&[Ability::persist()])],
    );
    assert_eq!(
        render(&FINKS),
        "Persist (When this creature dies, if it had no -1/-1 counters on it, return it to the \
         battlefield under its owner's control with a -1/-1 counter on it.)"
    );
}

/// Geralf's Messenger's undying.
#[test]
fn undying_renders_as_its_keyword() {
    static MESSENGER: CardDef = one_face(
        "Test Messenger",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .power_toughness(2, 2)
            .abilities(&[Ability::undying()])],
    );
    assert_eq!(
        render(&MESSENGER),
        "Undying (When this creature dies, if it had no +1/+1 counters on it, return it to the \
         battlefield under its owner's control with a +1/+1 counter on it.)"
    );
}

/// Arcbound Worker's "Modular 1" and a modular 2: the dies trigger after the replacement has
/// no line of its own.
#[test]
fn modular_renders_its_two_abilities_as_one_line() {
    static WORKER: CardDef = one_face(
        "Test Worker",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .power_toughness(2, 2)
            .abilities(&[Ability::modular(1), Ability::modular_dies()])],
    );
    static TWO: CardDef = one_face(
        "Test Two",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .power_toughness(2, 2)
            .abilities(&[Ability::modular(2), Ability::modular_dies()])],
    );
    assert_eq!(
        render(&WORKER),
        "Modular 1 (This creature enters with a +1/+1 counter on it. When it dies, you may put \
         its +1/+1 counters on target artifact creature.)"
    );
    assert_eq!(
        render(&TWO),
        "Modular 2 (This creature enters with two +1/+1 counters on it. When it dies, you may \
         put its +1/+1 counters on target artifact creature.)"
    );
}

/// Venerable Kumo's "Soulshift 4".
#[test]
fn soulshift_renders_as_its_keyword() {
    static KUMO: CardDef = one_face(
        "Test Kumo",
        &[Face::EMPTY
            .types(Types::CREATURE)
            .power_toughness(2, 2)
            .abilities(&[Ability::soulshift(4)])],
    );
    assert_eq!(
        render(&KUMO),
        "Soulshift 4 (When this creature dies, you may return target Spirit card with mana \
         value 4 or less from your graveyard to your hand.)"
    );
}

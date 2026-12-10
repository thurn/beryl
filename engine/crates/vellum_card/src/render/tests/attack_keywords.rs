//! Exalted and battle cry as keyword lines and alone on a stack plate, and the plain "attacks
//! alone" trigger.

use crate::definition::{CardDef, Face, card};
use crate::effect::Players;
use crate::effect::build::gain_life;
use crate::phrases::creature_you_control;
use crate::render::{render, render_ability};
use crate::trigger::{Subject, Trigger};
use crate::{Ability, Types};

static PEST: CardDef = card(
    "Test Pest",
    &[Face {
        types: Types::CREATURE,
        power: Some(0),
        toughness: Some(1),
        abilities: &[Ability::battle_cry(), Ability::exalted()],
        ..Face::EMPTY
    }],
);

static ALONE: Trigger = Trigger::attacks_alone(Subject::A(creature_you_control()), Players::You);
static GAIN: crate::effect::Effect = gain_life(Players::You, 1);
static WATCHER: CardDef = card(
    "Test Watcher",
    &[Face {
        types: Types::ENCHANTMENT,
        abilities: &[Ability::triggered(&ALONE).effect(&GAIN)],
        ..Face::EMPTY
    }],
);

#[test]
fn exalted_and_battle_cry_are_their_keywords() {
    assert_eq!(
        render(&PEST),
        "Battle cry (Whenever this creature attacks, each other attacking creature gets +1/+0 until end of turn.)\n\
         Exalted (Whenever a creature you control attacks alone, that creature gets +1/+1 until end of turn.)"
    );
    assert_eq!(
        render_ability(&Ability::exalted()),
        "Exalted (Whenever a creature you control attacks alone, that creature gets +1/+1 until end of turn.)"
    );
    assert!(Ability::exalted().is_exalted() && !Ability::exalted().is_battle_cry());
    assert!(Ability::battle_cry().is_battle_cry() && !Ability::battle_cry().is_exalted());
}

#[test]
fn a_plain_attacks_alone_trigger_says_so() {
    assert_eq!(
        render(&WATCHER),
        "Whenever a creature you control attacks alone, you gain 1 life."
    );
}

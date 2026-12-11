// Generated from the card store by `just card header`: notes go below the end marker.
//! Haazda Snare Squad {2}{W}
//! Creature — Human Soldier, 1/4
//!
//! Whenever this creature attacks, you may pay {W}. If you do, tap target creature an opponent
//! controls.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::HaazdaSnareSquad
    .abilities(&[Ability::triggered(&Trigger::ATTACKS)
        .target(&TargetSpec::one(
            TargetKind::Permanent,
            Filter::All(&[
                Filter::Types(Types::CREATURE),
                Filter::Whose(&Players::EachOpponent),
            ]),
        ))
        .effect(&sequence(&[
            may_pay(you(), mana("{W}")),
            if_then(if_you_do(), &Effect::Tap(target())),
        ]))])
    .card();

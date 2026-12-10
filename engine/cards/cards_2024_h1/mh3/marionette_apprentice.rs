// Generated from the card store by `just card header`: notes go below the end marker.
//! Marionette Apprentice {1}{B}
//! Creature — Human Artificer, 1/2
//!
//! Fabricate 1 (When this creature enters, put a +1/+1 counter on it or create a 1/1 colorless
//! Servo artifact creature token.)
//! Whenever another creature or artifact you control is put into a graveyard from the battlefield,
//! each opponent loses 1 life.
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::{SERVO, fabricate};
use vellum_card::Subject;

const ANOTHER_CREATURE_OR_ARTIFACT_DIES: Trigger = Trigger::of(
    TriggerEvent::Dies,
    Subject::Another(Filter::All(&[
        Filter::AnyOf(&[
            Filter::Types(Types::CREATURE),
            Filter::Types(Types::ARTIFACT),
        ]),
        yours(),
    ])),
);

pub static CARD: CardDef = Printed::MarionetteApprentice
    .abilities(&[
        fabricate(1),
        Ability::triggered(&ANOTHER_CREATURE_OR_ARTIFACT_DIES)
            .effect(&lose_life(each_opponent(), 1)),
    ])
    .card()
    .creating(&[&SERVO]);

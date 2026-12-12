//! A Siege's intrinsic triggered ability.

use super::{Ability, Designation};
use crate::counter::CounterKind;
use crate::effect::build::{exile, sequence};
use crate::effect::{CastFace, Effect, Objects, Players};
use crate::trigger::{Subject, Trigger, TriggerEvent};

/// "When the last defense counter is removed from this permanent".
const LAST_DEFENSE_COUNTER: Trigger = Trigger::of(
    TriggerEvent::LastCounterRemoved(CounterKind::Defense),
    Subject::This,
);

/// "exile it, then you may cast it transformed without paying its mana cost". The card cast is
/// the one the exile moved ([`Objects::Those`]), a new object in exile.
static DEFEATED: Effect = sequence(&[
    exile(Objects::This),
    Effect::MayCast {
        player: Players::You,
        card: Objects::Those,
        free: true,
        free_below: None,
        copy: false,
        face: CastFace::Transformed,
        within_x: false,
    },
]);

impl Ability {
    /// A Siege's intrinsic ability ([CR 310.12b]): "Sieges have the intrinsic ability “When the
    /// last defense counter is removed from this permanent, exile it, then you may cast it
    /// transformed without paying its mana cost.”" Every face with the subtype Siege lists it,
    /// and no other face does. Its printed line is reminder text, so it renders nothing.
    /// Invasion of Zendikar and Invasion of Gobakhan have it.
    ///
    /// [CR 310.12b]: https://yawgatog.com/resources/magic-rules/#R31012b
    pub const fn siege() -> Ability {
        Ability {
            designation: Designation::Siege,
            ..Ability::triggered(&LAST_DEFENSE_COUNTER).effect(&DEFEATED)
        }
    }

    /// Whether this is a Siege's intrinsic ability ([`Ability::siege`]).
    pub const fn is_siege(&self) -> bool {
        matches!(self.designation, Designation::Siege)
    }
}

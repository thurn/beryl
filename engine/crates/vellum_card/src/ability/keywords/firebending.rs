//! Firebending ([CR 702.189a]): "“Firebending N” means “Whenever this creature attacks, add N
//! {R}. Until end of combat, you don’t lose this mana as steps and phases end.”"
//!
//! [CR 702.189a]: https://yawgatog.com/resources/magic-rules/#R702189a

use super::super::OfKind;
use crate::Ability;
use crate::effect::{Effect, Players};
use crate::mana::ManaColor;
use crate::trigger::Trigger;

impl Ability {
    /// Firebending ([CR 702.189a]), with `effect` its mana: an
    /// [`Effect::AddManaUntilEndOfCombat`] of {R} for "you". The ability uses the stack and is
    /// no mana ability, and each instance triggers separately. The prelude's `firebending(n)`
    /// says "Firebending N"; a card whose N is an amount, as Firebending Student's "Firebending
    /// X, where X is this creature's power", passes its own `firebending_mana(amount)`.
    ///
    /// [CR 702.189a]: https://yawgatog.com/resources/magic-rules/#R702189a
    pub const fn firebending(effect: &'static Effect) -> Ability {
        assert!(
            matches!(
                effect,
                Effect::AddManaUntilEndOfCombat {
                    player: Players::You,
                    color: ManaColor::Red,
                    ..
                }
            ),
            "firebending adds red mana for its controller"
        );
        Ability {
            of_kind: OfKind::Firebending,
            ..Ability::triggered(&Trigger::ATTACKS).effect(effect)
        }
    }

    /// Whether this is a firebending ability ([`Ability::firebending`]).
    pub const fn is_firebending(&self) -> bool {
        matches!(self.of_kind, OfKind::Firebending)
    }
}

//! Start your engines! and max speed, the keyword and ability word of a player's speed.

use super::{Ability, AbilityKind, Designation, OfKind};
use crate::ids::ZoneSet;

impl Ability {
    /// Start your engines! ([CR 702.179a]): "Start your engines! is a static ability. If a
    /// player controls a permanent with start your engines! and that player has no speed,
    /// their speed becomes 1. This is a state-based action." It has no effect of its own: the
    /// state-based actions read it of each permanent. Walking Sarcophagus, Gastal Thrillseeker
    /// and the other Aetherdrift cards with speed have it. A card with it lists the speed's
    /// inherent ability among what it creates (`designations::SPEED`).
    ///
    /// [CR 702.179a]: https://yawgatog.com/resources/magic-rules/#R702179a
    pub const fn start_your_engines() -> Ability {
        Ability {
            of_kind: OfKind::StartYourEngines,
            zones: ZoneSet::BATTLEFIELD,
            ..Ability::of(AbilityKind::Static)
        }
    }

    /// Whether this is start your engines! ([`Ability::start_your_engines`]).
    pub const fn is_start_your_engines(&self) -> bool {
        matches!(self.of_kind, OfKind::StartYourEngines)
    }

    /// "Max speed — [ability]" ([CR 702.178a]): "“Max speed — [Ability]” means “As long as
    /// your speed is 4, this object has ‘[Ability].’”" The object has `inner` only while its
    /// controller's speed is 4, as a Class has the abilities below a level bar only from that
    /// level: a static ability applies, an activated ability can be activated and a triggered
    /// ability triggers only then. Walking Sarcophagus and Gastal Thrillseeker (static),
    /// Avishkar Raceway and Goblin Surveyor (activated).
    ///
    /// # Panics
    ///
    /// If `inner` is a spell ability or already has a designation.
    ///
    /// [CR 702.178a]: https://yawgatog.com/resources/magic-rules/#R702178a
    pub const fn max_speed(inner: Ability) -> Ability {
        assert!(!matches!(inner.kind, AbilityKind::Spell));
        assert!(matches!(inner.designation, Designation::None));
        Ability {
            designation: Designation::MaxSpeed,
            ..inner
        }
    }
}

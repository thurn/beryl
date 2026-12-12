//! Class level bars, Case keywords and ability words.

use super::{Ability, AbilityKind};
use crate::cost::Cost;
use crate::effect::{Condition, Players};
use crate::ids::TurnStep;
use crate::trigger::{Subject, Trigger, TriggerEvent};

/// A level bar, a Class ability below a bar, or a Case keyword.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Designation {
    #[default]
    None,
    LevelUp(u8),
    AtLevel(u8),
    ToSolve,
    Solved,
    /// The imprint ability word ([CR 207.2c]): ability words "have no special rules meaning".
    ///
    /// [CR 207.2c]: https://yawgatog.com/resources/magic-rules/#R2072c
    Imprint,
    /// The revolt ability word (see CR 207.2c). Its abilities ask
    /// [`Condition::PermanentLeftBattlefield`], which says what revolt means.
    Revolt,
    /// The landfall ability word (see CR 207.2c). The trigger defines when the ability triggers.
    Landfall,
    /// The enrage ability word (see CR 207.2c), on "whenever this creature is dealt damage"
    /// ([`Trigger::IS_DEALT_DAMAGE`]): Ripjaw Raptor, Ranging Raptors.
    Enrage,
    /// The coven ability word (see CR 207.2c), rendered "Coven — [text]". Its abilities ask
    /// whether their controller controls three or more creatures with different powers
    /// ([`crate::Amount::DifferentPowers`]), as Augur of Autumn and Sigardian Evangel do.
    Coven,
    /// The undergrowth ability word (see CR 207.2c), rendered "Undergrowth — [text]". Its
    /// abilities count creature cards in their controller's graveyard, as Rhizome Lurcher and
    /// Kraul Foragers do.
    Undergrowth,
    /// The inspired ability word (see CR 207.2c), rendered "Inspired — [text]", on "whenever
    /// this creature becomes untapped" ([`Trigger::BECOMES_UNTAPPED`]): Pain Seer, Hollowsage.
    Inspired,
    /// The magecraft ability word (see CR 207.2c), rendered "Magecraft — [text]", on "whenever
    /// you cast or copy an instant or sorcery spell" ([`Trigger::casts_or_copies`]): Witherbloom
    /// Apprentice, Archmage Emeritus.
    Magecraft,
    /// The max speed ability word ([`Ability::max_speed`]), rendered "Max speed — [text]":
    /// the object has the ability only while its controller's speed is 4 (see CR 702.178a).
    MaxSpeed,
    /// A Siege's intrinsic triggered ability ([`Ability::siege`]), whose printed line is only
    /// reminder text, so it renders nothing.
    Siege,
}

const YOUR_END_STEP: Trigger = Trigger::step(TurnStep::End, Players::You);

struct ClassLevel<const LEVEL: u8>;

impl<const LEVEL: u8> ClassLevel<LEVEL> {
    const TRIGGER: Trigger = Trigger::of(TriggerEvent::ClassLevel(LEVEL), Subject::This);
}

impl Ability {
    /// A Class level bar's activated ability (see CR 717.2a).
    ///
    /// # Panics
    ///
    /// If the destination level is less than two.
    pub const fn level(level: u8, cost: Cost) -> Self {
        assert!(level >= 2);
        Self {
            designation: Designation::LevelUp(level),
            ..Self::activated(cost).as_a_sorcery()
        }
    }

    /// An ability printed below a Class level bar, gained at that level and retained at
    /// higher levels (see CR 717.2a).
    ///
    /// # Panics
    ///
    /// If `level` is less than two or this is a spell ability or another designation ability.
    #[must_use]
    pub const fn at_class_level(self, level: u8) -> Self {
        assert!(level >= 2);
        assert!(!matches!(self.kind, AbilityKind::Spell));
        assert!(matches!(self.designation, Designation::None));
        Self {
            designation: Designation::AtLevel(level),
            ..self
        }
    }

    /// "When this Class becomes level N". The ability is gained at that level.
    ///
    /// # Panics
    ///
    /// If the destination level is less than two.
    pub const fn becomes_class_level<const LEVEL: u8>() -> Self {
        Self::triggered(&ClassLevel::<LEVEL>::TRIGGER).at_class_level(LEVEL)
    }

    /// "To solve — [condition]" (see CR 720.3a). The Case solves at your end step if
    /// it is still unsolved and the condition holds both at trigger and at resolution.
    pub const fn to_solve(condition: &'static Condition) -> Self {
        Self {
            designation: Designation::ToSolve,
            ..Self::triggered(&YOUR_END_STEP).only_if(condition)
        }
    }

    /// "Solved — [ability]" (see CR 720.3c and CR 702.169).
    ///
    /// # Panics
    ///
    /// If this is a spell ability or another designation ability.
    #[must_use]
    pub const fn solved(self) -> Self {
        assert!(!matches!(self.kind, AbilityKind::Spell));
        assert!(matches!(self.designation, Designation::None));
        Self {
            designation: Designation::Solved,
            ..self
        }
    }

    /// Marks this as an imprint ability (see CR 207.2c).
    ///
    /// # Panics
    ///
    /// If it already has a designation.
    #[must_use]
    pub const fn imprint(self) -> Self {
        assert!(matches!(self.designation, Designation::None));
        Self {
            designation: Designation::Imprint,
            ..self
        }
    }

    /// Marks this as a revolt ability (see CR 207.2c).
    ///
    /// # Panics
    ///
    /// If it already has a designation.
    #[must_use]
    pub const fn revolt(self) -> Self {
        assert!(matches!(self.designation, Designation::None));
        Self {
            designation: Designation::Revolt,
            ..self
        }
    }

    /// Marks a triggered ability with the landfall ability word (see CR 207.2c).
    ///
    /// # Panics
    ///
    /// If this is not a triggered ability or already has a designation.
    #[must_use]
    pub const fn landfall(self) -> Self {
        assert!(matches!(self.kind, AbilityKind::Triggered));
        assert!(matches!(self.designation, Designation::None));
        Self {
            designation: Designation::Landfall,
            ..self
        }
    }

    /// Marks a triggered ability with the inspired ability word (see CR 207.2c).
    ///
    /// # Panics
    ///
    /// If this is not a triggered ability or already has a designation.
    #[must_use]
    pub const fn inspired(self) -> Self {
        assert!(matches!(self.kind, AbilityKind::Triggered));
        assert!(matches!(self.designation, Designation::None));
        Self {
            designation: Designation::Inspired,
            ..self
        }
    }

    /// Marks a triggered ability with the enrage ability word (see CR 207.2c).
    ///
    /// # Panics
    ///
    /// If this is not a triggered ability or already has a designation.
    #[must_use]
    pub const fn enrage(self) -> Self {
        assert!(matches!(self.kind, AbilityKind::Triggered));
        assert!(matches!(self.designation, Designation::None));
        Self {
            designation: Designation::Enrage,
            ..self
        }
    }

    /// Marks a triggered ability with the magecraft ability word (see CR 207.2c).
    ///
    /// # Panics
    ///
    /// If this is not a triggered ability or already has a designation.
    #[must_use]
    pub const fn magecraft(self) -> Self {
        assert!(matches!(self.kind, AbilityKind::Triggered));
        assert!(matches!(self.designation, Designation::None));
        Self {
            designation: Designation::Magecraft,
            ..self
        }
    }

    /// Marks this as a coven ability (see CR 207.2c).
    ///
    /// # Panics
    ///
    /// If it already has a designation.
    #[must_use]
    pub const fn coven(self) -> Self {
        assert!(matches!(self.designation, Designation::None));
        Self {
            designation: Designation::Coven,
            ..self
        }
    }

    /// Marks this as an undergrowth ability (see CR 207.2c).
    ///
    /// # Panics
    ///
    /// If it already has a designation.
    #[must_use]
    pub const fn undergrowth(self) -> Self {
        assert!(matches!(self.designation, Designation::None));
        Self {
            designation: Designation::Undergrowth,
            ..self
        }
    }

    /// The designation or ability word attached to this ability, if any.
    #[inline]
    pub const fn designation(&self) -> Designation {
        self.designation
    }
}

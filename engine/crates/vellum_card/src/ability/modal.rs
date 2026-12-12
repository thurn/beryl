//! A spell or activated ability with modes (CR 700.2).

use crate::{Ability, Condition, Effect, ManaCost, ModeIx, SpecIx, TargetSpec};

use super::Interface;

/// Additional mode picks unlocked when a condition holds as the spell is cast (CR 700.2).
#[derive(Clone, Copy, Debug)]
pub struct ExtraModes {
    pub condition: Condition,
    pub max: u8,
    pub optional: bool,
}

/// The instructions for choosing from the bulleted modes of a spell.
#[derive(Clone, Copy, Debug)]
pub struct Modal {
    /// Tiered requires exactly one mode and makes its mana cost an additional cost.
    pub tiered: bool,
    pub choose: u8,
    pub repeat: bool,
    pub modes: &'static [Mode],
    pub extra: Option<&'static ExtraModes>,
    /// Spree ([CR 702.172a](https://yawgatog.com/resources/magic-rules/#R702172a)): "Spree
    /// means 'Choose one or more modes. As an additional cost to cast this spell, pay the costs
    /// associated with those modes.'"
    pub spree: bool,
}

/// One bulleted instruction, with its own instances of the word "target".
#[derive(Clone, Copy, Debug)]
pub struct Mode {
    /// Additional mana to cast the spell with this mode.
    pub cost: ManaCost,
    /// The name printed before this mode's instructions, if any.
    pub label: Option<&'static str>,
    pub effect: &'static Effect,
    pub targets: &'static [TargetSpec],
}

impl Mode {
    pub const fn new(effect: &'static Effect, targets: &'static [TargetSpec]) -> Self {
        Self {
            effect,
            targets,
            cost: ManaCost::NONE,
            label: None,
        }
    }

    #[must_use]
    pub const fn costed(self, cost: ManaCost, label: Option<&'static str>) -> Self {
        Self {
            cost,
            label,
            ..self
        }
    }

    /// The same effect and targets in the form used to inspect a spell ability.
    pub const fn ability(&self) -> Ability {
        Ability::spell().targeting(self.targets).effect(self.effect)
    }
}

impl Ability {
    /// A spell ability that chooses which instructions it will follow as it is cast.
    pub const fn modal(modal: &'static Modal) -> Ability {
        Ability {
            interface: Interface::Modal(modal),
            ..Ability::spell()
        }
    }

    /// An activated ability with cost `cost` whose controller chooses its modes as they
    /// activate it ([CR 700.2a]): "The controller of a modal spell or activated ability chooses
    /// the mode(s) as part of casting that spell or activating that ability." Ransom Note's
    /// "{2}, Sacrifice this artifact: Choose one —" and Cankerbloom's "{1}, Sacrifice this
    /// creature: Choose one —".
    ///
    /// [CR 700.2a]: https://yawgatog.com/resources/magic-rules/#R7002a
    ///
    /// A mode may start a rule change, as goad does: the ability's own rule
    /// ([`Ability::rule`]) is that mode's, so the game numbers it. At most one mode may start
    /// one (`vellum_kernel`'s payable check).
    pub const fn activated_modal(cost: crate::Cost, modal: &'static Modal) -> Ability {
        let mut rule = None;
        let mut i = 0;
        while i < modal.modes.len() {
            if let Some(started) = modal.modes[i].effect.starts() {
                rule = Some(started);
            }
            i += 1;
        }
        Ability {
            interface: Interface::Modal(modal),
            rule,
            ..Ability::activated(cost)
        }
    }

    /// This modal spell ability with `modal` in place of its modes, and all else kept.
    #[must_use]
    pub const fn with_modes(self, modal: &'static Modal) -> Ability {
        assert!(self.modes().is_some(), "only a modal spell has modes");
        Ability {
            interface: Interface::Modal(modal),
            ..self
        }
    }

    /// The effect data it resolves with: its effect, or each of its modes' effects for a
    /// modal spell. None for a Rust body, which nothing can read.
    pub fn data_effects(&self) -> impl Iterator<Item = &'static Effect> + use<> {
        let body = match self.body() {
            super::Behavior::Data(effect) => Some(effect),
            super::Behavior::Custom(_) => None,
        };
        let modes = self.modes().map_or(&[][..], |modal| modal.modes);
        body.into_iter().chain(modes.iter().map(|mode| mode.effect))
    }

    /// The instructions and choices of a modal spell, if this is its spell ability.
    #[inline]
    pub const fn modes(&self) -> Option<&'static Modal> {
        match self.interface {
            Interface::Modal(modal) => Some(modal),
            Interface::Targets(_) | Interface::Product { .. } => None,
        }
    }
}

/// The chosen modes, packed into four nibbles. Each nibble holds a mode's printed index
/// plus one, or zero for an unused pick. Picks are stored in printed order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ModePicks([u8; 2]);

impl ModePicks {
    pub const MAX_MODES: usize = 8;
    pub const MAX_PICKS: u8 = 4;

    pub fn len(self) -> u8 {
        let used = u16::BITS - u16::from_le_bytes(self.0).leading_zeros();
        u8::try_from(used.div_ceil(4)).expect("the number of used nibbles in a u16")
    }

    pub const fn is_empty(self) -> bool {
        u16::from_le_bytes(self.0) == 0
    }

    pub fn iter(self) -> impl Iterator<Item = ModeIx> {
        let packed = u16::from_le_bytes(self.0);
        (0..self.len()).map(move |at| {
            let digit = ((packed >> (4 * at)) & 0xf) as u8;
            ModeIx::new(digit - 1)
        })
    }

    pub fn count(self, mode: ModeIx) -> u8 {
        self.iter()
            .fold(0, |count, picked| count + u8::from(picked == mode))
    }

    /// Adds one pick and keeps the picks in printed order.
    #[must_use]
    pub fn with(self, mode: ModeIx) -> Self {
        assert!(self.len() < Self::MAX_PICKS && mode.index() < Self::MAX_MODES);
        let at = self
            .iter()
            .take_while(|old| old.index() <= mode.index())
            .count();
        let shift = at * 4;
        let lower = (1 << shift) - 1;
        let digit = u16::from(mode.get()) + 1;
        let packed = u16::from_le_bytes(self.0);
        Self(((packed & lower) | (digit << shift) | ((packed & !lower) << 4)).to_le_bytes())
    }
}

impl Modal {
    /// A spell with Tiered chooses and pays for exactly one mode, even if its cost is {0}.
    pub const fn tiered(modes: &'static [Mode]) -> Self {
        Self {
            tiered: true,
            choose: 1,
            repeat: false,
            modes,
            extra: None,
            spree: false,
        }
    }

    /// A spell with spree ([CR 702.172a]) chooses one or more of `modes`, each at most once,
    /// and pays the cost of each mode it chose (each mode is [`Mode::costed`]): Three Steps
    /// Ahead, Return the Favor, Great Train Heist.
    ///
    /// [CR 702.172a]: https://yawgatog.com/resources/magic-rules/#R702172a
    pub const fn spree(modes: &'static [Mode]) -> Self {
        Self {
            tiered: false,
            choose: 1,
            repeat: false,
            modes,
            extra: None,
            spree: true,
        }
    }

    pub const fn has_mode_costs(&self) -> bool {
        let mut i = 0;
        while i < self.modes.len() {
            if !self.modes[i].cost.is_empty() {
                return true;
            }
            i += 1;
        }
        self.tiered
    }

    /// The chosen modes, repeated as picked and in printed order.
    pub fn chosen(&self, picks: ModePicks) -> impl Iterator<Item = &'static Mode> + use<> {
        let modes = self.modes;
        picks.iter().map(move |ix| &modes[ix.index()])
    }

    /// The mode occurrence and its local spec for a spec in the spell's combined target list.
    pub fn target(&self, picks: ModePicks, spec: SpecIx) -> Option<(&'static Mode, SpecIx)> {
        let mut index = spec.index();
        for mode in self.chosen(picks) {
            if index < mode.targets.len() {
                return Some((
                    mode,
                    SpecIx::new(u8::try_from(index).expect("an index within the spell's specs")),
                ));
            }
            index -= mode.targets.len();
        }
        None
    }
}

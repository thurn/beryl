//! Inspection queries on an [`Ability`]'s body: what resolving it may do or read.

use super::{Ability, Behavior};
use crate::RuleChange;
use crate::effect::{Drawers, Effect, Objects};
use crate::index::SpecIx;
use crate::target::{Takes, TargetKind};

impl Ability {
    /// Visits the rule change named by this ability and any additional changes its
    /// instructions start, in order.
    pub fn try_for_each_rule<E>(
        &self,
        mut visit: impl FnMut(&'static RuleChange) -> Result<(), E>,
    ) -> Result<(), E> {
        let Some(first) = self.rule() else {
            return Ok(());
        };
        visit(first)?;
        if let Behavior::Data(effect) = self.body() {
            effect.try_for_each_started_rule(|rule| {
                if core::ptr::eq(rule, first) {
                    Ok(())
                } else {
                    visit(rule)
                }
            })?;
        }
        Ok(())
    }

    /// Whether resolving this may ask a player to choose: what its effect data says
    /// ([`Effect::asks`]), or for a Rust body, which nothing can read, what its registration
    /// says ([`super::Says::asks`]).
    pub const fn asks(&self) -> bool {
        if let Some(modal) = self.modes() {
            let mut i = 0;
            while i < modal.modes.len() {
                if modal.modes[i].effect.asks() {
                    return true;
                }
                i += 1;
            }
            return false;
        }
        match self.body {
            Behavior::Data(effect) => effect.asks(),
            Behavior::Custom(custom) => custom.says().asks,
        }
    }

    /// Which players resolving this may make draw a card: what its effect data says
    /// ([`Effect::drawers`]), and any player for a Rust body, which nothing can read.
    pub fn drawers(&self) -> Drawers {
        if let Some(modal) = self.modes() {
            return modal
                .modes
                .iter()
                .fold(Drawers::Nobody, |all, mode| all.or(mode.effect.drawers()));
        }
        match self.body {
            Behavior::Data(effect) => effect.drawers(),
            Behavior::Custom(_) => Drawers::Anyone,
        }
    }

    /// Whether resolving this may put a permanent onto the battlefield other than as the
    /// resolving permanent spell: what its effect data says ([`Effect::may_enter_permanent`]),
    /// and always for a Rust body, which nothing can read.
    pub fn may_enter_permanent(&self) -> bool {
        if let Some(modal) = self.modes() {
            return modal
                .modes
                .iter()
                .any(|mode| mode.effect.may_enter_permanent());
        }
        match self.body {
            Behavior::Data(effect) => effect.may_enter_permanent(),
            Behavior::Custom(_) => true,
        }
    }

    /// Whether the effect creates a token copy of this ability's own permanent.
    pub fn copies_permanent_source(&self) -> bool {
        matches!(self.body, Behavior::Data(effect) if effect.any(&|instruction| {
            matches!(instruction, Effect::CreateCopies { of: Objects::This, .. })
        }))
    }

    /// Whether this body can suspend resolution to play a new game.
    pub const fn starts_subgame(&self) -> bool {
        if let Some(modal) = self.modes() {
            let mut i = 0;
            while i < modal.modes.len() {
                if modal.modes[i].effect.starts_subgame() {
                    return true;
                }
                i += 1;
            }
            return false;
        }
        match self.body {
            Behavior::Custom(custom) => custom.says().starts_subgame,
            Behavior::Data(effect) => effect.starts_subgame(),
        }
    }

    /// The objects its effect needs one of to do anything, where the game can be asked for
    /// them before the ability is activated ([`Effect::needs`]): the cards exiled with its
    /// source, say, and not a target or what an instruction did. With none of them,
    /// activating it is legal all the same
    /// ([CR 602.2](https://yawgatog.com/resources/magic-rules/#R6022): "To activate an
    /// ability is to put it onto the stack and pay its costs"), and paying its cost still
    /// changes the game, so full control and the exact stops offer it. No player under the
    /// smart stops is offered it, search and rollouts included: every line stays legal, since
    /// a player may always pass instead
    /// ([CR 117.3d](https://yawgatog.com/resources/magic-rules/#R1173d)). A Rust body is
    /// code, which nothing can read.
    #[inline]
    pub const fn needs(&self) -> Option<Objects> {
        match self.body {
            Behavior::Data(effect) if self.needy => effect.needs(),
            Behavior::Data(_) | Behavior::Custom(_) => None,
        }
    }

    /// The mana its controller must pay as it resolves for it to do anything
    /// ([`Effect::rests_on`]): "you may pay {1}{C}. If you do, gain control of target
    /// creature". While they can't pay it, the targets it announces as it goes on the stack
    /// change nothing it does, so the engine may choose them for a player it hides pointless
    /// choices from. A Rust body is code, which nothing can read.
    #[inline]
    pub const fn rests_on(&self) -> Option<crate::ManaCost> {
        match self.body {
            Behavior::Data(effect) => effect.rests_on(),
            Behavior::Custom(_) => None,
        }
    }

    /// Whether this takes what is chosen for its `target`th instance of the word "target"
    /// from its controller in the way `how` names, a permanent removed from the battlefield
    /// or a spell countered: what its effect data does to a target that may be one
    /// ([`Effect::takes`]), or for a Rust body what its registration says
    /// ([`super::Says::takes`]).
    pub fn takes_target(&self, target: SpecIx, how: Takes) -> bool {
        let Some(spec) = self.targets().get(target.index()) else {
            return false;
        };
        match self.body {
            Behavior::Data(effect) => {
                let may_be = match how {
                    Takes::Removal => spec.kind == TargetKind::Permanent,
                    Takes::Counter => {
                        spec.kind == TargetKind::Spell || spec.kind.abilities().is_some()
                    }
                };
                (may_be || spec.kind == TargetKind::SpellOrPermanent) && effect.takes(target, how)
            }
            Behavior::Custom(custom) => {
                custom.says().takes.get(target.index()).copied().flatten() == Some(how)
            }
        }
    }

    /// Whether its effect or its intervening "if" reads what its cost took
    /// ([`Objects::Paid`]). A Rust body names nothing of the vocabulary.
    pub const fn names_paid(&self) -> bool {
        if let Some(modal) = self.modes() {
            let mut i = 0;
            while i < modal.modes.len() {
                if modal.modes[i].effect.names_paid() {
                    return true;
                }
                i += 1;
            }
            return false;
        }
        let condition = match self.condition {
            Some(condition) => condition.names_paid(),
            None => false,
        };
        condition
            || match self.body {
                Behavior::Data(effect) => effect.names_paid(),
                Behavior::Custom(_) => false,
            }
    }
}

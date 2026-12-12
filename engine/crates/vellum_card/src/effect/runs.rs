//! Asking an effect whether it can run an instruction of some kind, so that what a prompt
//! says can follow what the ability that asks does.

use super::{Branches, CastFace, Effect, KeywordEffect};
use crate::ability::{Ability, Behavior};

impl Effect {
    /// Whether this instruction, or one it can run (inside a sequence, a condition, a "may" or
    /// a repeat), is one that `is` accepts.
    pub fn runs(&self, is: &dyn Fn(&Effect) -> bool) -> bool {
        if is(self) {
            return true;
        }
        match self.branches() {
            Branches::Sequence(effects) => effects.iter().any(|effect| effect.runs(is)),
            Branches::If {
                then, otherwise, ..
            } => then.runs(is) || otherwise.is_some_and(|effect| effect.runs(is)),
            Branches::May(effect)
            | Branches::Unless(effect, _)
            | Branches::ForEachPlayer(effect)
            | Branches::ForEachObject(effect)
            | Branches::WhenFound(effect) => effect.runs(is),
            Branches::Repeat { body, action, .. } => {
                body.runs(is) || action.is_some_and(|effect| effect.runs(is))
            }
            Branches::Table(rows) => rows
                .iter()
                .any(|row| row.effect.iter().any(|effect| effect.runs(is))),
            Branches::Single => false,
        }
    }
}

impl Ability {
    /// Whether the ability's effect can tell a permanent to connive
    /// ([`KeywordEffect::Connive`]), as Ledger Shredder's and Raffine's Informant's do.
    pub fn connives(&self) -> bool {
        self.runs_effect(&|effect| matches!(effect, Effect::Keyword(KeywordEffect::Connive { .. })))
    }

    /// Whether the ability's effect can let a player play a card ([`CastFace::Played`]), as
    /// Shelldock Isle's and Mosswort Bridge's play of the card they hid.
    pub fn plays_a_card(&self) -> bool {
        self.runs_effect(&|effect| {
            matches!(
                effect,
                Effect::MayCast {
                    face: CastFace::Played,
                    ..
                }
            )
        })
    }

    fn runs_effect(&self, is: &dyn Fn(&Effect) -> bool) -> bool {
        matches!(self.body(), Behavior::Data(effect) if effect.runs(is))
    }
}

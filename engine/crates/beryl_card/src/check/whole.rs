//! What the check asks of an ability's effect as a whole, rather than of each instruction.

use super::{Checked, Malformed};
use crate::effect::{Branches, Effect};

/// What the check asks of an ability's effect as a whole.
pub(super) const fn whole(effect: &Effect) -> Checked {
    if rule_changes(effect) > 1 {
        Err(Malformed::Rules)
    } else {
        Ok(())
    }
}

/// How many of `effect`'s instructions start a rule change ([`Effect::ChangeRule`]).
const fn rule_changes(effect: &Effect) -> usize {
    match effect.branches() {
        Branches::Sequence(effects) => {
            let mut count = 0;
            let mut i = 0;
            while i < effects.len() {
                count += rule_changes(&effects[i]);
                i += 1;
            }
            count
        }
        Branches::If {
            then, otherwise, ..
        } => {
            rule_changes(then)
                + match otherwise {
                    Some(otherwise) => rule_changes(otherwise),
                    None => 0,
                }
        }
        Branches::May(effect)
        | Branches::Unless(effect, _)
        | Branches::ForEachPlayer(effect)
        | Branches::ForEachObject(effect)
        | Branches::WhenFound(effect) => rule_changes(effect),
        Branches::Repeat { body, action, .. } => {
            rule_changes(body)
                + match action {
                    Some(action) => rule_changes(action),
                    None => 0,
                }
        }
        Branches::Single => {
            if effect.started_rule().is_some() {
                1
            } else {
                0
            }
        }
    }
}

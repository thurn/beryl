//! Wording for conditions about who controls a permanent.

use crate::{Condition, Effect, Filter, Objects, Zone};

use super::super::filters::Kind;
use super::{Ctx, without_you};

impl Ctx {
    /// A condition about the controller of the permanent just put onto the battlefield.
    pub(in crate::render) fn condition_after(
        &mut self,
        condition: Condition,
        previous: Option<&Effect>,
    ) -> String {
        if let Condition::Is(Objects::Those, Filter::Whose(players)) = condition {
            let objects = match previous {
                Some(Effect::ReturnToBattlefield(objects)) => Some(*objects),
                Some(Effect::PutOntoBattlefield(onto)) => Some(onto.objects),
                _ => None,
            };
            if let Some(objects) = objects {
                let what = if self.is_plural(objects) {
                    "they"
                } else {
                    "it"
                };
                let whose = self.possessive(*players);
                return format!("{what} entered under {whose} control");
            }
        }
        self.condition(condition)
    }

    /// "you control a Wizard", "you control an artifact": at least one permanent you control.
    pub(super) fn controls_one(&mut self, objects: Objects) -> Option<String> {
        let (pool, other) = if let Objects::Other(pool) = objects {
            (*pool, true)
        } else {
            (objects, false)
        };
        let Objects::All {
            zone: Zone::Battlefield,
            filter,
        } = pool
        else {
            return None;
        };
        if let Some(rest) = without_you(filter) {
            let noun = self.noun(rest, Kind::Permanent).indefinite(Kind::Permanent);
            if other {
                Some(format!("you control {noun} other than {}", self.this))
            } else {
                Some(format!("you control {noun}"))
            }
        } else if !other && matches!(filter, Filter::ColorWords(_)) {
            let noun = self
                .noun(filter, Kind::Permanent)
                .indefinite(Kind::Permanent);
            Some(format!("any player controls {noun}"))
        } else {
            None
        }
    }
}

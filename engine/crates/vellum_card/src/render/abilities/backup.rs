//! Backup's keyword line ([CR 702.165a]), with Oracle's reminder text.
//!
//! [CR 702.165a]: https://yawgatog.com/resources/magic-rules/#R702165a

use super::{Ability, Ctx};
use crate::continuous::Modification;
use crate::counter::CounterKind;
use crate::effect::{Amount, Effect, Objects};
use crate::render::words::number;
use crate::trigger::TriggerEvent;
use crate::{Behavior, Duration, SpecIx};

impl Ctx {
    /// "Backup 1 (When this creature enters, put a +1/+1 counter on target creature. If that's
    /// another creature, it gains the following ability until end of turn.)", of the ability
    /// the `backup!` phrase makes: an enters trigger with one creature target that puts N
    /// +1/+1 counters on it and then modifies the other creatures it names until end of turn.
    /// The reminder says "ability" or "abilities" by how many the grants hold.
    pub(super) fn backup_line(&self, ability: &Ability, reminder: bool) -> Option<String> {
        let Behavior::Data(Effect::Sequence(
            [
                Effect::AddCounters {
                    objects: Objects::Target(first),
                    kind: CounterKind::PlusOne,
                    count: Amount::Fixed(n),
                },
                Effect::Modify {
                    objects: Objects::Other(Objects::Target(second)),
                    modifications,
                    duration: Duration::EndOfTurn,
                },
            ],
        )) = ability.body()
        else {
            return None;
        };
        if *first != SpecIx::new(0) || *second != SpecIx::new(0) || *n == 0 {
            return None;
        }
        if !ability
            .trigger()
            .is_some_and(|trigger| trigger.is_this(TriggerEvent::Enters))
        {
            return None;
        }
        if !reminder {
            return Some(format!("Backup {n}"));
        }
        let grants: u32 = modifications
            .iter()
            .map(|modification| {
                // A keyword is one ability each; any other modification is one granted ability.
                if let Modification::AddKeywords(keywords) = modification {
                    keywords.0.count_ones()
                } else {
                    1
                }
            })
            .sum();
        let counters = if *n == 1 {
            "a +1/+1 counter".to_owned()
        } else {
            format!("{} +1/+1 counters", number(*n))
        };
        let gains = if grants == 1 {
            "the following ability"
        } else {
            "the following abilities"
        };
        Some(format!(
            "Backup {n} (When {} enters, put {counters} on target creature. If that's another \
             creature, it gains {gains} until end of turn.)",
            self.this
        ))
    }
}

//! The wording of counters-put triggers: "whenever one or more +1/+1 counters are put on this
//! creature", "whenever a counter is put on another creature you control".

use super::Ctx;
use super::filters::Kind;
use super::words::with_article;
use crate::counter::CounterKind;
use crate::trigger::{Subject, Trigger};

impl Ctx {
    /// [`crate::TriggerEvent::CountersPut`]: the batched form says "one or more", the other
    /// one counter.
    pub(super) fn counters_put_text(
        &mut self,
        trigger: &Trigger,
        kind: Option<CounterKind>,
    ) -> String {
        let counter = kind.map_or("counter".to_owned(), |kind| {
            format!("{} counter", kind.name())
        });
        let counters = if trigger.batched {
            format!("one or more {counter}s are")
        } else {
            format!("{} is", with_article(&counter))
        };
        let on = match trigger.subject {
            Subject::This | Subject::ThisOr(_) => self.this.clone(),
            Subject::AttachedTo => self.attached_to(),
            Subject::A(filter) => self
                .noun(filter, Kind::Permanent)
                .indefinite(Kind::Permanent),
            Subject::Another(filter) => format!(
                "another {}",
                self.noun(filter, Kind::Permanent).singular(Kind::Permanent)
            ),
            Subject::Carried(filter) => format!(
                "that {}",
                self.noun(filter, Kind::Permanent).singular(Kind::Permanent)
            ),
            Subject::AttackingYouOrYourPlaneswalkers => "a creature".to_owned(),
        };
        format!("whenever {counters} put on {on}")
    }
}

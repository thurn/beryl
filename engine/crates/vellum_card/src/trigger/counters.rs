//! Counters put on a permanent: "whenever one or more +1/+1 counters are put on this
//! creature".

use super::{Subject, Trigger, TriggerEvent};
use crate::counter::CounterKind;

impl Trigger {
    /// "Whenever a [kind] counter is put on [subject]", once for each counter, or with `None`
    /// "whenever a counter is put on" ([`TriggerEvent::CountersPut`]). Its
    /// [`Trigger::batched`] form is "whenever one or more [kind] counters are put on
    /// [subject]". The trigger's object is the permanent, which an effect names as
    /// [`crate::Objects::TriggeredOn`], and its amount the number of counters put
    /// ([`crate::Amount::Carried`]).
    ///
    /// Sharktocrab's "Whenever one or more +1/+1 counters are put on this creature":
    ///
    /// ```
    /// use vellum_card::prelude::*;
    /// use vellum_card::Subject;
    ///
    /// const TRIGGER: Trigger =
    ///     Trigger::counters_put(Some(CounterKind::PlusOne), Subject::This).batched();
    /// ```
    ///
    /// Emperor of Bones's and Basking Broodscale's are the same, and Constable of the
    /// Realm's.
    pub const fn counters_put(kind: Option<CounterKind>, subject: Subject) -> Trigger {
        Trigger::of(TriggerEvent::CountersPut(kind), subject)
    }
}

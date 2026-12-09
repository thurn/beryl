//! A stop that the work asks of itself: [`Activity::stop_itself`] and
//! [`Activity::withdraw_own_stop`].
//!
//! On 2026-12-08 a landing ran a 28-minute check after `staging` already held a copy of its
//! change. Its gate could only be cut short by `ignite stop`, whose reply says the verb was
//! stopped. A landing that sees `staging` holds its change ends the gate's commands this way
//! instead, and then answers that there is nothing to land.

use super::{Activity, Stop, lock};

impl Stop {
    /// Whether the work must stop, whoever asked.
    pub(super) fn asked(&self) -> bool {
        matches!(self, Stop::Asked | Stop::Itself)
    }
}

impl Activity {
    /// Ends the work's commands and refuses new ones, as an outside request to stop does, for a
    /// reason of the work's own that it means to answer itself: its reply is not replaced with
    /// the reply of a stopped verb once [`Activity::withdraw_own_stop`] withdraws it. False, and
    /// nothing changes, when a stop was already asked or stopping is refused.
    pub fn stop_itself(&self) -> bool {
        let mut state = lock(&self.state);
        if state.stop != Stop::Running {
            return false;
        }
        state.stop = Stop::Itself;
        drop(state);
        self.changed.notify_all();
        true
    }

    /// Withdraws a stop that [`Activity::stop_itself`] asked for, so the work may go on and
    /// answer as it chooses. A stop that someone else asked for meanwhile stays. Returns
    /// whether the work's own stop was withdrawn.
    pub fn withdraw_own_stop(&self) -> bool {
        let mut state = lock(&self.state);
        if state.stop != Stop::Itself {
            return false;
        }
        state.stop = Stop::Running;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Kind, Steps, Work};
    use std::sync::Arc;

    #[test]
    fn a_stop_someone_else_asks_while_the_work_stops_itself_is_not_withdrawn() {
        let steps = Steps::new(Arc::new(ignite_core::time::SystemClock));
        let activity = steps.begin(Kind::Verb("land".to_owned()), Work::default());
        assert!(activity.stop_itself());
        assert!(activity.stop_requested() && activity.cancelled());
        assert!(activity.withdraw_own_stop());
        assert!(!activity.stop_requested());

        assert!(activity.stop_itself());
        activity.request_stop().unwrap();
        assert!(!activity.withdraw_own_stop());
        assert!(activity.stop_requested());
        assert!(!activity.stop_itself());
    }
}

//! The scheduler's reasons for keeping an activity's commands queued.

use std::sync::{Arc, Weak};

use crate::sched::Admission;

use super::{Activity, lock};

impl Activity {
    pub(crate) fn track_admission(&self, wait: &Arc<Admission>) {
        let mut admission = lock(&self.admission);
        admission.retain(|old| old.strong_count() > 0);
        admission.push(Arc::downgrade(wait));
    }

    /// Admission evidence is independent of the step and wait clocks. Changes in free cores or
    /// memory do not count as progress by the verb.
    pub(crate) fn admission_waits(&self) -> Vec<String> {
        lock(&self.admission)
            .iter()
            .filter_map(Weak::upgrade)
            .filter_map(|wait| wait.describe())
            .collect()
    }
}

use ignite_core::tipround::{TIP_STALL_SECONDS, TipActivity};

use super::SelfUpdate;

impl SelfUpdate {
    /// Gives a live round time to finish checking the hub's selected candidate before the
    /// restart would stop it. If the branch already contains the candidate, the round can
    /// only be doing follow-up work. A failed read leaves the ordinary restart timing in force.
    pub(super) fn wait_for_tip_round(
        &self,
        activity: Option<&dyn Fn() -> Option<TipActivity>>,
    ) -> bool {
        let now = self.clock.now();
        if self
            .window()
            .tip_round_deadline()
            .is_some_and(|deadline| now >= deadline)
        {
            return false;
        }
        let Some(round) = activity.and_then(|activity| activity()) else {
            return false;
        };
        if now.seconds_since(round.progress_at) >= TIP_STALL_SECONDS as f64
            || !matches!(self.hub.tip_candidate(), Ok(Some(candidate)) if candidate.commit == round.commit)
        {
            return false;
        }
        let Ok(promoted) = self.git.tip(&self.promotion_branch) else {
            return false;
        };
        if promoted == round.commit || self.git.is_ancestor(&round.commit, &promoted) != Ok(false) {
            return false;
        }
        self.window().hold_tip_round(self.clock.now(), round.handle)
    }
}

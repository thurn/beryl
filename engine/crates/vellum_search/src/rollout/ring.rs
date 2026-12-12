//! The rollout policy's answer to the Ring tempting the seat ([`Purpose::RingBearer`]): which
//! creature becomes its Ring-bearer.
//!
//! The default answer, the first creature offered, would often make a mana creature or a
//! blocker the Ring-bearer, which the Ring's evasion and attack triggers do little for. The
//! policy takes the creature with the greatest power, which creatures with greater power can
//! block least, then the current Ring-bearer, then the earliest offered. It reads only the
//! seat's own creatures, which are offered to it, and its own Ring-bearer.
//!
//! [`Purpose::RingBearer`]: vellum_engine::card::Purpose::RingBearer

use vellum_engine::{Choice, Decision, Layout, Number as _};

use super::Pick;
use super::policy::Policy;

impl<L: Layout> Policy<'_, L> {
    /// The answer to a [`Purpose::RingBearer`] choice.
    ///
    /// [`Purpose::RingBearer`]: vellum_engine::card::Purpose::RingBearer
    pub(super) fn ring_bearer(&self, d: &Decision<L>, pick: &mut Pick<'_, '_>) -> Choice {
        let current = self.obs.shown().ring_bearer(self.me);
        pick.choose_fixed(d, |c| {
            let slot = c.object()?;
            let power = i32::try_from(self.obs.derived(slot).power.to_i64()).ok()?;
            Some(power.saturating_mul(2) + i32::from(current == Some(slot)))
        })
    }
}

//! The rollout policy's answer to learn ([`Purpose::Learn`]): which of its actions to take.
//!
//! The default answer, the first option, would discard a card whenever no Lesson card is
//! outside the game, and so throw away a spell the seat needs. The policy takes the Lesson
//! when one is offered, since a card brought in costs nothing. Otherwise it discards a card to
//! draw one only when it holds a land it can spare, with four or more lands already on its
//! battlefield, and does nothing otherwise. It reads only its own hand and battlefield.
//!
//! [`Purpose::Learn`]: vellum_engine::card::Purpose::Learn

use vellum_engine::card::Purpose;
use vellum_engine::{Choice, Decision, Layout, Opt, UnsignedNumber as _, Zone, ZoneKey};

use super::Pick;
use super::policy::Policy;

/// The lands on the battlefield at which a land in hand is spare.
const SPARE_AT: u32 = 4;

impl<L: Layout> Policy<'_, L> {
    /// The answer to a [`Purpose::Learn`] choice: the Lesson, else the discard when a land in
    /// hand is spare, else nothing.
    ///
    /// [`Purpose::Learn`]: vellum_engine::card::Purpose::Learn
    pub(super) fn learn(&self, d: &Decision<L>, pick: &mut Pick<'_, '_>) -> Choice {
        let mine = |zone| self.obs.zone(ZoneKey::Of(self.me, zone));
        let spare = mine(Zone::Hand).filter(|s| self.is_land(s)).count() > 0
            && mine(Zone::Battlefield).filter(|s| self.is_land(s)).count() >= SPARE_AT;
        pick.choose_fixed(d, |c| match c.option() {
            Some(Opt::Number(n)) => match n.to_u8_saturating() {
                Purpose::LEARN_LESSON => Some(2),
                Purpose::LEARN_REDRAW if spare => Some(1),
                Purpose::LEARN_NOTHING => Some(0),
                _ => None,
            },
            _ => None,
        })
    }
}

//! The rollout policy's timing for activated abilities with an activation limit: boast after
//! combat damage, and power-up at its reduced cost.

use vellum_engine::card::{Ability, Limit};
use vellum_engine::state::Tracker;
use vellum_engine::{Layout, TurnStep};

use super::Policy;

/// The score of a power-up activation at its full cost: above passing, below every other play,
/// so that a rollout spends its mana on a spell or another ability first.
const FULL_POWER_UP: i32 = 2;

impl<L: Layout> Policy<'_, L> {
    /// The score of activating `a` of the permanent in `slot` where its limit decides it, or
    /// `None` where it is scored as any other activation. A boast can be activated once each
    /// turn, from the time its creature attacks, so it waits until combat damage is dealt,
    /// when blocks and damage have shown what the creature did. A power-up ability can be
    /// activated only once, so at its full cost it ranks below every other play. Both read
    /// only what every player sees: the step, and whether the permanent entered this turn.
    #[cold]
    #[inline(never)]
    pub(super) fn limited_worth(&self, slot: L::Slot, a: &Ability) -> Option<i32> {
        match a.limit() {
            Limit::Boast => {
                let after_damage = matches!(
                    self.obs.turn().step(),
                    TurnStep::CombatDamage
                        | TurnStep::EndOfCombat
                        | TurnStep::PostcombatMain
                        | TurnStep::End
                        | TurnStep::Cleanup
                );
                (!after_damage).then_some(0)
            }
            Limit::PowerUp
                if !self.obs.tracked(Tracker::EnteredThisTurn, slot) && a.targets().is_empty() =>
            {
                Some(FULL_POWER_UP)
            }
            Limit::None | Limit::OnceEachTurn | Limit::Exhaust | Limit::PowerUp => None,
        }
    }
}

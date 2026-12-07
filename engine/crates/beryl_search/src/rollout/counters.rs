//! The rollout policy's answer to how many of a player's counters to pay
//! ([`Purpose::PayAnyCounters`]), as Wrath of the Skies asks: "you may pay any amount of {E}.
//! Destroy each artifact, creature, and enchantment with mana value less than or equal to the
//! amount of {E} paid this way."
//!
//! The default answer, the first option, would pay 0 and still destroy every permanent of
//! mana value 0, and paying everything would destroy the deciding player's own board too. So
//! the policy reads the filter that compares mana value with the amount paid and scores each
//! amount by what it takes from the opponent less what it takes from the decider. The options
//! are listed from 0 up and the first of equal scores wins, so the policy pays the least
//! that reaches the best score, keeping the rest of the counters.
//!
//! [`Purpose::PayAnyCounters`]: beryl_engine::card::Purpose::PayAnyCounters

use beryl_engine::card::{Amount, Node, Words};
use beryl_engine::filter::{Evaluate as _, Filter};
use beryl_engine::state::StackEntry;
use beryl_engine::{Choice, Decision, Layout, Number as _, Opt};

use super::policy::Policy;
use super::Pick;

impl<L: Layout> Policy<'_, L> {
    /// The answer to a [`Purpose::PayAnyCounters`] choice: the least amount with the best
    /// score ([`Policy::counter_payment_score`]).
    ///
    /// [`Purpose::PayAnyCounters`]: beryl_engine::card::Purpose::PayAnyCounters
    pub(super) fn pay_any_counters(&self, d: &Decision<L>, pick: &mut Pick<'_, '_>) -> Choice {
        let stakes = self.counter_payment_stakes();
        pick.choose_fixed(d, |c| match c.option() {
            Some(Opt::Number(n)) => Some(Self::counter_payment_score(&stakes, n)),
            _ => None,
        })
    }

    /// For each permanent the resolving instruction after the payment would act on whatever
    /// was paid, its mana value and its worth: positive for the opponent's, negative for the
    /// deciding player's own. Empty when the resolving spell or ability reads the amount paid
    /// through no mana-value filter, so that paying more scores nothing.
    #[cold]
    #[inline(never)]
    fn counter_payment_stakes(&self) -> Vec<(u64, i64)> {
        let Some(filter) = self.paid_amount_filter() else {
            return Vec::new();
        };
        let s = self.obs.shown();
        // As in `Policy::sweep`, the filter is read as printed, and the mana-value part of it
        // passes every permanent here: each one's own mana value is compared with each amount.
        let printed = &Words::NONE;
        self.obs
            .battlefield()
            .iter()
            .filter(|&&slot| filter.matches_x(s, self.t, slot, self.me, printed, u32::MAX))
            .map(|&slot| {
                let v = i64::from(self.value(slot));
                let mult = i64::try_from(s.multiplicity(slot)).unwrap_or(i64::MAX);
                let weighted = v.saturating_mul(mult);
                let signed = if self.obs.controller(slot) == self.me {
                    -weighted
                } else {
                    weighted
                };
                (s.mana_value(self.t, slot), signed)
            })
            .collect()
    }

    /// The score of paying `n`: the worth of the permanents in `stakes` with mana value `n` or
    /// less, the opponent's counting for and the decider's against.
    fn counter_payment_score(stakes: &[(u64, i64)], n: L::Count) -> i32 {
        let n = u64::try_from(n.to_i64()).unwrap_or(0);
        let total = stakes
            .iter()
            .filter(|&&(mana_value, _)| mana_value <= n)
            .map(|&(_, v)| v)
            .fold(0i64, i64::saturating_add);
        i32::try_from(total.clamp(i64::from(i32::MIN), i64::from(i32::MAX))).unwrap_or(0)
    }

    /// The filter of the spell or ability on top of the stack, the one resolving, that compares
    /// mana value with the amount just paid ([`Amount::ThatMany`]): the whole filter, with its
    /// card types, as a walk meets it before the parts inside it.
    #[allow(
        clippy::disallowed_methods,
        reason = "reads the ability of the top stack entry"
    )]
    fn paid_amount_filter(&self) -> Option<Filter> {
        let e: &StackEntry<L> = self.obs.stack().last()?;
        let ability: &'static beryl_engine::card::Ability = e.ability_in(self.t)?;
        let mut found: Option<Filter> = None;
        ability.walk(&mut |node| {
            if found.is_none()
                && let Node::Filter(filter) = node
                && matches!(filter.reads_amount(), Some(Amount::ThatMany))
            {
                found = Some(*filter);
            }
        });
        found
    }
}

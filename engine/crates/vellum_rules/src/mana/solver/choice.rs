//! Payment plans and the priced activations used by some of them.
//!
//! Implements: none. Stores choices for the mana solver.

use std::num::NonZeroUsize;
use std::ops::Deref;

use vellum_kernel::Number as _;

use crate::fixed::Full;
use crate::layout::{Layout, Queue, Small, Table};

use super::super::rich::Sequence;
use super::{KINDS, Taps};

/// The most payment plans [`super::plans_accepting`] weighs once it has one to offer. The plans
/// that pay a cost exactly grow with the ways of choosing which sources to tap: with some
/// forty different mana artifacts in play, a cost of six has millions, and rating each one
/// kept a single decision of a four-player Commander game running for minutes. Every plan
/// weighed is a legal payment, so stopping early only leaves a better-rated plan of the
/// same outcome unseen; it never makes a payable cost look unpayable.
pub(super) const MOST_PLANS_WEIGHED: u32 = 4_096;

/// One way to pay a cost: the floating mana spent by kind, how many sources of each class
/// are tapped, and the mana left floating afterwards.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Plan<L: Layout = Small> {
    pub(in crate::mana) spend: [L::Mana; KINDS],
    pub(in crate::mana) taps: Taps<L>,
    pub left: [L::Mana; KINDS],
    /// The mana that remembers it spends, a bit per entry of `Sources::remembered`.
    pub(in crate::mana) remembered: u8,
    /// Of a payment for a spell that reads the colors of mana spent to cast it
    /// ([`super::super::colors`]), [`super::super::colors::CHOSEN`] and a bit for each color
    /// its mana is spent as; 0 otherwise, where the payment picks the kinds.
    pub(in crate::mana) colors: u8,
    /// Index into the containing `Plans`' sequences, when this plan uses one.
    pub(in crate::mana) sequence: Option<NonZeroUsize>,
}

impl<L: Layout> Default for Plan<L> {
    fn default() -> Self {
        Plan {
            spend: [L::Mana::ZERO; KINDS],
            taps: Table::filled(0),
            left: [L::Mana::ZERO; KINDS],
            remembered: 0,
            colors: 0,
            sequence: None,
        }
    }
}

/// The ordinary plan fields paired with their activation sequence, if any.
#[derive(Clone, Copy)]
pub struct PlanRef<'a, L: Layout> {
    pub(in crate::mana) plan: &'a Plan<L>,
    pub(in crate::mana) sequence: Option<&'a Sequence<L::Mana>>,
}

impl<'a, L: Layout> PlanRef<'a, L> {
    pub(in crate::mana) fn plain(plan: &'a Plan<L>) -> Self {
        debug_assert!(plan.sequence.is_none());
        Self {
            plan,
            sequence: None,
        }
    }

    pub(in crate::mana) fn resolve(plan: &'a Plan<L>, sequences: &'a [Sequence<L::Mana>]) -> Self {
        let sequence = plan.sequence.map(|key| &sequences[key.get() - 1]);
        Self { plan, sequence }
    }
}

impl<L: Layout> Deref for PlanRef<'_, L> {
    type Target = Plan<L>;

    fn deref(&self) -> &Self::Target {
        self.plan
    }
}

/// The offered plans. Keeping sequences together means the fixed queue copies and drops no
/// heap-owned sequence when a game has only ordinary sources.
pub struct Plans<L: Layout> {
    pub(in crate::mana) entries: L::Queue<Plan<L>, 64>,
    pub(in crate::mana) sequences: Vec<Sequence<L::Mana>>,
}

impl<L: Layout> Default for Plans<L> {
    fn default() -> Self {
        Self {
            entries: Default::default(),
            sequences: Vec::new(),
        }
    }
}

impl<L: Layout> Plans<L> {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, index: usize) -> Option<PlanRef<'_, L>> {
        self.entries
            .as_slice()
            .get(index)
            .map(|entry| PlanRef::resolve(entry, &self.sequences))
    }

    pub fn only(&self) -> Option<PlanRef<'_, L>> {
        let [entry] = self.entries.as_slice() else {
            return None;
        };
        Some(PlanRef::resolve(entry, &self.sequences))
    }

    pub fn iter(&self) -> impl Iterator<Item = PlanRef<'_, L>> {
        self.entries
            .iter()
            .map(|entry| PlanRef::resolve(entry, &self.sequences))
    }

    fn push_rich(&mut self, mut plan: Plan<L>, sequence: Sequence<L::Mana>) -> Result<(), Full> {
        plan.sequence = NonZeroUsize::new(self.sequences.len() + 1);
        self.entries.push(plan)?;
        self.sequences.push(sequence);
        Ok(())
    }

    pub(in crate::mana) fn replace(
        &mut self,
        index: usize,
        mut plan: Plan<L>,
        sequence: Option<Sequence<L::Mana>>,
    ) {
        let entry = &mut self.entries.as_mut_slice()[index];
        plan.sequence = sequence.and_then(|sequence| {
            if let Some(key) = entry.sequence {
                self.sequences[key.get() - 1] = sequence;
                Some(key)
            } else {
                self.sequences.push(sequence);
                NonZeroUsize::new(self.sequences.len())
            }
        });
        *entry = plan;
    }
}

/// The value of the later costs a plan keeps payable, in preference order.
pub(super) type Score = (u32, usize, u32);

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct Rating {
    pub(super) value: Score,
    pub(super) saturated: bool,
}

/// Plans under consideration and their cached ratings. The ratings stay in a separate
/// queue so scanning or returning the selected plans copies only the payment data.
/// Each insertion or replacement updates both queues before the plan can be read again.
pub(in crate::mana) struct RankedPlans<L: Layout> {
    plans: Plans<L>,
    ratings: L::Queue<Option<Rating>, 64>,
}

impl<L: Layout> Default for RankedPlans<L> {
    fn default() -> Self {
        Self {
            plans: Plans::default(),
            ratings: Default::default(),
        }
    }
}

impl<L: Layout> RankedPlans<L> {
    pub(in crate::mana) fn plans(&self) -> &Plans<L> {
        &self.plans
    }

    pub(super) fn into_plans(self) -> Plans<L> {
        self.plans
    }

    pub(super) fn push_plain(&mut self, plan: Plan<L>) -> Result<(), Full> {
        self.plans.entries.push(plan)?;
        self.push_rating();
        Ok(())
    }

    pub(in crate::mana) fn push_rich(
        &mut self,
        candidate: Plan<L>,
        sequence: Sequence<L::Mana>,
    ) -> Result<(), Full> {
        self.plans.push_rich(candidate, sequence)?;
        self.push_rating();
        Ok(())
    }

    fn push_rating(&mut self) {
        // The two queues use the same capacity and had equal lengths before the plan was added.
        self.ratings.push_bounded(None);
    }

    pub(super) fn replace_plain(&mut self, index: usize, plan: Plan<L>, rating: Rating) {
        self.plans.entries.as_mut_slice()[index] = plan;
        self.ratings.as_mut_slice()[index] = Some(rating);
    }

    pub(in crate::mana) fn replace_rich(
        &mut self,
        index: usize,
        plan: Plan<L>,
        sequence: Sequence<L::Mana>,
    ) {
        self.plans.replace(index, plan, Some(sequence));
        self.ratings.as_mut_slice()[index] = None;
    }

    pub(super) fn rating(
        &mut self,
        index: usize,
        rate: &mut impl FnMut(PlanRef<'_, L>) -> Rating,
    ) -> Rating {
        *self.ratings.as_mut_slice()[index]
            .get_or_insert_with(|| rate(PlanRef::plain(&self.plans.entries.as_slice()[index])))
    }

    pub(super) fn plain_ratings_saturated(
        &mut self,
        rate: &mut impl FnMut(PlanRef<'_, L>) -> Rating,
    ) -> bool {
        let plans = self.plans.entries.iter();
        plans
            .zip(self.ratings.as_mut_slice())
            .all(|(entry, rating)| {
                rating
                    .get_or_insert_with(|| rate(PlanRef::plain(entry)))
                    .saturated
            })
    }

    pub(super) fn rate_all(&mut self, rate: &mut impl FnMut(PlanRef<'_, L>) -> Rating) {
        for (entry, rating) in self.plans.iter().zip(self.ratings.as_mut_slice()) {
            rating.get_or_insert_with(|| rate(entry));
        }
    }

    pub(super) fn rated(&self) -> impl Iterator<Item = (PlanRef<'_, L>, Rating)> {
        self.plans
            .iter()
            .zip(self.ratings.iter())
            .map(|(entry, rating)| (entry, rating.expect("plans have been rated")))
    }
}

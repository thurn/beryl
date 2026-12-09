//! The mana planner for callers that already know the legal sources and costs.
//!
//! Implements: none. Supplies caller-provided data to the payment search.

use crate::card::{ManaColor, ManaCost};
use crate::ids::SlotId as _;
use crate::layout::Large;
use crate::layout::{Layout, Table};
use crate::mana::lookahead::fixed_plan;
use crate::mana::pay::assign_fixed;
use crate::mana::solver::{fixed_units, spent_by_class};
use crate::mana::sources::Sources;
use crate::mana::{KINDS, Taps};

/// An untapped source that can make `amount` mana of any one of `kinds`.
#[derive(Clone, Copy, Debug)]
pub struct FixedSource {
    /// One bit per `ManaColor` index. Several mana must all have the same fixed kind.
    pub kinds: u8,
    pub amount: u8,
    pub creature: bool,
}

/// How a tapped source contributes to the spell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedTap {
    /// Index of the source in the caller's slice.
    pub source: usize,
    pub color: ManaColor,
    pub produced: u8,
    pub spent: u8,
}

/// A complete payment for one fixed cost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedPayment {
    pub taps: Vec<FixedTap>,
    /// Floating mana spent, by `ManaColor` index.
    pub spend: [u32; KINDS],
    /// The pool after payment, including any surplus.
    pub left: [u32; KINDS],
}

/// Finds a payment while trying to preserve the other fixed spell costs and untapped
/// creatures. Within a class, the caller's order breaks ties between otherwise
/// interchangeable sources. Returns none for an unsupported input or an unpayable cost.
#[must_use]
pub fn fixed_payment(
    cost: ManaCost,
    pool: [u32; KINDS],
    sources: &[FixedSource],
    later: &[ManaCost],
) -> Option<FixedPayment> {
    if cost.x != 0
        || later.iter().any(|cost| cost.x != 0)
        || sources.len() > <Large as Layout>::Slot::COUNT
        || sources.iter().any(|source| {
            source.amount == 0
                || source.kinds == 0
                || source.kinds >= 1 << KINDS
                || (source.amount > 1 && !source.kinds.is_power_of_two())
        })
    {
        return None;
    }
    let classes = Sources::<Large>::from_fixed(sources);
    let mut creatures: Taps<Large> = Table::filled(0);
    for (index, class) in classes.classes().iter().enumerate() {
        creatures[index] = u8::try_from(
            class
                .members
                .filter(|slot| sources[slot.index()].creature)
                .count(),
        )
        .expect("class size fits in a byte");
    }
    let plan = fixed_plan(cost, pool, &classes, later, &creatures).ok()??;
    let pool_spent: u64 = plan.spend.iter().sum();
    let single_taps: u64 = classes
        .classes()
        .iter()
        .zip(plan.taps.iter())
        .filter(|(class, _)| class.amount == 1)
        .map(|(_, &taps)| u64::from(taps))
        .sum();
    let (spent, _) = spent_by_class(
        &classes,
        &plan,
        u32::try_from(cost.total(0) - pool_spent - single_taps).unwrap_or(u32::MAX),
        cost,
        fixed_units::<Large, false>(&classes, &plan),
    );
    let mut taps = Vec::new();
    for (index, class) in classes.classes().iter().enumerate() {
        let count = plan.taps[index];
        if count == 0 {
            continue;
        }
        let mut members = class.members.fold(Vec::new(), |mut members, slot| {
            members.push(slot.index());
            members
        });
        members.sort_by_key(|&source| (sources[source].creature, source));
        let mut rest = spent[index];
        for (offset, source) in (0..count).zip(members) {
            let later = u32::from(count - offset - 1);
            let used = (rest - later).min(u32::from(class.amount));
            let used = u8::try_from(used).expect("bounded by source amount");
            taps.push((source, class.kinds, class.amount, used));
            rest -= u32::from(used);
        }
    }
    let floating = plan
        .spend
        .iter()
        .enumerate()
        .filter(|&(_, &amount)| amount > 0)
        .map(|(kind, &amount)| (1 << kind, amount));
    let floating_colors = floating.clone().count();
    let colors = assign_fixed(
        cost,
        floating.chain(
            taps.iter()
                .map(|&(_, kinds, _, used)| (kinds, u64::from(used))),
        ),
    )
    .ok()?;
    Some(FixedPayment {
        taps: taps
            .into_iter()
            .zip(colors.into_iter().skip(floating_colors))
            .map(|((source, _, produced, spent), kind)| FixedTap {
                source,
                color: ManaColor::ALL[kind],
                produced,
                spent,
            })
            .collect(),
        spend: plan
            .spend
            .map(|n| u32::try_from(n).expect("fixed pool fits in u32")),
        left: plan
            .left
            .map(|n| u32::try_from(n).expect("fixed pool fits in u32")),
    })
}

//! The rollout policy's answer at priority when special actions and costs are offered.

use super::{
    Candidate, Candidates, Capability, Choice, Decision, DecisionKind, Layout, Opt, Pick, Policy,
    Queue,
};

/// Specialized scoring is reached only in games whose cards need it. The common
/// scoring loop has no ability-use test in its priority or target candidate scores.
#[cold]
#[inline(never)]
pub(in crate::rollout) fn special_choice<L: Layout>(
    policy: &Policy<'_, L>,
    d: &Decision<L>,
    pick: &mut Pick<'_, '_>,
) -> Option<Choice> {
    let restricts = policy.t.can(Capability::AbilityUsedThisTurn);
    match d.kind {
        DecisionKind::Priority | DecisionKind::CastOffer if restricts => {
            Some(pick.choose(d, |c| priority_with_special_costs::<L, true>(policy, d, c)))
        }
        DecisionKind::Priority | DecisionKind::CastOffer => {
            Some(pick.choose(d, |c| priority_with_special_costs::<L, false>(policy, d, c)))
        }
        DecisionKind::Target if restricts => {
            let scores = policy.untap_target_scores()?;
            Some(pick.choose(d, scores))
        }
        _ => None,
    }
}

/// Scores a priority or cast-offer candidate in a game with an alternative-cost rule or
/// Phyrexian mana: skips paid casts offered free, and skips priority casts or activations
/// whose least Phyrexian life payment leaves life at five or less. Out of line.
#[cold]
#[inline(never)]
fn priority_with_special_costs<L: Layout, const RESTRICTED: bool>(
    p: &Policy<'_, L>,
    d: &Decision<L>,
    c: Candidate<L>,
) -> Option<i32> {
    let o = c.option()?;
    if p.t.can(Capability::AlternativeCostRule)
        && let Opt::Cast { slot, face, costs } = o
        && !costs.is_free()
        && let Candidates::Options(options) = &d.candidates
    {
        let free = Opt::Cast {
            slot,
            face,
            costs: costs.with_free(),
        };
        if options.iter().any(|&other| other == free) {
            return None;
        }
    }
    if d.kind == DecisionKind::Priority
        && let Opt::Cast { slot, costs, .. } = o
        && costs.is_free()
        && p.t.can(Capability::Dungeons)
        && p.t.can(Capability::AlternativeCostRule)
        && super::super::dungeon::repeated_venture(p, slot)
    {
        return None;
    }
    if p.t.can(Capability::Phyrexian)
        && d.kind == DecisionKind::Priority
        && p.phyrexian_too_costly(o)
    {
        return None;
    }
    match (d.kind, o) {
        (DecisionKind::CastOffer, Opt::Cast { slot, face, costs }) => {
            Some(p.cast(slot, face, costs))
        }
        (DecisionKind::CastOffer, Opt::Pass) => Some(0),
        (DecisionKind::CastOffer, _) => None,
        _ => Some(p.action_with::<RESTRICTED>(o)),
    }
}

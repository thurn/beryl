//! Matching the rollout's choice in the control state: the cases in which the control, whose
//! cards are stand-ins on a table with fewer capabilities, cannot make an equivalent choice.

use super::{FamilyWorkload, hand};
use vellum_engine::state::{CastStep, Pending};
use vellum_engine::{
    Choice, Decision, DecisionKind, Layout, Profile, Scratch, State, Step, card::ObjectAbility,
    next,
};
use vellum_search::Inline;
use vellum_session::save::Chosen;

/// The permanent and ability of the outlet a payment is in the middle of, if one is: asked
/// for by hand or as a step of casting a spell or activating an ability.
fn outlet_in_progress<L: Layout>(s: &State<L>) -> Option<(L::Slot, ObjectAbility)> {
    match s.pending() {
        Pending::Outlet { slot, ability, .. } => Some((*slot, *ability)),
        Pending::Casting(c) => match c.step {
            CastStep::Outlet { slot, ability, .. } => Some((slot, ability)),
            _ => None,
        },
        _ => None,
    }
}

/// Advances the control to its decision and matches the rollout's choice there.
/// Returns `None` when the control cannot make an equivalent choice.
pub(super) fn match_control_choice<L: Layout>(
    w: &FamilyWorkload,
    s: &State<L>,
    d: &Decision<L>,
    c: Choice,
    sc: &mut State<L>,
    xc: &mut Scratch<L>,
    a: &mut Inline<'_>,
) -> Option<(Decision<L>, Choice)> {
    if w.in_table.hand && hand::casting(s, &w.table, &w.in_table, d, c) {
        return None;
    }
    // A spell already being cast may have been offered using a mana change that the
    // control removed. Its later target or mode decision cannot safely finish that cast.
    if s.has_mana_changes() && matches!(s.pending(), vellum_engine::state::Pending::Casting(_)) {
        return None;
    }
    // A payment in progress through an outlet (a mana ability that taps other permanents): the
    // control's stand-ins change which permanents the outlet could take, so the control may
    // have no outlet to finish the payment with.
    if outlet_in_progress(s).is_some() {
        return None;
    }
    // An in-progress cast or activation targeting a permanent whose types changed in the
    // control (such as a crewed Vehicle) may have no legal targets left in the control.
    if matches!(s.pending(), vellum_engine::state::Pending::Casting(_))
        && d.kind == DecisionKind::Target
        && s.permanents_with_derived()
            .any(|(slot, _)| (s.types(&w.table, slot).0 & !sc.types(&w.control_table, slot).0) != 0)
    {
        return None;
    }
    let tc = &w.control_table;
    // A spell or ability offered on the present side was payable there, but the control's
    // stand-ins can take away the mana it needed, such as a red spell cast while the control
    // swapped the red lands for lands of other colors. The control's next steps would then pay
    // for a cast it cannot afford, which the engine never offers. Once payment has begun both
    // sides read the same tapped sources, so comparing the two sides holds at every step.
    if matches!(sc.pending(), Pending::Casting(_))
        && vellum_engine::cast_payable(s, &w.table)
        && !vellum_engine::cast_payable(sc, tc)
    {
        return None;
    }
    // An ability that sacrifices a chosen permanent pays its mana before or after that choice
    // depending on the table's capabilities. When the two tables order its payment differently,
    // the control would pay again for the part the present side has already paid, such as
    // Elvish Reclaimer's {2} paid from lands that are now tapped.
    if let Pending::Casting(c) = sc.pending()
        && matches!(
            c.step,
            CastStep::Objects(_) | CastStep::Plan | CastStep::Manual { .. }
        )
        && vellum_engine::mana_before_parts(s, &w.table) != vellum_engine::mana_before_parts(sc, tc)
    {
        return None;
    }
    // A cast paying with objects (convoke tapping creatures, delve exiling cards) offers the
    // control its own objects. A stand-in that changes what the control has to pay with can
    // leave it none, which is no decision for `next` to stop at (it asserts a decision is
    // never empty).
    if matches!(
        sc.pending(),
        Pending::Casting(c) if matches!(c.step, CastStep::Objects(_))
    ) && vellum_engine::engine::decision(sc, tc, &mut xc.events).is_ok_and(|dc| dc.is_empty())
    {
        return None;
    }
    // A grant can make priority a decision on the present side even when the control
    // would pass silently. Expose that pass while matching; restore the profile before
    // measuring the transition so both sides advance under the same stops.
    let profile = sc.profile();
    if d.kind == DecisionKind::Priority {
        sc.set_profile(Profile {
            full_control: Some(d.decider),
            ..profile
        });
    }
    let step = next(sc, tc, xc, a);
    sc.set_profile(profile);
    let Step::Decide(dc) = step else {
        return None;
    };
    let cc = Chosen::new(&w.table, s, d, c).find(tc, sc, &dc)?;
    Some((dc, cc))
}

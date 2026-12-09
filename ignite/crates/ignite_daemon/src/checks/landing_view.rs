//! Which checks a landing's gate leaves out as known to fail, given the checks the landing found
//! failing at its base (see `crate::land::base`).

use ignite_core::ids::{CheckName, TicketId};

use super::gate::Excused;
use super::plan;

/// Gives each check in `excused` its regression ticket, so the plan leaves it out as known to
/// fail. The view already names the ticket being landed (see [`plan::GateView::new`]).
///
/// A check of the landing ticket's own regressions is one the change is meant to fix, so the
/// plan runs it. When `excused` names it under the landing ticket too, the landing found it
/// failing at its base as well (see `crate::land::base`): the change did not break it, and the
/// landing goes ahead without fixing it. Such a check is taken out of the view and returned, to
/// be listed as known to fail, unless the change edits its own file. A ticket that held checks
/// of several landings could once land its fix for one only after every other check passed.
pub(super) fn landing_view(
    view: &mut plan::GateView,
    excused: &Excused,
) -> Vec<(CheckName, TicketId)> {
    let landing = view.landing.clone();
    let mut fails_at_base = Vec::new();
    view.checks.retain_mut(|check| {
        if check.regression.is_none() {
            check.regression = excused.get(&check.check).cloned();
            return true;
        }
        let own = landing.is_some() && check.regression == landing;
        if own && !check.edited && excused.get(&check.check) == landing.as_ref() {
            fails_at_base.push((check.check.clone(), check.regression.clone().unwrap()));
            return false;
        }
        true
    });
    fails_at_base
}

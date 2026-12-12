//! What a choice of targets offers, and the cards that stand for what it offers.

use vellum_engine::Layout;

use super::card;
use crate::prompt::held::Table;
use crate::protocol::{Candidate, DecisionView, ObjectId, TargetRef};
use crate::script::Subject;

/// What `decision`, a choice of targets, offers to target, in its order, and the numbers of
/// targets it offers to announce: at a count, what each count lets the first target be.
pub(super) fn offered_targets(decision: &DecisionView) -> (Vec<Subject>, Vec<u8>) {
    let (mut offered, mut counts) = (Vec::new(), Vec::new());
    let mut offer = |on: Subject| {
        if !offered.contains(&on) {
            offered.push(on);
        }
    };
    for candidate in &decision.candidates {
        match candidate.option {
            Candidate::Object { slot } => offer(card(slot)),
            Candidate::Player { player } => offer(Subject::Player { player }),
            Candidate::Number { n } => counts.push(u8::try_from(n).unwrap_or(u8::MAX)),
            _ => {}
        }
        for target in &candidate.targets {
            offer(match *target {
                TargetRef::Object { slot } => card(slot),
                TargetRef::Player { player } => Subject::Player { player },
                TargetRef::Ability { .. } => continue,
            });
        }
    }
    (offered, counts)
}

/// Adds to `eligible`, what a decision offers, the cards that stand for one of its objects
/// ([`Table::stand_ins`]).
pub(super) fn with_stand_ins<L: Layout>(table: &Table<'_, L>, eligible: &mut Vec<Subject>) {
    let offered: Vec<ObjectId> = (eligible.iter())
        .filter_map(|on| match *on {
            Subject::Object { slot } => Some(slot),
            _ => None,
        })
        .collect();
    eligible.extend((table.stand_ins(&offered).into_iter()).map(|(stand_in, _)| card(stand_in)));
}

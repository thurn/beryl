//! Interface checks and fault reports for game recordings.

mod cards;
pub mod face_check;
mod report;
mod rows;
pub mod schedule;
pub mod steps;

pub use cards::blank_cards;
pub use report::print_fault;
pub use rows::row_overlaps;

use game_hud::hud::players::orb_name;
use game_table::table::HudAnchor;
use kit_base::geometry::Rect;
use kit_frame::frame::{Frame, NodeRef};
use kit_probe::agent::{Context, Fault, Judged, Rule, Subject, checks};
use vellum_protocol::protocol::Side;

/// Runs the generic frame checks and the checks that need a game frame.
#[must_use]
pub fn check(frame: &Frame, context: &Context) -> Vec<Fault> {
    let mut faults = checks::check(frame, context);
    faults.extend(blank_cards(frame, context));
    faults.extend(cards::opening_cards_on_screen(frame, context));
    faults.extend(row_overlaps(frame, context));
    faults
}

/// Counts the elements the game-specific frame checks judge.
pub fn count_frame(tally: &mut Judged, frame: &Frame) {
    tally.add(
        Rule::BlankCard,
        cards::face_up(frame).count() + cards::piles(frame).count(),
    );
    tally.add(Rule::RowOverlap, rows::row_cards(frame).count());
}

/// Compares the life orb's anchor across frames of a replay. The viewport is fixed, so hand
/// rows, board changes and prompts each leave the orb in the same place.
#[derive(Default)]
pub struct LifeAnchors([Option<Rect>; 2]);

impl LifeAnchors {
    pub fn check(
        &mut self,
        frame: &Frame,
        context: &Context,
        tally: &mut Judged,
        faults: &mut Vec<Fault>,
    ) {
        let mut compared = 0;
        for (side, kept) in [Side::You, Side::Opponent].into_iter().zip(&mut self.0) {
            let id = HudAnchor::Life(side).id();
            let Some(rect) = frame.anchor_bounds(&NodeRef::Id(id)) else {
                continue;
            };
            let Some(previous) = kept.replace(rect) else {
                continue;
            };
            compared += 1;
            if previous != rect {
                let name = orb_name(side);
                faults.push(Fault {
                    rule: Rule::Jump,
                    elements: vec![Subject {
                        locator: format!("region \"{name}\""),
                        rect,
                    }],
                    at: context.at,
                    message: format!(
                        "{name} moved from ({:.1}, {:.1}) to ({:.1}, {:.1}) points",
                        previous.x, previous.y, rect.x, rect.y
                    ),
                });
            }
        }
        tally.add(Rule::Jump, compared);
    }
}

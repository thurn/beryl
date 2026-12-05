//! Generic frame checks for a standalone story.

use kit_frame::frame::Frame;

use kit_scene::focus_search::initial;
use kit_scene::targets::{Group, Scope, focus_targets, no_table};

use crate::agent::{Checked, Context, Rule, checks, navigable};

use super::Player;

impl Player {
    /// Checks the story at the supplied times, comparing persistent lines across frames.
    pub fn check(&mut self, times: impl IntoIterator<Item = u64>, context: &Context) -> Checked {
        self.check_observing(times, context, |_| {})
    }

    /// Checks the story and lets an inspector observe each checked frame.
    pub fn check_observing(
        &mut self,
        times: impl IntoIterator<Item = u64>,
        context: &Context,
        mut observe: impl FnMut(&Frame),
    ) -> Checked {
        let mut checked = Checked::default();
        let mut context = context.clone();
        self.look(true);
        let mut kept = Vec::new();
        for time in times {
            self.seek(time);
            context.at = time;
            let frame = self.frame();
            observe(frame);
            checked.frames += 1;
            checked.judged.frame(frame, &context);
            checked.judged.lines(&kept, frame);
            // A story has no table and no modal scope, so every flat control is a target.
            let targets = focus_targets(frame, Scope::Screen, &no_table);
            let first = initial(&targets, Group::Edge, |_| true, None);
            checked
                .judged
                .add(Rule::Navigable, navigable::judged(frame, &targets));
            for fault in checks::check(frame, &context)
                .into_iter()
                .chain(navigable::navigable(frame, &targets, first, &context))
                .chain(checks::lines_hold(&kept, frame, &context))
            {
                if !checked.faults.iter().any(|previous| {
                    previous.rule == fault.rule && previous.elements == fault.elements
                }) {
                    checked.faults.push(fault);
                }
            }
            checked.line_pairs += usize::from(checks::arrows_held(&kept, frame) != 0);
            checks::keep_arrows(frame, &mut kept);
        }
        checked
    }
}

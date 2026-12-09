//! Playing a recording through on its own clock to find where each of its moments falls.

use vellum_protocol::protocol::Status;

use super::{Page, StepMoment, TimelineStep};
use kit_probe::driver::Name;

impl Page {
    /// Plays the recording to its end on its own clock, and returns each moment's time. The
    /// client must keep a record of its scripts (`fresh(true)`), whose spans give the steps'
    /// times.
    pub(super) fn play_through(&mut self) -> Vec<(Name, u64)> {
        let mut moments = vec![(Name::Start, 0)];
        let mut prompts = 0;
        loop {
            self.still();
            if self.client.seen_cards_mounted() {
                let due = self
                    .reply_due()
                    .expect("a settled browser is ready to acknowledge");
                self.advance_to(self.now.max(due));
                continue;
            }
            for view in self.batch..self.released {
                moments.push((Name::View(view as u32 + 1), self.now));
                if matches!(self.views[view].view.status, Status::Deciding { .. }) {
                    prompts += 1;
                    moments.push((Name::Prompt(prompts), self.now));
                }
                self.step_moments(view, &mut moments);
            }
            if self.released >= self.views.len() {
                break;
            }
            let due = self.now + self.reply_delay().0;
            self.advance_to(due);
        }
        moments.push((Name::End, self.now));
        moments
    }

    /// Adds a moment for each step of the script of `view` (counted from 0) at the middle of the
    /// span the client played it over. The client is given one script with each view, in order,
    /// and keeps a record of each from the start, so the view's index is its script's.
    fn step_moments(&self, view: usize, moments: &mut Vec<(Name, u64)>) {
        let Some(record) = self.client.history().get(view) else {
            return;
        };
        let number = view as u32 + 1;
        for step in &record.steps {
            let Some((from, to)) = record.span(step) else {
                continue;
            };
            let name = Name::Step(number, step.beat as u32, step.index as u32);
            moments.push((name, from + (to - from) / 2));
        }
    }

    /// Every step of every script the recording plays with no action taken, in the order the
    /// scripts are given, with the timing the same view's script gives it entry by entry; then
    /// every step the client made itself while a prompt was open, in the order it made them.
    pub fn timeline(&mut self) -> Vec<TimelineStep> {
        let (played, _) = self.played();
        let mut out = Vec::new();
        for (number, script) in played.client.history().iter().enumerate() {
            let timing = self
                .views
                .get(number)
                .and_then(|update| update.view.script.as_ref());
            // Timing entries run through every step of the first beat, then of the second.
            let first: Vec<usize> = timing
                .map(|script| {
                    script
                        .beats
                        .iter()
                        .scan(0, |sum, beat| {
                            let at = *sum;
                            *sum += beat.len();
                            Some(at)
                        })
                        .collect()
                })
                .unwrap_or_default();
            for step in &script.steps {
                let entry = first
                    .get(step.beat)
                    .and_then(|&at| timing?.timing.get(at + step.index));
                out.push(TimelineStep {
                    view: number + 1,
                    beat: step.beat,
                    index: step.index,
                    verb: step.verb,
                    case: entry.and_then(|timing| timing.case.clone()),
                    from: step.from,
                    to: step.to,
                    effects: entry.map_or_else(Vec::new, |timing| {
                        timing
                            .effects
                            .iter()
                            .map(|effect| (effect.name.clone(), effect.when, effect.into))
                            .collect()
                    }),
                    sounds: step.cues.iter().flatten().copied().collect(),
                    own: false,
                });
            }
        }
        out.extend(played.client.own_history().iter().map(|step| {
            let timing = step.timing.as_ref();
            TimelineStep {
                view: step.view,
                beat: step.beat,
                index: step.index,
                verb: step.verb,
                case: timing.and_then(|timing| timing.case.clone()),
                from: step.from,
                to: step.to,
                effects: timing.map_or_else(Vec::new, |timing| {
                    (timing.effects.iter())
                        .map(|effect| (effect.name.clone(), effect.when, effect.into))
                        .collect()
                }),
                sounds: Vec::new(),
                own: true,
            }
        }));
        out
    }
}

pub(super) fn collect_steps(played: &Page) -> Vec<StepMoment> {
    let mut steps = Vec::new();
    // The client is given one script per view, in order, from the first: the script at
    // index `i` of the history leads to view `i + 1`.
    for (number, script) in played.client.history().iter().enumerate() {
        for step in &script.steps {
            let Some((from, to)) = script.span(step) else {
                continue;
            };
            steps.push(StepMoment {
                name: Name::Step(number as u32 + 1, step.beat as u32, step.index as u32),
                verb: step.verb,
                subject: step.subject,
                from,
                to,
                middle: from + (to - from) / 2,
            });
        }
    }
    steps
}

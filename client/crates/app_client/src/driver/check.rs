//! Checking a whole recording (docs/vellum-3d.md, "Interface checks" and "Test speed"): every
//! interface check, at the check times or on every tick.
//!
//! A recording is played twice. The first time the client keeps a record of every script, which
//! gives the check times and the segments and steps that the segment checks read. The second
//! time the frame checks run on the frame at each check time, and the subject of each step is
//! sampled for "every step shown". Both plays are the same, because a recording plays on its own
//! clock, whenever its frames are drawn.

use std::collections::BTreeSet;

use vellum_protocol::script::{Edge, Verb};

use super::{DriverError, Name, Page};
use game_play::play::record::{Plant, Planted, ScriptRecord};
use game_probe::agent::schedule;
use game_probe::agent::steps::{self, Found, Sample, card_of, sample, step_nanoseconds};
use game_table::table::Camera;
use kit_base::data::Audit;
use kit_frame::frame::Frame;
use kit_probe::agent::checks::{KeptArrow, arrows_held, keep_arrows, lines_hold};
use kit_probe::agent::navigable;
use kit_probe::agent::tree::locator_of;
use kit_probe::agent::{self, Checked, Context, Fault, Rule, Subject};
use kit_scene::hit::bounds;
use kit_ui::input::Rect;

/// One step of a script, as `Page::steps` lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepMoment {
    /// `step:V.B.S`: the view its script leads to, counted from 1, then its beat and its index
    /// in the beat, counted from 0.
    pub name: Name,
    pub verb: Verb,
    /// The slot of the scene object it moves, if it moves one, which is its card's id in a
    /// frame (`game_probe::agent::steps::card_of`).
    pub subject: Option<usize>,
    /// When it begins, ends, and is halfway through, in nanoseconds since the recording's start.
    pub from: u64,
    pub to: u64,
    pub middle: u64,
}

/// One step of one script, as `just client timeline` prints it: when it begins and ends on its
/// script's own clock, and how its `StepTiming` plays it.
#[derive(Clone, Debug, PartialEq)]
pub struct TimelineStep {
    /// The view its script leads to, counted from 1.
    pub view: usize,
    pub beat: usize,
    pub index: usize,
    pub verb: Verb,
    /// The step's `StepTiming::case`.
    pub case: Option<String>,
    /// When it begins and ends, in nanoseconds on its script's own clock.
    pub from: u64,
    pub to: u64,
    /// Each of the step's `StepTiming::effects`, as its name, the edge it begins at and how far
    /// through the step it begins when that is not an edge.
    pub effects: Vec<(String, Edge, Option<f64>)>,
    /// The sounds it asks for (`sound::cues`). A step the client made itself asks for none:
    /// its verbs (`mark`, `point`, `lift`) have no sound in either client.
    pub sounds: Vec<game_play::sound::Cue>,
    /// Whether the client made the step itself while a prompt was open (`prompts::own`),
    /// rather than the session sending it in a script. Its `view` is then the number of views
    /// given when it played, its `beat` 0, and its times are on the clock of that one beat,
    /// except for a closed prompt's tray letting go, which is placed in the answer's script
    /// (`prompts::OwnRecord`).
    pub own: bool,
}

/// The rules whose faults [`Page::check_over_time`] finds as [`Page::check_all`] does. The
/// segment checks find `Jump`, `RestPlacement`, `StepTime` and `Crowded` from the record of the
/// scripts, the life orb's anchor finds `Jump` and the face checks and "every step shown" find
/// `StepShown`.
pub const OVER_TIME: [Rule; 5] = [
    Rule::Jump,
    Rule::RestPlacement,
    Rule::StepTime,
    Rule::StepShown,
    Rule::Crowded,
];

/// Which checks a pass over a recording runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    /// Every interface check.
    Every,
    /// Only the checks that find the rules of [`OVER_TIME`].
    OverTime,
}

/// Which frames `check_all` evaluates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The frames at the check times: where a fault can begin.
    AtCheckTimes,
    /// The frame at every tick of the clock, the exhaustive form the sweep runs.
    EveryTick,
}

/// One step of one script that "every step shown" judges, with what the frames showed of it.
struct Judged {
    script: usize,
    step: usize,
    /// When it plays, in real time, and until (not including) when its subject is sampled.
    from: u64,
    to: u64,
    until: u64,
    samples: Vec<Sample>,
    /// Its subject as the first frame that drew it named it.
    subject: Option<Subject>,
    /// Whether any frame was evaluated while it played.
    evaluated: bool,
    /// Whether every frame evaluated while it played drew the opening's screen
    /// (`steps::opening_up`), which shows what the step does in its place.
    under_opening: bool,
}

struct CheckSchedule {
    checked: BTreeSet<u64>,
    found: Vec<Found>,
    face_checks: Vec<game_probe::agent::face_check::FaceCheck>,
    judged: Vec<Judged>,
    naming: BTreeSet<u64>,
    sampled: BTreeSet<u64>,
    all: BTreeSet<u64>,
}

impl CheckSchedule {
    /// Counts frames in the schedule that are needed only to sample visibility. A sample
    /// must fall on the replay clock and inside a judged step's visibility window.
    fn visibility_only_frames(&self, tick: u64, end: u64) -> usize {
        let mut windows: Vec<_> = self
            .judged
            .iter()
            .map(|step| (step.from, step.until))
            .collect();
        windows.sort_unstable();
        let mut windows = windows.into_iter().peekable();
        let mut until = 0;
        self.all
            .iter()
            .copied()
            .filter(|&time| {
                while let Some((_, ends)) = windows.next_if(|&(from, _)| from <= time) {
                    until = until.max(ends);
                }
                time < until
                    && time <= end
                    && (time.is_multiple_of(tick) || time == end)
                    && self.sampled.contains(&time)
                    && !self.checked.contains(&time)
                    && !self.naming.contains(&time)
            })
            .count()
    }
}

impl Page {
    /// The interface-check context for the page's present window and clock.
    #[must_use]
    pub fn context(&self) -> Context {
        let data = self.client.data();
        let profile = data.profiles.for_size(self.size);
        Context {
            size_class: profile.size_class,
            audit: data.audit,
            checks: profile.checks,
            size: self.size,
            safe_area: self.safe_area,
            at: self.now,
        }
    }

    /// The check times as the recording plays with no action taken, in nanoseconds since
    /// its start. Includes each input, each segment's edges and `Segment::moments`, each
    /// step's edges, the first still frame after each script, and each flat layer transition's
    /// middle and end (`Client::own_times`). Times are ordered and unique.
    pub fn check_times(&mut self) -> Vec<u64> {
        let (played, end) = self.played();
        times(&played.given_at, &played.client, end)
    }

    /// Counts all scheduled frames and the subset needed only for visibility sampling.
    /// Playback determines the schedule before the audit draws those frames for its probes.
    #[must_use]
    pub fn scheduled_frame_counts(&self) -> (usize, usize) {
        let (played, end) = self.played();
        let schedule = self.check_schedule(&played, end, Mode::AtCheckTimes);
        (
            schedule.all.len(),
            schedule.visibility_only_frames(self.tick.0, end),
        )
    }

    fn check_schedule(&self, played: &Page, end: u64, mode: Mode) -> CheckSchedule {
        let history = played.client.history();
        let audit = played.client.data().audit;
        let checked: Vec<u64> = match mode {
            Mode::AtCheckTimes => times(&played.given_at, &played.client, end),
            Mode::EveryTick => schedule::every_tick(self.tick.0, end),
        };
        let found = steps::segment_checks(history, audit);
        let judged = judged(history, played.client.table().camera(), audit);
        // The frames that name the objects of the faults the segment checks found.
        let naming: BTreeSet<u64> = found.iter().map(|found| found.at).collect();
        // "Every step shown" judges the share of frames in which a step's subject is seen, so
        // its subject is sampled at every tick while the step plays, in both modes: a sparser
        // sample would judge the same step differently.
        let sampled = schedule::sampled(
            judged.iter().map(|step| (step.from, step.until)),
            self.tick.0,
            end,
        );
        let all: BTreeSet<u64> = checked
            .iter()
            .copied()
            .chain(naming.iter().copied())
            .chain(sampled.iter().copied())
            .collect();
        CheckSchedule {
            checked: checked.into_iter().collect(),
            found,
            face_checks: game_probe::agent::face_check::collect(&self.views, history),
            judged,
            naming,
            sampled,
            all,
        }
    }

    /// Runs every interface check over the whole recording, as it plays with no action taken,
    /// on the frames `mode` names, and returns the faults and how many frames were evaluated.
    pub fn check_all(&mut self, mode: Mode) -> Checked {
        self.check_observing(mode, |_| {})
    }

    /// [`Self::check_all`] limited to the checks that judge how the recording plays over time,
    /// whose faults are the rules of [`OVER_TIME`]: the segment checks, "every step shown", the
    /// face checks and the life orb's anchor. The checks that judge each frame on its own
    /// (layout, overlap, text, navigation) are left out. Those were about four fifths of the
    /// differential test's CPU while it compared none of their faults.
    pub fn check_over_time(&mut self, mode: Mode) -> Checked {
        self.check_observing_with(mode, Scope::OverTime, |_| {})
    }

    /// Runs [`Self::check_over_time`] for both [`Mode::AtCheckTimes`] and [`Mode::EveryTick`]
    /// in a single playback pass, sharing both the initial schedule play-through and every
    /// frame that both schedules inspect.
    pub fn check_over_time_both(&mut self) -> (Checked, Checked) {
        let (played, end) = self.played();
        let sparse = self.check_schedule(&played, end, Mode::AtCheckTimes);
        let visibility_only_frames = sparse.visibility_only_frames(self.tick.0, end);
        let every_checked: BTreeSet<u64> =
            schedule::every_tick(self.tick.0, end).into_iter().collect();
        let CheckSchedule {
            checked: sparse_checked,
            found,
            face_checks,
            mut judged,
            naming,
            sampled,
            all: sparse_all,
        } = sparse;
        let sparse_frames = sparse_all.len();
        let every_frames = every_checked
            .iter()
            .chain(&naming)
            .chain(&sampled)
            .copied()
            .collect::<BTreeSet<_>>()
            .len();
        let all: BTreeSet<u64> = sparse_all
            .into_iter()
            .chain(every_checked.iter().copied())
            .collect();
        let history = played.client.history();
        let audit = played.client.data().audit;
        let mut sparse_tally = agent::Judged::default();
        let mut every_tally = agent::Judged::default();
        for script in history {
            steps::count_script(&mut sparse_tally, script);
            steps::count_script(&mut every_tally, script);
        }
        let mut page = self.fresh(true);
        page.set_looking(true);
        let (mut sparse_faults, mut every_faults) = (Vec::new(), Vec::new());
        let mut sparse_anchors = game_probe::agent::LifeAnchors::default();
        let mut every_anchors = game_probe::agent::LifeAnchors::default();
        let mut named: Vec<Vec<Subject>> = vec![Vec::new(); found.len()];
        for &t in &all {
            page.advance_to(t);
            let mut context = page.context();
            context.at = t;
            let size = page.size;
            page.frame();
            let frame = page.client.last_frame();
            if sparse_checked.contains(&t) {
                game_probe::agent::face_check::check_frame(
                    &face_checks,
                    frame,
                    t,
                    &mut sparse_faults,
                );
                sparse_anchors.check(frame, &context, &mut sparse_tally, &mut sparse_faults);
            }
            if every_checked.contains(&t) {
                game_probe::agent::face_check::check_frame(
                    &face_checks,
                    frame,
                    t,
                    &mut every_faults,
                );
                every_anchors.check(frame, &context, &mut every_tally, &mut every_faults);
            }
            if sampled.contains(&t) {
                sample_judged(&mut judged, history, frame, t, size, audit);
            }
            if naming.contains(&t) {
                record_named(&mut named, &found, frame, t);
            }
        }
        let missing = page.missing_character_fault();
        let finish = |faults: Vec<Fault>, mut tally: agent::Judged, frames, vis| {
            let mut faults = unique(faults.into_iter().chain(missing.clone()));
            faults.extend(found.iter().zip(&named).map(|(f, e)| fault(f, e.clone())));
            check_shown_steps(&judged, history, audit, &mut tally, &mut faults);
            faults.sort_by_key(|f| f.at);
            Checked {
                faults,
                frames,
                visibility_only_frames: vis,
                line_pairs: 0,
                judged: tally,
            }
        };
        (
            finish(
                sparse_faults,
                sparse_tally,
                sparse_frames,
                visibility_only_frames,
            ),
            finish(every_faults, every_tally, every_frames, 0),
        )
    }

    /// Runs the same audit and lets an inspector observe each checked frame.
    pub fn check_observing(&mut self, mode: Mode, observe: impl FnMut(&Frame)) -> Checked {
        self.check_observing_with(mode, Scope::Every, observe)
    }

    fn check_observing_with(
        &mut self,
        mode: Mode,
        scope: Scope,
        mut observe: impl FnMut(&Frame),
    ) -> Checked {
        let (played, end) = self.played();
        let schedule = self.check_schedule(&played, end, mode);
        let visibility_only_frames = match mode {
            Mode::AtCheckTimes => schedule.visibility_only_frames(self.tick.0, end),
            Mode::EveryTick => 0,
        };
        let CheckSchedule {
            checked,
            found,
            face_checks,
            mut judged,
            naming,
            sampled,
            all,
        } = schedule;
        let history = played.client.history();
        let audit = played.client.data().audit;
        let mut tally = agent::Judged::default();
        for script in history {
            steps::count_script(&mut tally, script);
        }

        let mut page = self.fresh(true);
        page.set_looking(true);
        let mut faults = Vec::new();
        // The arrows of the last frame the frame checks ran on, for "lines hold".
        let mut kept: Vec<KeptArrow> = Vec::new();
        let mut line_pairs = 0;
        let mut life_anchors = game_probe::agent::LifeAnchors::default();
        let mut named: Vec<Vec<Subject>> = vec![Vec::new(); found.len()];
        let mut nav_targets = Vec::new();
        let mut nav_listing = kit_scene::targets::Listing::with_cache();
        let mut prev_nav = None;
        for &t in &all {
            page.advance_to(t);
            let mut context = page.context();
            context.at = t;
            let size = page.size;
            page.frame();
            let frame = page.client.last_frame();
            if checked.contains(&t) {
                observe(frame);
                game_probe::agent::face_check::check_frame(&face_checks, frame, t, &mut faults);
                life_anchors.check(frame, &context, &mut tally, &mut faults);
                if scope == Scope::Every {
                    faults.extend(game_probe::agent::check(frame, &context));
                    let judged_nav = page.check_navigation_into(
                        &context,
                        &mut faults,
                        &mut nav_targets,
                        &mut nav_listing,
                        &mut prev_nav,
                    );
                    tally.add(Rule::Navigable, judged_nav);
                    tally.frame(frame, &context);
                    game_probe::agent::count_frame(&mut tally, frame);
                    tally.lines(&kept, frame);
                    if arrows_held(&kept, frame) > 0 {
                        line_pairs += 1;
                        faults.extend(lines_hold(&kept, frame, &context));
                    }
                    keep_arrows(frame, &mut kept);
                }
            }
            if sampled.contains(&t) {
                sample_judged(&mut judged, history, frame, t, size, audit);
            }
            if naming.contains(&t) {
                record_named(&mut named, &found, frame, t);
            }
        }
        let mut faults = unique(faults.into_iter().chain(page.missing_character_fault()));
        faults.extend(found.iter().zip(named).map(|(f, e)| fault(f, e)));
        check_shown_steps(&judged, history, audit, &mut tally, &mut faults);
        faults.sort_by_key(|fault| fault.at);
        Checked {
            faults,
            frames: all.len(),
            visibility_only_frames,
            line_pairs,
            judged: tally,
        }
    }

    fn missing_character_fault(&self) -> Option<Fault> {
        self.missing_character.map(|(at, font)| Fault {
            rule: Rule::Drawn,
            elements: Vec::new(),
            at,
            message: format!(
                "Laid-out text used glyph 0 (missing character) from font file {font}"
            ),
        })
    }

    fn check_highlight(&self, context: &Context, faults: &mut Vec<Fault>) {
        if let (Some(focus), true) = self.focus()
            && focus.place == kit_frame::frame::Place::Layer
        {
            faults.extend(navigable::clipped_focus(
                self.client.last_frame(),
                focus.id,
                context,
            ));
        }
    }

    /// Checks the last drawn frame using the layer's modal scope, reusing `targets` and
    /// `listing`, and returns the number of interactive focus targets it judged.
    fn check_navigation_into(
        &self,
        context: &Context,
        faults: &mut Vec<Fault>,
        targets: &mut Vec<kit_scene::targets::Target>,
        listing: &mut kit_scene::targets::Listing,
        prev_nav: &mut Option<(Option<usize>, usize, bool)>,
    ) -> usize {
        let frame = self.client.last_frame();
        self.check_highlight(context, faults);
        self.client.focus_targets_into(targets, listing);
        let initial = self.client.initial_focus_target(targets);
        // When `focus_targets_into` hit its cache, the frame's picking geometry, `lifted`,
        // `resolved`, and `targets` are identical to the previous frame; if `initial` also
        // matches and the previous frame had no navigable faults, this frame has none either.
        if listing.cache_hit()
            && let Some((prev_initial, prev_judged, false)) = *prev_nav
            && prev_initial == initial
        {
            return prev_judged;
        }
        let overlaps = (!listing.cache_hit()).then(|| listing.overlaps());
        let found = navigable::navigable_with_overlaps(frame, targets, initial, context, overlaps);
        let had_faults = !found.is_empty();
        faults.extend(found);
        let judged = navigable::judged(frame, targets);
        *prev_nav = Some((initial, judged, had_faults));
        judged
    }

    /// Checks the last drawn frame using the layer's modal scope and returns the number of
    /// interactive focus targets it judged.
    pub(super) fn check_navigation(&self, context: &Context, faults: &mut Vec<Fault>) -> usize {
        let frame = self.client.last_frame();
        self.check_highlight(context, faults);
        let targets = self.client.focus_targets();
        let initial = self.client.initial_focus_target(&targets);
        faults.extend(navigable::navigable(frame, &targets, initial, context));
        navigable::judged(frame, &targets)
    }

    /// Runs every interface check on the present frame, and "lines hold" on it and the frame
    /// whose arrows `kept` holds, then keeps this frame's arrows there for the next. Returns
    /// whether the two frames shared an arrow for "lines hold" to compare.
    ///
    /// # Panics
    ///
    /// When a check finds a fault that `allowed` does not allow, with every fault and the
    /// clock's state.
    pub fn check_since(
        &mut self,
        kept: &mut Vec<KeptArrow>,
        allowed: impl Fn(&Fault) -> bool,
    ) -> bool {
        let context = self.context();
        self.frame();
        let frame = self.client.last_frame();
        let mut faults = game_probe::agent::check(frame, &context);
        self.check_navigation(&context, &mut faults);
        let held = arrows_held(kept, frame) > 0;
        if held {
            faults.extend(lines_hold(kept, frame, &context));
        }
        keep_arrows(frame, kept);
        if faults.iter().any(|fault| !allowed(fault)) {
            let printed: Vec<String> = faults
                .iter()
                .map(|fault| game_probe::agent::print_fault(fault, &self.name, self.seat, &context))
                .collect();
            panic!("{}", self.error(&printed.join("\n")));
        }
        held
    }

    /// Plants a fault of kind `kind` in the script that plays at `at`, in nanoseconds since the
    /// recording's start, and starts the recording over so that it plays with the fault. It
    /// concerns the step that plays at `at` or, failing that, the next one.
    ///
    /// # Errors
    ///
    /// When no script with a step plays at `at`.
    pub fn plant(&mut self, kind: Planted, at: u64) -> Result<(), DriverError> {
        let (played, _) = self.played();
        let history = played.client.history();
        // A step can run past its script's end (an announcement that moves nothing), and
        // `steps` gives it its whole span, so a script also plays at a time one of its steps
        // does.
        let script = history.iter().enumerate().rev().find(|(_, script)| {
            // A step may outlive its script's end (an announcement that moves nothing), so the
            // script is found by its steps, not by its own span.
            script.start.is_some_and(|start| start <= at)
                && script
                    .steps
                    .iter()
                    .filter_map(|step| script.span(step))
                    .any(|(from, to)| from <= at && at <= to)
        });
        let Some((number, script)) = script else {
            return Err(DriverError(format!(
                "no script with a step plays at t={}ms",
                at / 1_000_000
            )));
        };
        self.plants.push(Plant {
            kind,
            script: number,
            t: script.clock(at).expect("only started scripts are found"),
        });
        self.restart();
        Ok(())
    }

    /// Every step of every script the recording plays with no action taken, in the order the
    /// scripts are given, each with its moment, its verb, and when it begins and ends in real
    /// time. Its middle is the time `moments` gives the step.
    pub fn steps(&mut self) -> Vec<StepMoment> {
        if self.steps.is_none() {
            let _ = self.named_moments();
        }
        self.steps.clone().unwrap_or_default()
    }

    /// Every sound the recording plays with no action taken, in the order the frames list
    /// them, each with the time of the frame that listed it, in nanoseconds since the
    /// recording's start.
    pub fn sounds(&self) -> Vec<(u64, kit_frame::frame::Sound)> {
        self.played().0.heard
    }

    /// The recording played to its end with no action taken, the client keeping a record of its
    /// scripts, and the time of its end.
    pub(super) fn played(&self) -> (Page, u64) {
        let mut played = self.fresh(true);
        let moments = played.play_through();
        let end = moments.last().map_or(0, |&(_, time)| time);
        (played, end)
    }
}

fn times(given_at: &[u64], client: &crate::Client, end: u64) -> Vec<u64> {
    schedule::times(
        given_at,
        client.history(),
        client.own_times(),
        (end, client.data().audit.transparent),
    )
}

fn sample_judged(
    judged: &mut [Judged],
    history: &[ScriptRecord],
    frame: &Frame,
    t: u64,
    size: kit_ui::input::Size,
    audit: Audit,
) {
    for step in judged.iter_mut().filter(|s| s.from <= t && t < s.until) {
        let slot = history[step.script].steps[step.step]
            .subject
            .expect("only steps with a subject are judged");
        step.evaluated |= t <= step.to;
        step.under_opening &= t > step.to || steps::opening_up(frame);
        if let Some(s) = sample(frame, slot, t, size, audit) {
            step.samples.push(s);
            step.subject.get_or_insert_with(|| subject(frame, slot));
        }
    }
}

fn record_named(
    named: &mut [Vec<Subject>],
    found: &[game_probe::agent::steps::Found],
    frame: &Frame,
    t: u64,
) {
    for (i, f) in found.iter().enumerate().filter(|(_, f)| f.at == t) {
        named[i] = f.slots.iter().map(|&slot| subject(frame, slot)).collect();
    }
}

/// Every step of `history` that "every step shown" judges: those with a subject whose verb it
/// judges, in scripts that started, except a step that brings its subject back to where it
/// started on the window `camera` shows (`steps::rests_in_place`).
fn judged(history: &[ScriptRecord], camera: &Camera, audit: Audit) -> Vec<Judged> {
    let mut judged = Vec::new();
    for (number, script) in history.iter().enumerate() {
        if script.start.is_none() {
            continue;
        }
        for (index, step) in script.steps.iter().enumerate() {
            if step.subject.is_none()
                || !matches!(
                    step.verb,
                    vellum_protocol::script::Verb::Fly | vellum_protocol::script::Verb::Appear
                )
                || steps::rests_in_place(script, index, camera, audit)
            {
                continue;
            }
            let from = script.real(step.from).unwrap_or_default();
            let to = script.real(step.to).unwrap_or_default();
            judged.push(Judged {
                script: number,
                step: index,
                from,
                to,
                until: to + step_nanoseconds(audit),
                samples: Vec::new(),
                under_opening: true,
                subject: None,
                evaluated: false,
            });
        }
    }
    judged
}

/// Counts and reports the scripted steps whose subjects the replay sampled.
fn check_shown_steps(
    judged: &[Judged],
    history: &[ScriptRecord],
    audit: Audit,
    tally: &mut agent::Judged,
    faults: &mut Vec<Fault>,
) {
    for step in (judged.iter()).filter(|step| step.evaluated && !step.under_opening) {
        tally.step_shown(step.samples.len());
        let record = &history[step.script].steps[step.step];
        if let Some(message) = steps::step_shown(record, step.from, step.to, &step.samples, audit) {
            let elements: Vec<Subject> = step.subject.clone().into_iter().collect();
            let found = Found {
                rule: Rule::StepShown,
                slots: record.subject.into_iter().collect(),
                at: step.from,
                message,
            };
            faults.push(fault(&found, elements));
        }
    }
}

/// The object in `slot` as `frame` names it, or by its slot alone if the frame does not draw it.
fn subject(frame: &Frame, slot: usize) -> Subject {
    match card_of(frame, slot) {
        Some(index) => Subject {
            locator: locator_of(frame, index),
            rect: bounds(&frame.resolved[index as usize]),
        },
        None => Subject {
            locator: format!("object #{slot}"),
            rect: Rect::default(),
        },
    }
}

/// The fault for `found`, naming `elements` before what is wrong with them.
fn fault(found: &Found, elements: Vec<Subject>) -> Fault {
    let names: Vec<String> = elements.iter().map(Subject::describe).collect();
    let message = if names.is_empty() {
        found.message.clone()
    } else {
        format!("{} {}", names.join(" and "), found.message)
    };
    Fault {
        rule: found.rule,
        elements,
        at: found.at,
        message,
    }
}

/// `faults` with each rule's fault about the same elements kept once, the first. A board with
/// many cards finds many faults in every frame, so the faults already kept are looked up in a
/// set rather than scanned.
fn unique(faults: impl IntoIterator<Item = Fault>) -> Vec<Fault> {
    let mut seen: BTreeSet<(&'static str, Vec<String>)> = BTreeSet::new();
    let mut kept = Vec::new();
    for fault in faults {
        let key = (
            fault.rule.word(),
            fault
                .elements
                .iter()
                .map(|subject| subject.locator.clone())
                .collect(),
        );
        if seen.insert(key) {
            kept.push(fault);
        }
    }
    kept
}

#[doc(hidden)]
pub mod internal_tests {
    use super::{BTreeSet, CheckSchedule, Judged};

    pub fn only_visibility_samples_on_the_clock_and_in_a_step_discount_audit_frames() {
        let judged = |from, until| Judged {
            script: 0,
            step: 0,
            from,
            to: until,
            until,
            samples: Vec::new(),
            subject: None,
            evaluated: false,
            under_opening: false,
        };
        let mut schedule = CheckSchedule {
            checked: BTreeSet::from([10]),
            found: Vec::new(),
            face_checks: Vec::new(),
            judged: vec![judged(31, 40), judged(10, 30), judged(12, 18)],
            naming: BTreeSet::from([15]),
            sampled: BTreeSet::from([5, 10, 12, 15, 20, 30, 34, 35, 40]),
            all: BTreeSet::from([5, 10, 12, 15, 20, 25, 30, 34, 35, 40]),
        };
        // The ordinary tick at 20 and the final partial tick at 34 are visibility-only.
        // Idle, off-clock and past-end samples, plus checks and fault names, are charged.
        assert_eq!(schedule.visibility_only_frames(5, 34), 2);
        schedule.all.remove(&34);
        assert_eq!(schedule.visibility_only_frames(5, 34), 1);
    }
}

//! The test driver: a recording played through the client inside the test process, driven with
//! locators and actions in the manner of Playwright (docs/vellum-3d.md, "The test driver").
//!
//! The test owns the clock, so nothing waits by itself: an action happens at the clock's
//! present time, and the clock moves only in `step`, `still` and `seek`. A recording plays on
//! a clock of its own: each recorded reply is given 400 milliseconds after the table comes to
//! rest in the view it answers, so every moment has the same time on every run. A test that
//! acts first answers the view itself, from the recording's responses.
//!
//! This driver uses the same client, inputs and replies as the app.

mod check;
#[doc(hidden)]
pub use check::internal_tests as check_tests;
mod cues;
mod explain;
use explain::Capture;
mod gesture;
mod glyphs;
mod keys;
mod playthrough;
mod recording;
mod setup;
mod story;

use crate::client;
use client::{Client, Config, Input, SessionCommand};
use kit_ui::input::Input as DeviceInput;
use std::fmt::{self, Write};
use std::sync::Arc;

use kit_base::data::Data;

use glam::Vec2;
use vellum_protocol::GameUpdate;
use vellum_protocol::card_records::CardRecords;
use vellum_protocol::protocol::Side;
use vellum_protocol::script::Verb;

pub use check::{Mode, OVER_TIME, StepMoment, TimelineStep};
pub use game_probe::driver::{
    Action, Duration, Element, KeyChord, Moment, Name, OPEN, Offset, ParseError, RECORDINGS,
    REPLY_DELAY, TICK, key_code, plays_on, point,
};
pub use glyphs::stub_client_icons;
pub use kit_probe::agent::Checked;
pub use recording::{Answer, Recording, Responses};
pub use story::{settings_element, settings_element_with_words, settings_story_font_scale};

use self::cues::Cues;
use game_play::play::record::Plant;
use game_table::faces::FaceList;
use kit_frame::frame::{Frame, Sound, StateBits, Wake};
use kit_probe::agent::tree::locator_of;
use kit_probe::agent::{Fault, locate};
use kit_probe::driver::{moment_distance, offset_from};
use kit_scene::hit::{bounds, uncovered};
use kit_ui::input::{
    AssetReady, Button, Insets, Modifiers, Pointer, PointerKind, PointerPhase, Size, Tier,
};

/// How long `still` runs the clock before it gives up on the table coming to rest.
const STILL_LIMIT: Duration = Duration::from_millis(600_000);
/// How many moves a drag makes between its press and its release, and the step after each.
const DRAG_MOVES: u32 = 8;
const DRAG_STEP: Duration = Duration::from_millis(16);

/// Why the driver could not do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriverError(pub String);

impl fmt::Display for DriverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DriverError {}

/// Whether `Page`'s client frame is up to date at `Page::now`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RenderState {
    /// Needs a `Client::frame(now)` pass before reading frame state.
    Dirty,
    /// Rendered at `now` with no pending inputs.
    Clean,
    /// Rendered at `now` after an input; one follow-up `Client::frame(now)` settles hover/scroll.
    NeedsSettle,
}

/// A recording played through a client, for one seat in one window.
pub struct Page {
    /// The recording and what is read from it, shared with the pages `fresh` makes, which
    /// play it again: copying them for each play took about a fifth of a test's time.
    recording: Arc<Recording>,
    views: Arc<[GameUpdate]>,
    /// The card records the recording starts with, from which the client lists its faces.
    cards: Option<Arc<CardRecords>>,
    responses: Responses,
    name: String,
    seat: Side,
    size: Size,
    /// Physical pixels to a logical point, as the client is told ([`Page::with_scale`]).
    scale: f32,
    /// The window's safe area, for the client and the checks alike ([`Page::with_safe_area`]).
    safe_area: Insets,
    /// The visual tier the client is told of whenever it is made anew ([`Page::with_tier`]).
    tier: Tier,
    font_scale: crate::settings::FontScale,
    words: game_table::words::Words,
    tick: Duration,
    cues: Cues,
    client: Client,
    /// The clock, in nanoseconds since the recording's start.
    now: u64,
    /// The single moment selected by a captured table story, if this page plays one.
    #[cfg(feature = "stories")]
    story_moment: Option<u64>,
    /// How many views the client has been given.
    released: usize,
    /// The index of the first view of the latest batch given together.
    batch: usize,
    /// Since when the client has been at rest with nothing left to do, if it is.
    rest_since: Option<u64>,
    /// Every input handed to the client, in order, and the time of each.
    inputs: Vec<Input>,
    given_at: Vec<u64>,
    capture: Capture,
    /// The faults planted in the recording's scripts (`plant`).
    plants: Vec<Plant>,
    /// Whether scripts play faster while many updates wait (`Client::set_catch_up`).
    catch_up: bool,
    /// Each named moment of the recording, with its time, once asked for.
    moments: Option<Vec<(Name, u64)>>,
    /// Every step of the recording's scripts, once asked for.
    steps: Option<Vec<StepMoment>>,
    heard: Vec<(u64, Sound)>,
    commands: Vec<SessionCommand>,
    /// The glyph pages a host has given (`give_glyphs`), given again whenever the client is
    /// made anew, so that its text keeps drawing after a seek back.
    glyphs: Vec<AssetReady>,
    fallback_font: Option<Arc<Vec<u8>>>,
    missing_character: Option<(u64, u8)>,
    stories: Arc<[crate::stories::Source]>,
    /// Whether the driver answers every glyph and icon the client asks for itself, as it does
    /// unless a host that draws gives the glyphs ([`Page::with_host_atlas`]).
    stub_atlas: bool,
    /// Whether `self.client`'s last frame already reflects the state at `self.now`.
    render_state: RenderState,
}

impl Page {
    /// The same page, naming its recording `name` in faults and errors.
    #[must_use]
    pub fn named(mut self, name: &str) -> Self {
        name.clone_into(&mut self.name);
        self
    }

    /// The same page at its start, in a window whose safe area starts `safe_area` in from each
    /// edge: the client lays out within it and the interface checks hold it to the same insets.
    #[must_use]
    pub fn with_safe_area(mut self, safe_area: Insets) -> Self {
        self.safe_area = safe_area;
        self.restart();
        self
    }

    /// The same page at its start, in a window of `scale` physical pixels to a logical point, as
    /// a Retina display is at 2. The client lays out in logical points still, so where every
    /// element is stays the same, but it asks for its glyphs at that scale and gives its clips
    /// in physical pixels, as it does in the desktop app.
    #[must_use]
    pub fn with_scale(mut self, scale: f32) -> Self {
        assert!(scale.is_finite() && scale > 0.0, "a scale is positive");
        if (scale - self.scale).abs() > f32::EPSILON {
            self.scale = scale;
            self.restart();
        }
        self
    }

    /// The same page at its start, with the interface font scale applied through settings.
    #[must_use]
    pub fn with_font_scale(mut self, font_scale: crate::settings::FontScale) -> Self {
        if font_scale != self.font_scale {
            self.font_scale = font_scale;
            self.restart();
        }
        self
    }

    /// Physical pixels to a logical point ([`Page::with_scale`]).
    #[must_use]
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Sets the length of a tick of the clock.
    pub fn set_tick(&mut self, tick: Duration) {
        assert!(tick.0 > 0, "a tick has a length");
        self.tick = tick;
    }

    /// The client the page plays the recording through, for a test that must see the commands
    /// its inputs send. The page answers every command from the recording whenever it renders,
    /// so a test that takes this and reads `Client::next_command` itself must not call a
    /// method of the page that renders (`frame`, `step`, `press`) before it has read them.
    pub fn client_mut(&mut self) -> &mut Client {
        self.render_state = RenderState::Dirty;
        &mut self.client
    }

    /// The session commands the client has sent since the last call.
    pub fn take_commands(&mut self) -> Vec<SessionCommand> {
        std::mem::take(&mut self.commands)
    }

    /// The clock, in nanoseconds since the recording's start.
    #[must_use]
    pub fn now(&self) -> u64 {
        self.now
    }

    /// Whether the recording has played to its end: every view has been given and the table
    /// rests in the last.
    #[must_use]
    pub fn ended(&self) -> bool {
        self.released >= self.views.len() && self.rest_since.is_some() && self.cues.done()
    }

    /// The next verb the client played as an instant change because it is not built yet, each
    /// verb returned once.
    pub fn next_unbuilt(&mut self) -> Option<Verb> {
        self.client.next_unbuilt()
    }

    /// The match's faces, as the client listed them from the recording's card records: what a
    /// host hands its asset workers (`Client::faces`).
    #[must_use]
    pub fn faces(&self) -> &FaceList {
        self.client.faces()
    }

    /// When the client was given the latest view, in nanoseconds since the recording's start.
    #[must_use]
    pub fn view_given_at(&self) -> Option<u64> {
        (self.inputs.iter().zip(&self.given_at).rev())
            .find(|(input, _)| matches!(input, Input::Update(_)))
            .map(|(_, &at)| at)
    }

    /// The page with scripts played at real time however many updates wait, unless `catch_up`;
    /// it starts again if that changes.
    #[must_use]
    pub fn with_catch_up(mut self, catch_up: bool) -> Self {
        if catch_up != self.catch_up {
            self.catch_up = catch_up;
            self.restart();
        }
        self
    }

    /// The window the page lays its frames out in, in logical points.
    #[must_use]
    pub fn size(&self) -> Size {
        self.size
    }

    /// Every input handed to the client so far, in order.
    #[must_use]
    pub fn inputs(&self) -> &[Input] {
        &self.inputs
    }

    /// The frame already built by the most recent render at the present time, rendering once if
    /// needed without triggering an extra settle pass.
    pub fn last_frame(&mut self) -> &Frame {
        self.render();
        self.client.last_frame()
    }

    /// The frame at the present time. With a stub atlas, every glyph its text asked for is
    /// delivered first.
    pub fn frame(&mut self) -> &Frame {
        self.render();
        if self.stub_atlas {
            self.deliver_stub_glyphs();
        }
        self.render_state = RenderState::Clean;
        let _ = self.client.frame(self.now);
        if self.stub_atlas && self.deliver_stub_glyphs() {
            self.render_state = RenderState::Clean;
            return self.client.frame(self.now);
        }
        self.client.last_frame()
    }

    /// The element `locator` names in the present frame.
    ///
    /// # Panics
    ///
    /// When the locator names no element or several, with the nearest names and the clock's state.
    pub fn find(&mut self, locator: &str) -> Element {
        self.try_find(locator)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// The element `locator` names in the present frame.
    ///
    /// # Errors
    ///
    /// When the locator names no element or several; the message ends with the clock's state.
    pub fn try_find(&mut self, locator: &str) -> Result<Element, DriverError> {
        let frame = self.frame();
        match locate(frame, locator) {
            Ok(index) => {
                let element = &frame.resolved[index as usize];
                Ok(Element {
                    index,
                    role: element.role,
                    name: frame.name(element.name).to_owned(),
                    place: element.place,
                    rect: bounds(element),
                    interactive: element.interactive,
                    state: element.state,
                })
            }
            Err(error) => Err(self.error(&error.to_string())),
        }
    }

    /// The faults every interface check finds in the present frame.
    pub fn faults(&mut self) -> Vec<Fault> {
        let context = self.context();
        let mut faults = game_probe::agent::check(self.frame(), &context);
        self.check_navigation(&context, &mut faults);
        faults
    }

    /// Runs every interface check on the present frame.
    ///
    /// # Panics
    ///
    /// When a check finds a fault, with every fault and the clock's state.
    pub fn check(&mut self) {
        let faults = self.faults();
        if faults.is_empty() {
            return;
        }
        let context = self.context();
        let printed: Vec<String> = faults
            .iter()
            .map(|fault| game_probe::agent::print_fault(fault, &self.name, self.seat, &context))
            .collect();
        panic!("{}", self.error(&printed.join("\n")));
    }

    /// The tuning the page's client was made with.
    #[must_use]
    pub fn data(&self) -> &Arc<Data> {
        self.client.data()
    }

    /// The table the page's client shows now.
    #[must_use]
    pub fn table(&self) -> &game_table::table::Table {
        self.client.table()
    }

    /// The spans and streaks the table shows now: the marks and arrows among them.
    #[must_use]
    pub fn lit(&self) -> &game_play::light::Lit {
        self.client.lit()
    }

    /// Presses and releases the primary button where `locator`'s element is uncovered.
    pub fn press(&mut self, locator: &str) {
        self.click(locator, Button::Primary);
    }

    /// Presses and releases `button` where `locator`'s element is uncovered: the secondary
    /// button is a right click, which the `menu` action gives.
    pub fn click(&mut self, locator: &str, button: Button) {
        let point = self.point(locator);
        self.pointer(PointerPhase::Down, point, button);
        self.pointer(PointerPhase::Up, point, button);
        self.render();
    }

    /// Moves the pointer to where `locator`'s element is uncovered.
    pub fn hover(&mut self, locator: &str) {
        let point = self.point(locator);
        self.pointer(PointerPhase::Move, point, Button::None);
        self.render();
    }

    /// Presses on `from`'s element, moves in eight even steps along the straight line to `to`'s
    /// element with a 16 ms step after each, and releases there.
    pub fn drag(&mut self, from: &str, to: &str) {
        let (start, end) = (self.point(from), self.point(to));
        self.drag_between(start, end);
    }

    /// Moves the pointer to `point`, in logical points.
    pub fn move_to(&mut self, point: Vec2) {
        self.pointer(PointerPhase::Move, point, Button::None);
        self.render();
    }

    /// Runs the clock for `duration`, giving each recorded reply when it is due.
    pub fn step(&mut self, duration: Duration) {
        self.advance_to(self.now + duration.0);
    }

    /// Plays `script`, one action a line, through the same methods. Blank lines and lines that
    /// start with `#` are skipped.
    ///
    /// # Panics
    ///
    /// When a line is not an action, or when an action fails.
    pub fn run(&mut self, script: &str) {
        for line in script.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let action: Action = line.parse().unwrap_or_else(|error| panic!("{error}"));
            self.act(&action);
        }
    }

    /// Does one action, or says why it cannot be done without doing it: a locator that names
    /// no element or several, or an element that is covered.
    ///
    /// # Errors
    ///
    /// When a locator of the action names no single uncovered element in the present frame.
    pub fn try_act(&mut self, action: &Action) -> Result<(), DriverError> {
        for locator in action
            .locators()
            .into_iter()
            .filter(|text| point(text).is_none())
        {
            let element = self.try_find(locator)?;
            if uncovered(self.frame(), element.index).is_none() {
                let message = format!("no part of '{locator}' can be pressed: it is covered");
                return Err(self.error(&message));
            }
        }
        self.act(action);
        Ok(())
    }

    /// Where the page is: how many views the client has been given, of how many, and whether
    /// anything on the table is moving.
    pub fn position(&mut self) -> (usize, usize, bool) {
        self.render();
        if self.render_state == RenderState::NeedsSettle {
            self.render_state = RenderState::Clean;
            self.client.frame(self.now);
        }
        (
            self.released,
            self.views.len(),
            self.client.wake() != Wake::Never,
        )
    }

    /// Does one action.
    pub fn act(&mut self, action: &Action) {
        match action {
            Action::Press(locator) => self.press(locator),
            Action::Touch(phase, locator) => {
                let position = self.point(locator);
                self.give(Input::Device(DeviceInput::Pointer(Pointer {
                    id: 0,
                    kind: PointerKind::Touch,
                    phase: *phase,
                    position,
                    button: Button::Primary,
                    wheel: Vec2::ZERO,
                    modifiers: Modifiers::default(),
                })));
                self.render();
            }
            Action::Hover(locator) => self.hover(locator),
            Action::Menu(locator) => self.click(locator, Button::Secondary),
            Action::Drag(from, to) => self.drag(from, to),
            Action::Hold(from, to) => {
                let (start, end) = (self.point(from), self.point(to));
                self.hold_between(start, end);
            }
            Action::Type(locator, text) => self.type_text(locator, text),
            Action::Key(chord) => self.key_chord(*chord),
            Action::Nav(action) => self.nav(*action),
            Action::Pad(event) => self.pad(*event),
            Action::Move(point) => self.move_to(*point),
            Action::Wheel(locator, by) => {
                let point = self.point(locator);
                self.wheel(point, *by);
            }
            Action::Step(duration) => self.step(*duration),
            Action::Still => self.still(),
        }
    }

    /// Every named moment of the recording with its time, as the recording plays on its own
    /// clock with no action taken. Views given together, because the game played on
    /// without the viewer, share the moment the last of them comes to rest. Each view's steps
    /// are listed after it, though they play before it rests, each at the middle of its span as
    /// the client's script clock played it.
    pub fn moments(&mut self) -> Vec<(Name, Duration)> {
        self.named_moments()
            .iter()
            .map(|&(name, time)| (name, Duration(time)))
            .collect()
    }

    /// Goes to `moment`, starting the recording over first when it lies in the past.
    ///
    /// # Errors
    ///
    /// When the recording has no such moment.
    pub fn seek(&mut self, moment: &Moment) -> Result<(), DriverError> {
        let time = self.time_of(moment)?;
        if time < self.now {
            self.restart();
        }
        // A view's moment is when the table rested after its batch, which can be after the reply
        // to it fell due, so that reply is held until then and falls due one delay after it.
        let held = self.batch_end(moment);
        self.advance_until(time, held);
        // The table rested at the moment itself, not at an offset after it: moving the rest to
        // the offset time would delay every later reply, and with it the rest of the recording.
        if let (Some(_), Moment::Named { name, .. }) =
            (held.filter(|&h| h == self.released), moment)
        {
            let at_rest = self.time_of(&Moment::Named {
                name: *name,
                offset: Default::default(),
            })?;
            if self.rest_since.is_some_and(|rest| rest < at_rest) {
                self.rest_since = Some(at_rest);
            }
        }
        Ok(())
    }

    /// The time of `moment`, in nanoseconds since the recording's start.
    ///
    /// # Errors
    ///
    /// When the recording has no such moment.
    pub fn time_of(&mut self, moment: &Moment) -> Result<u64, DriverError> {
        let (name, offset) = match *moment {
            Moment::At(duration) => return Ok(duration.0),
            Moment::Named { name, offset } => (name, offset),
        };
        let moments = self.named_moments();
        let Some(&(_, time)) = moments.iter().find(|(known, _)| *known == name) else {
            // The five nearest: moments of the same kind first, then by their numbers.
            let mut near: Vec<Name> = moments.iter().map(|&(known, _)| known).collect();
            near.sort_by_key(|&known| moment_distance(known, name));
            near.truncate(5);
            let names: Vec<String> = near.iter().map(ToString::to_string).collect();
            return Err(DriverError(format!(
                "the recording has no moment '{name}'; the nearest are {}",
                names.join(", ")
            )));
        };
        Ok(offset_from(time, offset))
    }

    /// The clock's state, which ends every failure's message: the time, the view, and whether
    /// anything is moving.
    pub fn clock(&mut self) -> String {
        self.render();
        let mut out = format!(
            "t={} view {} of {}",
            Duration(self.now),
            self.released,
            self.views.len()
        );
        if self.client.wake() == Wake::Never {
            out.push_str(", at rest");
            return out;
        }
        let frame = self.client.frame(self.now);
        let moving: Vec<String> = (0..frame.resolved.len() as u32)
            .filter(|&index| frame.resolved[index as usize].state.has(StateBits::MOVING))
            .take(3)
            .map(|index| locator_of(frame, index))
            .collect();
        out.push_str(", animating");
        if !moving.is_empty() {
            let _ = write!(out, " ({})", moving.join(", "));
        }
        out.push_str(": do the `still` action first? (`--do still` in `just client`)");
        out
    }

    fn error(&mut self, message: &str) -> DriverError {
        DriverError(format!("{message}\n{}", self.clock()))
    }

    fn pointer(&mut self, phase: PointerPhase, position: Vec2, button: Button) {
        self.give(Input::Device(DeviceInput::Pointer(Pointer {
            id: 0,
            kind: PointerKind::Mouse,
            phase,
            position,
            button,
            wheel: Vec2::ZERO,
            modifiers: Modifiers::default(),
        })));
    }

    fn give(&mut self, input: Input) {
        self.render_state = RenderState::Dirty;
        let before = self.client.face_generation();
        let listed = self.client.faces().faces().len();
        self.inputs.push(input.clone());
        self.given_at.push(self.now);
        self.client.handle(input);
        // A new list has no layers. A list that grew during play keeps the layers of the faces
        // it held, so only the faces added need stub layers.
        let landed = if self.client.face_generation() == before {
            listed
        } else {
            0
        };
        if self.stub_atlas && self.client.faces().faces().len() > landed {
            let ready: Vec<AssetReady> = self.client.faces().all_ready().skip(landed).collect();
            for ready in ready {
                self.inputs
                    .push(Input::Device(DeviceInput::Assets(ready.clone())));
                self.given_at.push(self.now);
                self.client
                    .handle(Input::Device(DeviceInput::Assets(ready)));
            }
        }
    }

    /// Gives the client the next view, and every view after it that follows unasked.
    fn release(&mut self) {
        self.batch = self.released;
        while let Some(update) = self.views.get(self.released) {
            let update = update.clone();
            self.released += 1;
            let unasked = plays_on(&update);
            self.give(Input::Update(Box::new(update)));
            if !unasked {
                break;
            }
        }
        self.rest_since = None;
    }

    /// Computes the frame at the present time, and answers every command it sends from the
    /// recording, until it sends none.
    fn render(&mut self) {
        self.give_cues();
        if self.render_state != RenderState::Dirty {
            return;
        }
        let had_input = self.given_at.last().is_some_and(|&at| at == self.now);
        loop {
            self.client.prepare_scroll(self.now);
            self.client.prepare_story(self.now);
            let sounds = &self.client.frame(self.now).sounds;
            self.heard.extend(sounds.iter().map(|s| (self.now, *s)));
            let mut answered = false;
            while let Some(command) = self.client.next_command() {
                self.commands.push(command.clone());
                let answer = match self.responses.answer(&command) {
                    Ok(answer) => answer,
                    Err(message) => panic!("{}", self.error(&message)),
                };
                self.give(Input::Reply(answer.reply));
                if answer.plays_on {
                    self.release();
                }
                answered = true;
            }
            if !answered {
                break;
            }
        }
        if self.client.wake() == Wake::Never {
            // When the last script ended, not when this frame found it ended, so that a reply is
            // given at the same time however often the clock was stopped.
            let rested = self.client.rested();
            self.rest_since.get_or_insert(rested);
        } else {
            self.rest_since = None;
        }
        self.render_state = if had_input {
            RenderState::NeedsSettle
        } else {
            RenderState::Clean
        };
    }

    /// When the recorded reply to the present view is due, if one is.
    fn reply_due(&self) -> Option<u64> {
        if self.released >= self.views.len() && !self.client.seen_cards_mounted() {
            return None;
        }
        self.rest_since.map(|rest| rest + self.reply_delay().0)
    }

    /// Runs the clock to `target`, giving each recorded reply when it is due.
    fn advance_to(&mut self, target: u64) {
        self.advance_until(target, None);
    }

    /// `advance_to`, but once `held` views are released, no reply is given up to `target`.
    fn advance_until(&mut self, target: u64, held: Option<usize>) {
        self.render();
        loop {
            if let Some(due) = self.reply_due()
                && due <= self.now
                && !(held == Some(self.released) && self.now <= target)
            {
                if self.client.seen_cards_mounted() {
                    self.rest_since = None;
                    self.press(&self.done_button());
                    assert!(
                        !self.client.seen_cards_mounted(),
                        "pressing Done must resume playback"
                    );
                } else {
                    self.release();
                    self.render();
                }
                continue;
            }
            if self.now >= target {
                return;
            }
            let waiting = held != Some(self.released);
            self.now = self
                .next_frame()
                .min(self.reply_due().filter(|_| waiting).unwrap_or(u64::MAX))
                .min(target);
            self.render_state = RenderState::Dirty;
            self.render();
        }
    }

    pub(super) fn named_moments(&mut self) -> &[(Name, u64)] {
        if self.moments.is_none() {
            let mut playing = self.fresh(true);
            let moments = playing.play_through();
            self.steps = Some(playthrough::collect_steps(&playing));
            self.moments = Some(moments);
        }
        self.moments.as_deref().expect("just set")
    }

    /// The same recording at its start, with the same faults planted and no action taken, the
    /// client keeping a record of its scripts if `records`.
    fn fresh(&self, records: bool) -> Self {
        let mut page = Self {
            recording: Arc::clone(&self.recording),
            views: Arc::clone(&self.views),
            cards: self.cards.clone(),
            responses: Responses::shared(Arc::clone(&self.recording)),
            name: self.name.clone(),
            seat: self.seat,
            size: self.size,
            scale: self.scale,
            safe_area: self.safe_area,
            tier: self.tier,
            font_scale: self.font_scale,
            words: self.words.clone(),
            tick: self.tick,
            cues: self.cues.fresh(),
            client: Client::new(Arc::clone(self.client.data()), Config::LARGEST),
            now: 0,
            #[cfg(feature = "stories")]
            story_moment: None,
            released: 0,
            batch: 0,
            rest_since: None,
            inputs: Vec::new(),
            given_at: Vec::new(),
            capture: if records {
                Capture::Scripts
            } else {
                Capture::None
            },
            plants: self.plants.clone(),
            catch_up: self.catch_up,
            moments: Some(Vec::new()),
            steps: Some(Vec::new()),
            heard: Vec::new(),
            commands: Vec::new(),
            glyphs: self.glyphs.clone(),
            fallback_font: self.fallback_font.clone(),
            missing_character: self.missing_character,
            stories: Arc::clone(&self.stories),
            stub_atlas: self.stub_atlas,
            render_state: RenderState::Dirty,
        };
        page.begin()
            .expect("the replay font was already registered");
        page
    }
}

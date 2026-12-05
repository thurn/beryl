//! The autoplayer: the real client, played against a `SyncSession` by seeded random input, with
//! every generic interface check run on every frame (docs/beryl-3d.md, "Interface checks").
//!
//! Each tick it hands the client what the session sent, draws the frame at a fixed step of the
//! clock, checks it, and then picks one action from the seed: a press on something the frame
//! lists as pressable (`kit_probe::agent::pressable`), a drag of a card onto something
//! pressable, a key, the same press twice in one tick, or opening the settings sheet and
//! closing it again later. The commands the client sends answer the human's decisions. The
//! session plays the AI's side on the calling thread at a fixed budget, so a run is a function
//! of its seed, deck, seat and window.
//!
//! A run fails when the client or session panics, when a check finds a fault, when the session
//! reports an illegal state or a stall (a default budget of the engine that the game passed),
//! when the game is soft-locked (`SoftLock`) or another `Verdict` says so, or when the game has
//! not ended after `MOST_TICKS`. The failure names the seed, the tick, the deck, the seat, the
//! window and the command that repeats the run, `beryl --autoplay`, and writes a recording of
//! the views the run reached, which the `just client` tools open (`recording`).

mod driven;
mod recording;
mod soft_lock;

pub use driven::{Driven, Opens};

pub use recording::{NAME as RECORDING_NAME, default_dir as default_recording_dir};
pub use soft_lock::{SOFT_LOCK, SOFT_LOCK_TICKS, SoftLock};

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use app_client::command::Reply;
use app_client::driver::stub_client_icons;
use app_client::{Client, Config, Input};
use beryl_protocol::SessionError;
use beryl_protocol::protocol::{PlayerView, Status};
use beryl_session::Seat;
use game_play::play::record::ScriptRecord;
use game_probe::agent::steps::{Found, segment_checks};
use glam::Vec2;
use kit_base::data::Data;
use kit_frame::frame::{Frame, Role, StateBits};
use kit_probe::agent::checks::{KeptArrow, keep_arrows, lines_hold};
use kit_probe::agent::tree::locator_of;
use kit_probe::agent::{Context, Fault, press_point, pressable};
use kit_probe::driver::atlas::{STUB_PAGE, stub_glyph};
use kit_ui::input::{
    AssetReady, Button, GlyphCell, Input as DeviceInput, Key, KeyCode, KeyPhase, Modifiers,
    Pointer, PointerKind, PointerPhase, Size,
};

use recording::Messages;

/// The most ticks a run may take before it fails as unfinished: about five and a half minutes
/// of the client's clock, far more than a game with the orange button pressed often needs.
pub const MOST_TICKS: u32 = 20_000;

/// The length of a tick: one frame at 60 frames a second, in nanoseconds.
pub const TICK: u64 = 16_666_667;

/// The agent in the other seat: the one that answers at once, so that a run's time goes to the
/// client and its checks.
pub const OPPONENT: &str = "greedy";

/// The window of the regular size class (the desktop layout) that the runs use.
pub const REGULAR_WINDOW: Size = Size {
    width: 1440.0,
    height: 900.0,
};

/// The window of the compact size class (the phone layout) that the runs use.
pub const COMPACT_WINDOW: Size = Size {
    width: 393.0,
    height: 759.0,
};

/// The buttons the autoplayer never presses, by name: those that end the game or leave it
/// (conceding, quitting, a new game, leaving a table), and the bug report, whose sheet waits on
/// a screenshot that only a host with a renderer takes. Each ends the run without exercising
/// the game, which is what the run is for.
const NEVER_PRESSED: [&str; 6] = [
    "Concede",
    "Confirm Concede",
    "Quit",
    "New Game",
    "Leave table",
    "Report bug",
];

/// Physical pixels to a logical point in every run.
const SCALE: f32 = 2.0;

/// How many ticks the settings sheet stays open before the autoplayer presses Escape.
const SETTINGS_OPEN: u32 = 30;

/// One run: what the seed, deck, seat and window make a pure function of.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub seed: u64,
    /// A key in `beryl_protocol::DECKS`.
    pub deck: String,
    pub seat: Seat,
    pub size: Size,
}

impl Run {
    /// The command line that repeats this run.
    #[must_use]
    pub fn command(&self) -> String {
        format!(
            "beryl --autoplay {} --deck {} --seat {} --window {}x{}",
            self.seed,
            self.deck,
            seat_number(self.seat),
            self.size.width,
            self.size.height
        )
    }
}

/// The seat's number on the command line: 0 or 1.
#[must_use]
pub fn seat_number(seat: Seat) -> u8 {
    u8::from(seat != Seat::P0)
}

/// What a `Verdict` is shown each tick, after the frame's checks ran.
pub struct Tick<'a> {
    pub number: u32,
    pub frame: &'a Frame,
    /// What the frame lists as pressable, with where a press lands.
    pub pressable: &'a [Target],
    /// The latest view the session sent, if any.
    pub view: Option<&'a PlayerView>,
    /// Whether a click the client sent awaits the session's reply.
    pub waiting: bool,
}

/// A rule over the whole run that the frame checks cannot judge alone, such as a soft lock
/// (nothing can be pressed and no decision is pending for many ticks). It returns why the run
/// fails at this tick, or None.
pub trait Verdict {
    fn judge(&mut self, tick: &Tick<'_>) -> Option<String>;
}

/// The frame checks a run uses: the generic interface checks and the game frame checks. A test
/// replaces them to see that a fault fails the run.
pub type Check = Box<dyn FnMut(&Frame, &Context) -> Vec<Fault>>;

/// Something the frame lists as pressable.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    /// Its tree line's locator, as a fault or a drive script names it.
    pub locator: String,
    pub role: Role,
    pub primary: bool,
    /// Where a press lands on it.
    pub at: Vec2,
}

/// Why a run failed.
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// The frame checks found faults.
    Faults(Vec<Fault>),
    /// The session reported a state the game should never be in.
    Illegal(String),
    /// The game passed one of the engine's default budgets.
    Stall,
    /// A `Verdict` failed the run.
    Verdict(String),
    /// The game had not ended after `MOST_TICKS`.
    Unfinished,
    /// The client or the session panicked, with this message.
    Panic(String),
}

/// A failed run.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub run: Run,
    pub tick: u32,
    pub why: Why,
    /// Every action taken before the failure, one line each.
    pub actions: Vec<String>,
    /// The game's position at the failure (`beryl_session::Progress::state`), or 0 before the
    /// game began.
    pub hash: u64,
    /// The recording of the views the run reached, or why it could not be written.
    pub recording: Result<PathBuf, String>,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Run {
            seed,
            deck,
            seat,
            size,
        } = &self.run;
        write!(f, "autoplay seed {seed} failed at tick {}: ", self.tick)?;
        match &self.why {
            Why::Faults(faults) => {
                write!(f, "{} fault(s)", faults.len())?;
                for fault in faults {
                    write!(f, "\n  {} {}", fault.rule.word(), fault.message)?;
                }
            }
            Why::Illegal(what) => write!(f, "the session reported {what}")?,
            Why::Stall => write!(f, "the game passed a budget of the engine")?,
            Why::Verdict(why) => write!(f, "{why}")?,
            Why::Unfinished => write!(f, "the game had not ended after {MOST_TICKS} ticks")?,
            Why::Panic(message) => write!(f, "a panic: {message}")?,
        }
        if let Some(last) = self.actions.last() {
            write!(f, "\n  last action: {last}")?;
        }
        write!(
            f,
            "\n  deck {deck}, seat {}, window {}x{}",
            seat_number(*seat),
            size.width,
            size.height
        )?;
        match &self.recording {
            Ok(path) => write!(
                f,
                "\n  recording: {}\n  open it: {}",
                path.display(),
                recording::open_command(path, &self.run)
            )?,
            Err(why) => write!(f, "\n  no recording: {why}")?,
        }
        write!(f, "\n  repeat: {}", self.run.command())
    }
}

/// A run that played its game to the end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finished {
    /// Every action taken, one line each.
    pub actions: Vec<String>,
    /// The game's position when it ended (`beryl_session::Progress::state`).
    pub hash: u64,
    pub ticks: u32,
    /// The turn the game ended on.
    pub turn: u16,
}

/// An action the autoplayer takes in one tick.
#[derive(Clone, Debug, PartialEq)]
enum Action {
    /// Nothing: the clock moves on.
    Wait,
    Press(Target),
    /// The same press delivered twice in one tick, as an impatient double click.
    PressTwice(Target),
    Drag(Target, Target),
    Key(KeyCode),
    /// A press on the settings button; Escape closes the sheet `SETTINGS_OPEN` ticks later.
    Settings(Target),
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Wait => write!(f, "wait"),
            Self::Press(target) => write!(f, "press {}", target.locator),
            Self::PressTwice(target) => write!(f, "press twice {}", target.locator),
            Self::Drag(from, to) => write!(f, "drag {} to {}", from.locator, to.locator),
            Self::Key(code) => write!(f, "key {code:?}"),
            Self::Settings(target) => write!(f, "settings {}", target.locator),
        }
    }
}

/// A seeded generator of the `SplitMix64` kind: enough for choosing actions, and no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `bound`, which is above 0.
    fn below(&mut self, bound: usize) -> usize {
        usize::try_from(self.next() % bound as u64).expect("below a usize")
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        (!items.is_empty()).then(|| &items[self.below(items.len())])
    }
}

/// The autoplayer, set up for one run.
pub struct Autoplay {
    run: Run,
    check: Check,
    verdicts: Vec<Box<dyn Verdict>>,
    opens: Option<Opens>,
    recordings: PathBuf,
}

impl Autoplay {
    /// A run against a `SyncSession`, with the usual checks and the soft-lock rule, that writes
    /// a failure's recording in `default_recording_dir`.
    #[must_use]
    pub fn new(run: Run) -> Self {
        Self {
            run,
            check: Box::new(game_probe::agent::check),
            verdicts: vec![Box::new(SoftLock::default())],
            opens: Some(Box::new(driven::sync_session)),
            recordings: recording::default_dir(),
        }
    }

    /// The same run against the session `opens` makes.
    #[must_use]
    pub fn against(mut self, opens: Opens) -> Self {
        self.opens = Some(opens);
        self
    }

    /// The same run, writing a failure's recording in `dir`.
    #[must_use]
    pub fn recording_to(mut self, dir: PathBuf) -> Self {
        self.recordings = dir;
        self
    }

    /// The same run with `check` in place of the frame checks.
    #[must_use]
    pub fn checking(mut self, check: Check) -> Self {
        self.check = check;
        self
    }

    /// The same run, with `verdict` also judging every tick.
    #[must_use]
    pub fn judged_by(mut self, verdict: Box<dyn Verdict>) -> Self {
        self.verdicts.push(verdict);
        self
    }

    /// Plays the run to the game's end.
    ///
    /// # Errors
    ///
    /// When the run fails, with the seed, the tick, the command that repeats it and the path of
    /// its recording; or with tick 0 when the deck is unknown or the app's data does not load.
    pub fn play(mut self) -> Result<Finished, Box<Failure>> {
        let mut trail = Trail::default();
        // The client and the session are dropped with a panic. Only the trail, which holds
        // plain values, is read after one.
        let played = catch_unwind(AssertUnwindSafe(|| self.ticks(&mut trail)));
        let why = match played {
            Ok(Ok(turn)) => {
                return Ok(Finished {
                    actions: trail.actions,
                    hash: trail.hash,
                    ticks: trail.tick,
                    turn,
                });
            }
            Ok(Err(why)) => why,
            Err(panic) => Why::Panic(panic_message(panic.as_ref())),
        };
        let recording = recording::write(&self.recordings, &self.run, trail.messages);
        Err(Box::new(Failure {
            run: self.run,
            tick: trail.tick,
            why,
            actions: trail.actions,
            hash: trail.hash,
            recording,
        }))
    }

    /// Plays tick after tick, keeping `trail` up to date, and gives the turn the game ended on.
    fn ticks(&mut self, trail: &mut Trail) -> Result<u16, Why> {
        let run = self.run.clone();
        let data = crate::data::embedded().map_err(Why::Illegal)?;
        let opens = self.opens.take().expect("a run is played once");
        let mut session = opens(&run).map_err(Why::Illegal)?;
        let mut client = client(&data, run.size);
        let profile = data.profiles.for_size(run.size);
        let mut context = Context {
            size_class: profile.size_class,
            checks: profile.checks,
            audit: data.audit,
            size: run.size,
            safe_area: profile.test_safe_area(),
            at: 0,
        };
        let touch = profile.size_class == kit_base::data::profiles::SizeClass::Compact;
        let mut rng = Rng(run.seed ^ 0xA076_1D64_78BD_642F);
        let mut latest: Option<PlayerView> = None;
        let mut kept: Vec<KeptArrow> = Vec::new();
        let mut scripts_checked = 0;
        let mut close_settings: Option<u32> = None;
        let mut now = 0;
        let ended = 'run: {
            for tick in 0..MOST_TICKS {
                trail.tick = tick;
                if let Err(why) = give_inputs(
                    session.as_mut(),
                    &mut client,
                    &mut latest,
                    &mut trail.messages,
                ) {
                    break 'run Err(why);
                }
                if let Some(progress) = session.progress() {
                    trail.hash = progress.state;
                    if progress.stalls > 0 {
                        break 'run Err(Why::Stall);
                    }
                }
                if let Some(view) = latest
                    .as_ref()
                    .filter(|view| matches!(view.status, Status::Over { .. }))
                {
                    break 'run Ok(view.turn.number);
                }
                now += TICK;
                context.at = now;
                let waiting = client.waiting_for_reply();
                let frame = draw(&mut client, now);
                let mut faults = (self.check)(frame, &context);
                faults.extend(lines_hold(&kept, frame, &context));
                keep_arrows(frame, &mut kept);
                let targets = targets(frame);
                let shown = Tick {
                    number: tick,
                    frame,
                    pressable: &targets,
                    view: latest.as_ref(),
                    waiting,
                };
                let verdict = self
                    .verdicts
                    .iter_mut()
                    .find_map(|verdict| verdict.judge(&shown));
                faults.extend(finished_scripts(
                    client.history(),
                    &mut scripts_checked,
                    data.audit,
                ));
                if !faults.is_empty() {
                    break 'run Err(Why::Faults(faults));
                }
                if let Some(why) = verdict {
                    break 'run Err(Why::Verdict(why));
                }
                let action = if close_settings == Some(tick) {
                    close_settings = None;
                    Action::Key(KeyCode::Escape)
                } else {
                    choose(&mut rng, &targets)
                };
                if matches!(action, Action::Settings(_)) {
                    close_settings = Some(tick + SETTINGS_OPEN);
                }
                trail.actions.push(format!("{tick}: {action}"));
                deliver(&mut client, &action, touch);
                while let Some(command) = client.next_command() {
                    session.send(command);
                }
            }
            trail.tick = MOST_TICKS;
            Err(Why::Unfinished)
        };
        session.end();
        ended
    }
}

/// Hands the client every input the session queued, keeping the latest view in `latest`, or
/// stops at the first input that shows an illegal state.
fn give_inputs(
    session: &mut dyn Driven,
    client: &mut Client,
    latest: &mut Option<PlayerView>,
    messages: &mut Messages,
) -> Result<(), Why> {
    for input in session.take() {
        messages.keep(&input);
        if let Some(what) = illegal(&input) {
            return Err(Why::Illegal(what));
        }
        if let Input::Update(update) = &input {
            *latest = Some(update.view.clone());
        }
        let cards = matches!(input, Input::Cards(_));
        client.handle(input);
        if cards {
            fill_faces(client);
        }
    }
    Ok(())
}

/// The frame at `now`, drawn again after each delivery of the glyphs it asked for, as a host's
/// glyph worker would deliver them before the frame that asked is shown. Text whose glyphs
/// arrive can ask for more at another size, so this repeats a few times.
fn draw(client: &mut Client, now: u64) -> &Frame {
    client.frame(now);
    for _ in 0..4 {
        if !fill_glyphs(client) {
            break;
        }
        client.frame(now);
    }
    client.last_frame()
}

/// What a run has done so far, kept outside it so that a panic leaves it to report.
#[derive(Default)]
struct Trail {
    tick: u32,
    actions: Vec<String>,
    hash: u64,
    /// What the session sent, for the failure's recording.
    messages: Messages,
}

/// What a panic said, when it said it with a string.
fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic with no message".to_owned())
}

/// A client in a window of `size`, recording its scripts for the segment checks.
fn client(data: &std::sync::Arc<Data>, size: Size) -> Client {
    let mut client = Client::new(
        data.clone(),
        Config {
            elements: 4096,
            draws: 8192,
            name_bytes: 131_072,
        },
    );
    client.record();
    let profile = data.profiles.for_size(size);
    client.handle(Input::Device(DeviceInput::Surface {
        size,
        scale: SCALE,
        safe_area: profile.test_safe_area(),
    }));
    client.handle(Input::Device(DeviceInput::Assets(stub_client_icons(
        SCALE,
        &data.profiles,
    ))));
    client
}

/// What the session sent that it never should: a failure, a game whose thread stopped, or a
/// reply refusing a command for a reason a fast or repeated press cannot explain. A press can
/// arrive after its decision was answered, or name a prompt state that has moved on, so those
/// refusals are no fault.
fn illegal(input: &Input) -> Option<String> {
    let refused = |error: &SessionError| match error {
        SessionError::NotDeciding
        | SessionError::StaleDecision { .. }
        | SessionError::StalePrompt { .. }
        | SessionError::StaleSession { .. }
        | SessionError::NothingToUndo
        | SessionError::NoPassOn
        | SessionError::NotCancellable => None,
        error => Some(format!("a refused command: {error}")),
    };
    match input {
        Input::Failure(failure) => Some(format!("a failure: {failure:?}")),
        Input::GameStopped(session) => Some(format!("game {} stopped", session.0)),
        Input::Update(update) if matches!(update.view.status, Status::Stopped) => {
            Some("a game that stopped while the agent was deciding".to_owned())
        }
        Input::Reply(
            Reply::Click(Err(error))
            | Reply::DecisionAction {
                result: Err(error), ..
            }
            | Reply::Done(Err(error)),
        ) => refused(error),
        _ => None,
    }
}

/// Gives every glyph the client has asked for a made-up cell on the stub atlas page, as the
/// recording driver's stub atlas does (`kit_probe::driver::atlas`), so that text is drawn and
/// the "drawn" check judges only what no host could deliver.
/// Whether it gave any.
fn fill_glyphs(client: &mut Client) -> bool {
    let glyphs: Vec<GlyphCell> = client.wanted_glyphs().map(stub_glyph).collect();
    if glyphs.is_empty() {
        return false;
    }
    client.handle(Input::Device(DeviceInput::Assets(AssetReady::Glyphs {
        page: STUB_PAGE,
        glyphs,
    })));
    true
}

/// Gives the client every card face as ready, as a host whose asset workers had prepared them
/// all would, after the session sent new card records.
fn fill_faces(client: &mut Client) {
    let ready: Vec<AssetReady> = client.faces().all_ready().collect();
    for ready in ready {
        client.handle(Input::Device(DeviceInput::Assets(ready)));
    }
}

/// What the frame lists as pressable and a press reaches, in drawing order.
fn targets(frame: &Frame) -> Vec<Target> {
    pressable(frame)
        .filter_map(|index| {
            let element = &frame.resolved[index as usize];
            if element.state.has(StateBits::DISABLED)
                || NEVER_PRESSED.contains(&frame.name(element.name))
            {
                return None;
            }
            Some(Target {
                locator: locator_of(frame, index),
                role: element.role,
                primary: element.state.has(StateBits::PRIMARY),
                at: press_point(frame, index)?,
            })
        })
        .collect()
}

/// The segment checks (no jumps, rest equals placement, step times, crowding) on each script
/// that another has followed since the last call, so that each finished script is judged once.
fn finished_scripts(
    history: &[ScriptRecord],
    checked: &mut usize,
    audit: kit_base::data::Audit,
) -> Vec<Fault> {
    let finished = history.len().saturating_sub(1);
    if finished <= *checked {
        return Vec::new();
    }
    let found = segment_checks(&history[*checked..finished], audit);
    *checked = finished;
    found.iter().map(fault_of).collect()
}

/// A segment check's finding as a fault, naming the scene objects by slot.
fn fault_of(found: &Found) -> Fault {
    Fault {
        rule: found.rule,
        elements: Vec::new(),
        at: found.at,
        message: format!("object(s) in slot(s) {:?} {}", found.slots, found.message),
    }
}

/// One action from the seed. The orange button, when there is one, is pressed often enough
/// that games end; the rest share what is left.
fn choose(rng: &mut Rng, targets: &[Target]) -> Action {
    let primary: Vec<Target> = targets.iter().filter(|t| t.primary).cloned().collect();
    let cards: Vec<Target> = targets
        .iter()
        .filter(|t| t.role == Role::Card)
        .cloned()
        .collect();
    let settings: Vec<Target> = targets
        .iter()
        .filter(|t| t.role == Role::Button && is_settings(&t.locator))
        .cloned()
        .collect();
    let roll = rng.below(100);
    let chosen = match roll {
        0..40 => rng.pick(&primary).cloned().map(Action::Press),
        40..72 => rng.pick(targets).cloned().map(Action::Press),
        72..80 => rng
            .pick(&cards)
            .cloned()
            .zip(rng.pick(targets).cloned())
            .map(|(from, to)| Action::Drag(from, to)),
        80..88 => {
            let keys = [
                KeyCode::Space,
                KeyCode::Enter,
                KeyCode::Escape,
                KeyCode::Tab,
            ];
            Some(Action::Key(keys[rng.below(keys.len())]))
        }
        88..92 => rng.pick(targets).cloned().map(Action::PressTwice),
        92..94 => rng.pick(&settings).cloned().map(Action::Settings),
        _ => None,
    };
    chosen.unwrap_or(Action::Wait)
}

/// Whether a button's locator names the button that opens the settings sheet: the gear on the
/// desktop and the menu on the phone.
fn is_settings(locator: &str) -> bool {
    locator.starts_with("button \"Settings\"") || locator.starts_with("button \"Menu\"")
}

/// Hands the client the device inputs of `action`.
fn deliver(client: &mut Client, action: &Action, touch: bool) {
    let pointer = |phase, position| {
        Input::Device(DeviceInput::Pointer(Pointer {
            id: u8::from(touch),
            kind: if touch {
                PointerKind::Touch
            } else {
                PointerKind::Mouse
            },
            phase,
            position,
            button: Button::Primary,
            wheel: Vec2::ZERO,
            modifiers: Modifiers::default(),
        }))
    };
    let press = |client: &mut Client, at: Vec2| {
        if !touch {
            client.handle(pointer(PointerPhase::Move, at));
        }
        client.handle(pointer(PointerPhase::Down, at));
        client.handle(pointer(PointerPhase::Up, at));
    };
    match action {
        Action::Wait => {}
        Action::Press(target) | Action::Settings(target) => press(client, target.at),
        Action::PressTwice(target) => {
            press(client, target.at);
            press(client, target.at);
        }
        Action::Drag(from, to) => {
            if !touch {
                client.handle(pointer(PointerPhase::Move, from.at));
            }
            client.handle(pointer(PointerPhase::Down, from.at));
            client.handle(pointer(PointerPhase::Move, from.at.lerp(to.at, 0.5)));
            client.handle(pointer(PointerPhase::Move, to.at));
            client.handle(pointer(PointerPhase::Up, to.at));
        }
        Action::Key(code) => {
            for phase in [KeyPhase::Down, KeyPhase::Up] {
                client.handle(Input::Device(DeviceInput::Key(Key {
                    code: *code,
                    phase,
                    modifiers: Modifiers::default(),
                })));
            }
        }
    }
}

/// Plays `run` and prints its result: the command line's `--autoplay`.
///
/// # Errors
///
/// When the run fails, with what `Failure` prints.
pub fn command(run: &Run) -> Result<String, String> {
    match Autoplay::new(run.clone()).play() {
        Ok(finished) => Ok(format!(
            "autoplay seed {} ended on turn {} after {} ticks and {} actions; final hash {:016x}\n  repeat: {}",
            run.seed,
            finished.turn,
            finished.ticks,
            finished.actions.len(),
            finished.hash,
            run.command()
        )),
        Err(failure) => Err(failure.to_string()),
    }
}

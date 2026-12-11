//! The autoplayer: the real client, played against a `SyncSession` by seeded random input, with
//! every generic interface check run on every frame (docs/vellum-3d.md, "Interface checks").
//!
//! Each tick it hands the client what the session sent, draws the frame at a fixed step of the
//! clock, checks it, and then picks one action from the seed: a press on something the frame
//! lists as pressable (`kit_probe::agent::pressable`), a drag of a card onto something
//! pressable, a key, the same press twice in one tick, or opening the settings sheet and
//! closing it again later. The commands the client sends answer the human's decisions. The
//! session plays the AI's side on the calling thread at a fixed budget, so a run is a function
//! of its seed, start, seat and window.
//!
//! A run fails when the client or session panics, when a check finds a fault, when the session
//! reports an illegal state or a stall (a default budget of the engine that the game passed),
//! when the game is soft-locked (`SoftLock`) or another `Verdict` says so, or when the game has
//! not ended after `MOST_TICKS`. The failure names the seed, the tick, the start, the seat, the
//! window and the command that repeats the run, `vellum --autoplay`, and writes a recording of
//! the views the run reached, which the `just client` tools open (`recording`).
//!
//! A run made with `Autoplay::completing` hands one decision of the viewer's to a `Completer`
//! (`complete`), which finishes it through the UI with the simplest legal answer, and ends once
//! that decision has closed.
//!
//! A decision of the viewer's that outlasts `HAND_OVER_ACTIONS` actions of the random or
//! navigation policy goes to a `Completer` too, and fails the run if it is still open after
//! `COMPLETER_ACTIONS` completer actions (`soft_lock::Progress`).
//!
//! A run either deals a game of a deck (`Start::Deck`, `--deck`) or starts at a card spec
//! moment as `just client spec` starts it live (`Start::Scenario`, `--scenario
//! <card>/<scenario>`). A scenario run takes no random actions: it hands the viewer's first
//! decision there to a `Completer` and passes once that decision has closed and the next view
//! has arrived, so that every card's prompts are shown to be finishable through the UI.

mod actions;
mod complete;
mod driven;
mod host;
pub mod list;
mod nav;
mod pad;
mod recording;
mod soft_lock;
mod start;

pub use complete::{COMPLETER_ACTIONS, Completed, Completer, Hands};
pub use driven::{Driven, Opens};

pub use recording::{NAME as RECORDING_NAME, default_dir as default_recording_dir};
pub use soft_lock::{HAND_OVER_ACTIONS, SOFT_LOCK, SOFT_LOCK_TICKS, SoftLock};
pub use start::Start;

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use app_client::command::Reply;
use app_client::{Client, Input};
use game_play::play::record::ScriptRecord;
use game_probe::agent::steps::{Found, segment_checks};
use glam::Vec2;
use kit_base::data::Data;
use kit_frame::frame::{Frame, Role, StateBits};
use kit_probe::agent::checks::KeptArrow;
use kit_probe::agent::tree::locator_of;
use kit_probe::agent::{Context, Fault, press_point, pressable};
use kit_ui::input::{KeyCode, Size};
use vellum_protocol::SessionError;
use vellum_protocol::prompt::ClickReply;
use vellum_protocol::protocol::{PlayerView, Status};
use vellum_session::Seat;

use actions::is_settings;
use actions::{Action, Rng, choose, deliver};
use complete::{Handing, hand_over, keep_prompt};
use host::{client, draw, fill_faces};
use recording::Messages;
use soft_lock::Progress;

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
/// (conceding, quitting, a new game, leaving a table), "Choose for me", which has the AI answer
/// the decision the run is exercising, and the bug report, whose sheet waits on
/// a screenshot that only a host with a renderer takes. Each ends the run without exercising
/// the game, which is what the run is for.
const NEVER_PRESSED: [&str; 7] = [
    "Concede",
    "Choose for me",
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

/// How many ticks after pressing Undo before the autoplayer may press Undo again: ten seconds
/// of the client's clock, so Undo is exercised without letting repeated undos during
/// animations walk a run backwards until `MOST_TICKS`.
const UNDO_COOLDOWN: u32 = 600;

/// One run: what the seed, start, seat and window make a pure function of.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub seed: u64,
    pub start: Start,
    pub seat: Seat,
    pub size: Size,
}

impl Run {
    /// The command line that repeats this run.
    #[must_use]
    pub fn command(&self) -> String {
        format!(
            "vellum --autoplay {} {} --seat {} --window {}x{}",
            self.seed,
            self.start,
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
    /// Whether every script given to the table has played out, so prompts may open.
    pub settled: bool,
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
    /// Its index in the frame's `resolved` elements.
    pub index: u32,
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
    /// The game's position at the failure (`vellum_session::Progress::state`), or 0 before the
    /// game began.
    pub hash: u64,
    /// The recording of the views the run reached, or why it could not be written.
    pub recording: Result<PathBuf, String>,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Run {
            seed,
            start,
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
            "\n  {}, seat {}, window {}x{}",
            match start {
                Start::Deck { deck } => format!("deck {deck}"),
                Start::Scenario { card, scenario } => format!("scenario {card}/{scenario}"),
            },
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
    /// The game's position when it ended (`vellum_session::Progress::state`).
    pub hash: u64,
    pub ticks: u32,
    /// The turn the game ended on.
    pub turn: u16,
    /// The decision handed to a completer (`Autoplay::completing`), which ended the run.
    pub completed: Option<Completed>,
}

/// The autoplayer, set up for one run.
pub struct Autoplay {
    run: Run,
    check: Check,
    verdicts: Vec<Box<dyn Verdict>>,
    opens: Option<Opens>,
    recordings: PathBuf,
    navigating: bool,
    /// Whether the navigation plan is delivered as controller events (`padding`).
    padding: bool,
    /// The turn at which the run stops as played out, if it is capped.
    last_turn: Option<u16>,
    /// Picks the decision handed to a completer, if one is.
    hands: Option<Hands>,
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
            navigating: false,
            padding: false,
            last_turn: None,
            hands: None,
        }
        .completing_a_scenario()
    }

    /// A run that starts at a card spec moment (`Start::Scenario`) hands the viewer's first
    /// decision to a `Completer`, without reordering.
    fn completing_a_scenario(self) -> Self {
        match self.run.start {
            Start::Scenario { .. } => self.completing(Box::new(|_| Some(false))),
            Start::Deck { .. } => self,
        }
    }

    /// The same run, which hands the first decision of the viewer's that `hands` picks to a
    /// `Completer` and takes every action after that from it. The run ends once the decision
    /// has closed and the next view has arrived, with `Finished::completed`. It fails when the
    /// completer has no move left, or the decision is still open after `COMPLETER_ACTIONS` of
    /// its actions.
    #[must_use]
    pub fn completing(mut self, hands: Hands) -> Self {
        self.hands = Some(hands);
        self
    }

    /// The same run, ended as played once the game reaches `turn` (counted from 1) without
    /// being over, so that a test of the clock's worth of a whole game can cap it.
    #[must_use]
    pub fn until_turn(mut self, turn: u16) -> Self {
        self.last_turn = Some(turn);
        self
    }

    /// The same run played with navigation events only (`nav`), and the reachability check on
    /// every tick.
    #[must_use]
    pub fn navigating(mut self) -> Self {
        self.navigating = true;
        self
    }

    /// The same run played with controller events only: the navigation plan, each action
    /// delivered as the button the default bindings give it, with the controller connected at
    /// the start and disconnected and connected again in the middle of the game (`pad`).
    #[must_use]
    pub fn padding(mut self) -> Self {
        self.navigating = true;
        self.padding = true;
        self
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
    /// Whether the run starts at a card spec scenario rather than a deck's game.
    fn scenario(&self) -> bool {
        matches!(self.run.start, Start::Scenario { .. })
    }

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
                    completed: trail.completed,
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

    /// The turn the game ended on, or the cap `until_turn` set was reached on, as `view` shows.
    fn ended_on(&self, view: Option<&PlayerView>) -> Option<u16> {
        view.filter(|view| {
            matches!(view.status, Status::Over { .. })
                || self.last_turn.is_some_and(|last| view.turn.number >= last)
        })
        .map(|view| view.turn.number)
    }

    /// How the run stops at the start of a tick, if it does: with a stall, when the game has
    /// passed one of the engine's budgets, or with the turn the game ended on. It keeps the
    /// game's position in `trail`.
    fn stopped(
        &self,
        session: &dyn Driven,
        trail: &mut Trail,
        view: Option<&PlayerView>,
    ) -> Option<Result<u16, Why>> {
        if let Some(progress) = session.progress() {
            trail.hash = progress.state;
            if progress.stalls > 0 {
                return Some(Err(Why::Stall));
            }
        }
        self.ended_on(view).map(Ok)
    }

    /// Plays tick after tick, keeping `trail` up to date, and gives the turn the game ended on.
    /// The first reason any verdict gives for failing at this tick.
    fn judge(&mut self, shown: &Tick<'_>) -> Option<String> {
        (self.verdicts.iter_mut()).find_map(|verdict| verdict.judge(shown))
    }

    fn ticks(&mut self, trail: &mut Trail) -> Result<u16, Why> {
        let run = self.run.clone();
        let data = crate::data::embedded().map_err(Why::Illegal)?;
        let opens = self.opens.take().expect("a run is played once");
        let mut session = opens(&run).map_err(Why::Illegal)?;
        let mut client = client(&data, run.size);
        let profile = data.profiles.for_size(run.size);
        let mut context = run_context(&data, run.size);
        let touch = profile.size_class == kit_base::data::profiles::SizeClass::Compact;
        let mut rng = Rng(run.seed ^ 0xA076_1D64_78BD_642F);
        let mut latest: Option<PlayerView> = None;
        let mut kept: Vec<KeptArrow> = Vec::new();
        let mut scripts_checked = 0;
        let mut close_settings: Option<u32> = None;
        let mut undo_after: u32 = 0;
        let (mut navigator, mut pad) = (nav::Navigator::default(), pad::Pad::new(&data.input));
        let mut now = 0;
        let mut handing: Option<Handing> = None;
        let mut progress = Progress::default();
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
                if let Some(stopped) = self.stopped(session.as_ref(), trail, latest.as_ref()) {
                    break 'run stopped;
                }
                let waiting = client.waiting_for_reply();
                if let Some(done) =
                    hand_over(&mut handing, &mut self.hands, !waiting, latest.as_ref())
                {
                    trail.completed = Some(done);
                    break 'run Ok(latest.as_ref().map_or(0, |view| view.turn.number));
                }
                now += TICK;
                context.at = now;
                draw(&mut client, now);
                let frame = client.last_frame();
                let mut faults = self.frame_faults(&client, &context, &mut kept);
                let targets = targets(frame, tick >= undo_after);
                let shown = Tick {
                    number: tick,
                    frame,
                    pressable: &targets,
                    view: latest.as_ref(),
                    waiting,
                    settled: client.settled(),
                };
                let verdict = self.judge(&shown);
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
                let handed = match handing.as_mut() {
                    Some(handed) => Some(handed.act(&shown)),
                    // A scenario run takes only the completer's actions. The navigation and
                    // controller policies answer every decision themselves, and a run of them
                    // must take only their own events, so a decision they take many moves over
                    // is never handed to the completer.
                    None if self.navigating || self.scenario() => None,
                    None => progress.act(&shown, close_settings.is_some()).transpose(),
                };
                let action = match handed {
                    Some(Err(why)) => break 'run Err(Why::Verdict(why)),
                    Some(Ok(action)) => action,
                    None if self.scenario() => Action::Wait,
                    None => {
                        let action = next_action(
                            self.padding,
                            self.navigating,
                            tick,
                            &client,
                            &targets,
                            &mut pad,
                            &mut navigator,
                            &mut rng,
                            &mut close_settings,
                            &mut undo_after,
                        );
                        progress.took(&action);
                        action
                    }
                };
                trail.actions.push(format!("{tick}: {action}"));
                deliver(&mut client, &action, touch);
                send_commands(&mut client, session.as_mut());
            }
            trail.tick = MOST_TICKS;
            Err(Why::Unfinished)
        };
        session.end();
        ended
    }
}

/// Builds the frame-check `Context` for a run's window size.
fn run_context(data: &Data, size: Size) -> Context {
    let profile = data.profiles.for_size(size);
    Context {
        size_class: profile.size_class,
        checks: profile.checks,
        audit: data.audit,
        size,
        safe_area: profile.test_safe_area(),
        at: 0,
    }
}

/// Picks the next action for `tick` and updates the settings-close and undo cooldowns.
#[expect(clippy::too_many_arguments, reason = "local loop state of `ticks`")]
fn next_action(
    padding: bool,
    navigating: bool,
    tick: u32,
    client: &Client,
    targets: &[Target],
    pad: &mut pad::Pad,
    navigator: &mut nav::Navigator,
    rng: &mut Rng,
    close_settings: &mut Option<u32>,
    undo_after: &mut u32,
) -> Action {
    let action = if padding {
        pad.next(client)
    } else if navigating {
        Action::Nav(navigator.next(client))
    } else if *close_settings == Some(tick) {
        *close_settings = None;
        Action::Key(KeyCode::Escape)
    } else {
        choose(rng, targets)
    };
    if matches!(action, Action::Settings(_)) {
        *close_settings = Some(tick + SETTINGS_OPEN);
    }
    if action.presses_undo() {
        *undo_after = tick + UNDO_COOLDOWN;
    }
    action
}

/// Sends the session every command the client queued.
fn send_commands(client: &mut Client, session: &mut dyn Driven) {
    while let Some(command) = client.next_command() {
        session.send(command);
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
        match &input {
            Input::Update(update) => *latest = Some(update.view.clone()),
            Input::Reply(Reply::Click(Ok(ClickReply::Open { prompt }))) => {
                keep_prompt(latest.as_mut(), prompt);
            }
            _ => {}
        }
        let cards = matches!(input, Input::Cards(_));
        client.handle(input);
        if cards {
            fill_faces(client);
        }
    }
    Ok(())
}

/// What a run has done so far, kept outside it so that a panic leaves it to report.
#[derive(Default)]
struct Trail {
    tick: u32,
    actions: Vec<String>,
    hash: u64,
    /// What the session sent, for the failure's recording.
    messages: Messages,
    /// The decision a completer finished, which ended the run.
    completed: Option<Completed>,
}

/// What a panic said, when it said it with a string.
fn panic_message(panic: &(dyn std::any::Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a panic with no message".to_owned())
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
            | Reply::Done(Err(error))
            | Reply::Started(Err(error)),
        ) => refused(error),
        _ => None,
    }
}

/// What the frame lists as pressable and a press reaches, in drawing order.
fn targets(frame: &Frame, allow_undo: bool) -> Vec<Target> {
    pressable(frame)
        .filter_map(|index| {
            let element = &frame.resolved[index as usize];
            let name = frame.name(element.name);
            if element.state.has(StateBits::DISABLED)
                || NEVER_PRESSED.contains(&name)
                || (!allow_undo && name == "Undo")
            {
                return None;
            }
            Some(Target {
                locator: locator_of(frame, index),
                role: element.role,
                primary: element.state.has(StateBits::PRIMARY),
                at: press_point(frame, index)?,
                index,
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

/// Plays `run` and prints its result: the command line's `--autoplay`. With `reorder`, a
/// scenario's completer first drags an order's first item onto its last (`--reorder`).
///
/// # Errors
///
/// When the run fails, with what `Failure` prints.
pub fn command(run: &Run, reorder: bool) -> Result<String, String> {
    let mut autoplay = Autoplay::new(run.clone());
    if reorder {
        autoplay = autoplay.completing(Box::new(|_| Some(true)));
    }
    let repeat = if reorder {
        format!("{} --reorder", run.command())
    } else {
        run.command()
    };
    match autoplay.play() {
        Ok(finished) => {
            let ended = match &finished.completed {
                Some(done) => format!(
                    "finished {} with {} completer actions on turn {}",
                    done.decision, done.actions, finished.turn
                ),
                None => format!("ended on turn {}", finished.turn),
            };
            Ok(format!(
                "autoplay seed {} {ended} after {} ticks and {} actions; final hash {:016x}\n  repeat: {}",
                run.seed,
                finished.ticks,
                finished.actions.len(),
                finished.hash,
                repeat
            ))
        }
        Err(failure) => Err(failure.to_string()),
    }
}

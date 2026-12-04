//! The autoplayer: a whole game played through the real client with seeded random input, and
//! every generic interface check run on every frame.
//!
//! A run owns a `Client`, a clock it advances by `STEP` each tick, and a `SyncSession`, which
//! plays the game on the calling thread. On each tick it lists what the last frame let a player
//! press (`kit_probe::agent::pressable`, the list the reachability check judges), picks one
//! action from its seed (`Act`), gives the client that action's inputs, draws the next frame
//! and checks it. It never sends the session a concession, so that every game is played to
//! its end. A run is a function of its `Setup`: the same seed gives the same actions and
//! the same game.
//!
//! A run fails when a check finds a fault, when the client or the session panics, when the
//! session answers a command with an error or stops the game, when the game passes one of the engine's default budgets (a stall, which a
//! player's game reports but plays on through), when a `Verdict` says so, or when the game has
//! not ended after `MOST_TICKS` ticks. The failure names the seed, the tick and the command that
//! repeats the run (`Setup::command`).

use std::any::Any;
use std::fmt;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;

use app_client::command::{Reply, SessionCommand};
use app_client::driver::stub_client_icons;
use app_client::{Client, Config, Input};
use beryl_protocol::SessionError;
use beryl_protocol::protocol::{PlayerView, Status};
use beryl_session::Seat;
use game_probe::agent::steps::no_jumps;
use kit_base::data::Data;
use kit_base::data::profiles::SizeClass;
use kit_frame::frame::{Frame, Role, StateBits};
use kit_probe::agent::checks::{KeptArrow, arrows_held, keep_arrows, lines_hold};
use kit_probe::agent::{Context, Fault, Pressable, Subject, pressable};
use kit_probe::driver::atlas::{STUB_PAGE, stub_glyph};
use kit_ui::input::{
    AssetReady, Button, GlyphCell, Input as DeviceInput, Key, KeyCode, KeyPhase, Modifiers,
    Pointer, PointerKind, PointerPhase, Size,
};

use crate::session::Session;
use crate::sync::SyncSession;

/// The most ticks one run may take before it fails as a game that never ends.
pub const MOST_TICKS: u32 = 20_000;

/// How far the clock moves each tick: one frame at 60 frames a second, in nanoseconds.
pub const STEP: u64 = 16_666_667;

/// The agent across the table. Every agent of a `SyncSession` searches at its small budget
/// (`crate::sync::BUDGET`), and the greedy agent searches least, so that a game plays fast.
pub const OPPONENT: &str = "greedy";

/// The windows the regression runs use: the desktop's and the phone's usual windows.
pub const WINDOWS: [Size; 2] = [
    Size {
        width: 1440.0,
        height: 900.0,
    },
    Size {
        width: 393.0,
        height: 759.0,
    },
];

/// Physical pixels to a logical point, as on a Retina display.
const SCALE: f32 = 2.0;

/// The keys a run presses: those that confirm, pass, cancel and move the focus.
const KEYS: [KeyCode; 4] = [
    KeyCode::Space,
    KeyCode::Enter,
    KeyCode::Escape,
    KeyCode::Tab,
];

/// The names of the button that opens the settings sheet: the desktop's gear and the phone's
/// menu.
const SETTINGS: [&str; 2] = ["Settings", "Menu"];

/// The ticks a run leaves the settings sheet open before it presses Escape to close it.
const SETTINGS_OPEN: u32 = 40;

/// The most times one tick's frame is drawn while the client still asks for glyphs or faces.
const MOST_DRAWS: u32 = 16;

/// The pointer moves between the start and the end of a drag.
const DRAG_MOVES: u16 = 8;

/// What a run plays: the game, the human's seat and the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Setup {
    /// The seed of both the game and the run's choice of actions.
    pub seed: u64,
    /// The deck's key (`beryl_protocol::DECKS`).
    pub deck: String,
    /// The seat whose decisions the client answers.
    pub seat: Seat,
    /// The window, in logical points.
    pub size: Size,
}

impl Setup {
    /// The command that plays this run again and prints how it ended.
    #[must_use]
    pub fn command(&self) -> String {
        format!(
            "just client app --autoplay {} --deck {} --seat {} --size {}x{}",
            self.seed,
            self.deck,
            self.seat.index(),
            self.size.width,
            self.size.height
        )
    }
}

/// One action a run took on one tick, with the points of the window it pressed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// Nothing: the clock runs on, so that what is playing out plays.
    Wait,
    /// A press and release at a point.
    Press([f32; 2]),
    /// Two presses and releases at the same point on the same tick.
    Twice([f32; 2]),
    /// A press on a card, a drag in even steps to a point and a release there.
    Drag([f32; 2], [f32; 2]),
    /// A key pressed and released.
    Key(KeyCode),
    /// A press on the button that opens the settings sheet, which is closed with Escape
    /// `SETTINGS_OPEN` ticks later.
    Settings([f32; 2]),
}

/// How a run that did not fail ended.
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    /// Every action taken, one a tick.
    pub actions: Vec<Act>,
    /// A hash of the game's last view and the engine's last position, which two runs of the
    /// same setup share.
    pub hash: u64,
    /// The turn the game ended on.
    pub turn: u16,
    /// How the game ended, as the last view's status says it.
    pub outcome: String,
}

/// Why a run failed, and when.
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub setup: Setup,
    /// The tick it failed on, counted from 0.
    pub tick: u32,
    pub kind: FailureKind,
    pub reason: String,
    /// Every action taken, one a tick, up to and including the tick it failed on.
    pub actions: Vec<Act>,
}

/// What failed a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// A check found a fault in a frame or a script.
    Check,
    /// The session refused a command, stopped the game or could not start it.
    Session,
    /// The game passed one of the engine's default budgets.
    Stall,
    /// The `Verdict` failed it.
    Verdict,
    /// The game had not ended after `MOST_TICKS` ticks.
    Ticks,
    /// The client or the session panicked.
    Panic,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The checks only read frames, so a run without them takes the same actions and meets
        // the same panic, refusal or stall, which a fault on an earlier frame cannot then hide.
        let command = match self.kind {
            FailureKind::Check => self.setup.command(),
            _ => format!("{} --checks none", self.setup.command()),
        };
        write!(
            f,
            "autoplay of seed {} ({}, seat {}, {}x{}) failed at tick {}: {}\nrepeat with: {}",
            self.setup.seed,
            self.setup.deck,
            self.setup.seat.index(),
            self.setup.size.width,
            self.setup.size.height,
            self.tick,
            self.reason,
            command
        )
    }
}

/// What a `Verdict` sees after each tick's checks.
pub struct Seen<'a> {
    /// The tick, counted from 0.
    pub tick: u32,
    /// The frame drawn on this tick.
    pub frame: &'a Frame,
    /// What the frame lets a player press.
    pub pressable: &'a [Pressable],
    /// The status of the latest view the session sent, if one has come.
    pub status: Option<&'a Status>,
}

/// A judgement a run makes after the checks on each tick, such as a rule that fails a run in
/// which nothing can be pressed and no decision is pending.
pub trait Verdict {
    /// Why the run fails on this tick, or `None` for it to go on.
    fn judge(&mut self, seen: &Seen<'_>) -> Option<String>;
}

/// The verdict of a run that judges nothing beyond the checks.
pub struct NoVerdict;

impl Verdict for NoVerdict {
    fn judge(&mut self, _: &Seen<'_>) -> Option<String> {
        None
    }
}

/// A check run on each frame.
pub type Check = fn(&Frame, &Context) -> Vec<Fault>;

/// The checks a run makes.
#[derive(Clone, Copy)]
pub struct Checks {
    /// Run on every frame, with "lines hold".
    pub frame: Check,
    /// Whether "no jumps" runs on every script the client was given.
    pub motion: bool,
}

impl Checks {
    /// Every generic interface check.
    pub const ALL: Self = Self {
        frame: game_probe::agent::check,
        motion: true,
    };

    /// None: a run that fails only when the client or the session does.
    pub const NONE: Self = Self {
        frame: |_, _| Vec::new(),
        motion: false,
    };
}

/// The tuning embedded in the app, with touch profiles chosen for their test windows, as the
/// interface tests choose them.
///
/// # Errors
///
/// When the embedded tuning does not parse.
pub fn embedded_data() -> Result<Arc<Data>, String> {
    let mut data = Data::clone(crate::data::embedded()?.as_ref());
    data.profiles = data
        .profiles
        .with_touch(kit_base::data::profiles::Touch::TestWindows);
    Ok(Arc::new(data))
}

/// Plays `setup` with every generic interface check and no verdict.
///
/// # Errors
///
/// When the run fails, saying why and when.
pub fn play(setup: &Setup, data: Arc<Data>) -> Result<Played, Failure> {
    run(setup, data, Checks::ALL, &mut NoVerdict)
}

/// Plays `setup`, making `checks` and then judging each tick with `verdict`.
///
/// # Errors
///
/// When the run fails, saying why and when.
pub fn run(
    setup: &Setup,
    data: Arc<Data>,
    checks: Checks,
    verdict: &mut dyn Verdict,
) -> Result<Played, Failure> {
    let fail = |tick: u32, (kind, reason): (FailureKind, String), actions: Vec<Act>| Failure {
        setup: setup.clone(),
        tick,
        kind,
        reason,
        actions,
    };
    let mut start = match beryl_session::start_game(&setup.deck, OPPONENT, setup.seed) {
        Ok(start) => start,
        Err(error) => {
            return Err(fail(
                0,
                (FailureKind::Session, error.to_string()),
                Vec::new(),
            ));
        }
    };
    start.human = setup.seat;
    let mut session = SyncSession::start(start);
    let mut player = Player::new(setup, data);
    for tick in 0..MOST_TICKS {
        // A panic ends the run, so neither the player nor the session is used after one.
        let result = panic::catch_unwind(AssertUnwindSafe(|| {
            player.tick(tick, &mut session, checks, verdict)
        }))
        .unwrap_or_else(|payload| Err((FailureKind::Panic, panicked(payload.as_ref()))));
        match result {
            Ok(None) => {}
            Ok(Some(ended)) => {
                session.end();
                return Ok(ended);
            }
            Err(why) => {
                // A session that panicked may hold its game half played, so it is dropped
                // without ending the game.
                if why.0 != FailureKind::Panic {
                    session.end();
                }
                return Err(fail(tick, why, player.actions));
            }
        }
    }
    session.end();
    let turn = player.latest.as_ref().map(|view| view.turn.number);
    let reason =
        format!("the game had not ended after {MOST_TICKS} ticks; it stands at turn {turn:?}");
    Err(fail(
        MOST_TICKS,
        (FailureKind::Ticks, reason),
        player.actions,
    ))
}

/// Why a tick failed a run.
type Why = (FailureKind, String);

/// The message of a panic, from its payload.
fn panicked(payload: &(dyn Any + Send)) -> String {
    let message = (payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned()))
    .or_else(|| payload.downcast_ref::<String>().cloned())
    .unwrap_or_else(|| "a panic with no message".to_owned());
    format!("panicked: {message}")
}

/// A run's client, clock and what it has seen.
struct Player {
    client: Client,
    size: Size,
    touch: bool,
    now: u64,
    random: Random,
    latest: Option<PlayerView>,
    /// The engine's position when the session last reported one, which it stops reporting
    /// once the game has ended.
    state: u64,
    /// What the last frame let a player press, and which of those is the primary button and
    /// which opens the settings sheet.
    pressable: Vec<Pressable>,
    primary: Option<[f32; 2]>,
    settings: Option<[f32; 2]>,
    /// The tick on which to close the settings sheet a run opened.
    closing: Option<u32>,
    actions: Vec<Act>,
    kept: Vec<KeptArrow>,
    /// The scripts of the client's history whose motion has been checked.
    scripts: usize,
    /// The face list the stub faces were given for, and how many of its faces were given.
    faces: ((bool, u64), usize),
}

impl Player {
    fn new(setup: &Setup, data: Arc<Data>) -> Self {
        let touch = data.profiles.for_size(setup.size).size_class == SizeClass::Compact;
        let safe_area = data.profiles.for_size(setup.size).test_safe_area();
        let mut client = Client::new(
            data,
            Config {
                elements: 2048,
                draws: 4096,
                name_bytes: 65_536,
            },
        );
        client.set_tabletop_seed(setup.seed);
        client.record();
        client.handle(Input::Device(DeviceInput::Surface {
            size: setup.size,
            scale: SCALE,
            safe_area,
        }));
        let icons = stub_client_icons(SCALE, &client.data().profiles);
        client.handle(Input::Device(DeviceInput::Assets(icons)));
        Self {
            client,
            size: setup.size,
            touch,
            now: 0,
            random: Random(setup.seed),
            latest: None,
            state: 0,
            pressable: Vec::new(),
            primary: None,
            settings: None,
            closing: None,
            actions: Vec::new(),
            kept: Vec::new(),
            scripts: 0,
            faces: ((false, 0), 0),
        }
    }

    /// Plays one tick: gives the client what the session sent, acts, draws and checks the next
    /// frame and sends the session the client's commands. The game's end once it is over.
    fn tick(
        &mut self,
        tick: u32,
        session: &mut SyncSession,
        checks: Checks,
        verdict: &mut dyn Verdict,
    ) -> Result<Option<Played>, Why> {
        for input in session.take() {
            match &input {
                Input::Update(update) => self.latest = Some(update.view.clone()),
                Input::Reply(Reply::Done(Err(error)) | Reply::Click(Err(error)))
                    if !raced(error) =>
                {
                    let reason = format!("the session refused a command: {error}");
                    return Err((FailureKind::Session, reason));
                }
                _ => {}
            }
            self.client.handle(input);
        }
        if let Some(progress) = session.progress() {
            self.state = progress.state;
            if let Some(stall) = progress.stall {
                let reason = format!(
                    "the game passed the engine's budget {:?} on turn {}",
                    stall.reason, stall.turn
                );
                return Err((FailureKind::Stall, reason));
            }
        }
        match self.latest.as_ref().map(|view| &view.status) {
            Some(Status::Over { .. }) => {
                if checks.motion {
                    self.check_motion(true)?;
                }
                return Ok(Some(self.played()));
            }
            Some(Status::Stopped) => {
                return Err((
                    FailureKind::Session,
                    "the session stopped the game".to_owned(),
                ));
            }
            _ => {}
        }
        let act = self.choose(tick);
        self.actions.push(act);
        self.act(act);
        self.now += STEP;
        // Text laid out while a frame is drawn asks for its glyphs then, and a host delivers
        // them before the frame is shown. A frame drawn with new glyphs can lay out text that
        // asks for more, so the frame is drawn again until two draws in a row ask for nothing.
        let mut quiet = 0;
        for _ in 0..MOST_DRAWS {
            self.client.frame(self.now);
            if self.stub_assets() {
                quiet = 0;
            } else {
                quiet += 1;
                if quiet == 2 {
                    break;
                }
            }
        }
        let context = self.context();
        let frame = self.client.frame(self.now);
        let mut faults = (checks.frame)(frame, &context);
        if arrows_held(&self.kept, frame) > 0 {
            faults.extend(lines_hold(&self.kept, frame, &context));
        }
        keep_arrows(frame, &mut self.kept);
        if !faults.is_empty() {
            return Err((FailureKind::Check, describe(&faults)));
        }
        self.pressable = pressable(frame);
        self.primary = None;
        self.settings = None;
        for target in &self.pressable {
            let element = &frame.resolved[target.index as usize];
            let at = target.at.to_array();
            if element.state.has(StateBits::PRIMARY) && !element.state.has(StateBits::DISABLED) {
                self.primary = Some(at);
            }
            if element.role == Role::Button && SETTINGS.contains(&frame.name(element.name)) {
                self.settings = Some(at);
            }
        }
        let seen = Seen {
            tick,
            frame,
            pressable: &self.pressable,
            status: self.latest.as_ref().map(|view| &view.status),
        };
        if let Some(reason) = verdict.judge(&seen) {
            return Err((FailureKind::Verdict, reason));
        }
        if checks.motion {
            self.check_motion(false)?;
        }
        while let Some(command) = self.client.next_command() {
            // A concession ends the game before it has been played, so the session never gets
            // one, and the client is answered as the session answers it.
            if let SessionCommand::Concede(_) = command {
                self.client.handle(Input::Reply(Reply::Done(Ok(()))));
            } else {
                session.send(command);
            }
        }
        Ok(None)
    }

    /// The action for this tick, from the run's seed and what the last frame showed. The
    /// primary button is pressed most often, so that the game moves on and ends.
    fn choose(&mut self, tick: u32) -> Act {
        if self.closing == Some(tick) {
            self.closing = None;
            return Act::Key(KeyCode::Escape);
        }
        let roll = self.random.below(100);
        let any = |random: &mut Random, targets: &[Pressable]| {
            (!targets.is_empty()).then(|| targets[random.below(targets.len())].at.to_array())
        };
        let chosen = match roll {
            0..40 => self.primary.map(Act::Press),
            40..60 => any(&mut self.random, &self.pressable).map(Act::Press),
            60..65 => any(&mut self.random, &self.pressable).map(Act::Twice),
            65..70 => {
                let cards: Vec<Pressable> = (self.pressable.iter())
                    .filter(|target| target.role == Role::Card)
                    .copied()
                    .collect();
                let from = any(&mut self.random, &cards);
                let to = any(&mut self.random, &self.pressable);
                from.zip(to).map(|(from, to)| Act::Drag(from, to))
            }
            70..75 => Some(Act::Key(KEYS[self.random.below(KEYS.len())])),
            75..77 if self.closing.is_none() => self.settings.map(|at| {
                self.closing = Some(tick + SETTINGS_OPEN);
                Act::Settings(at)
            }),
            _ => None,
        };
        chosen.unwrap_or(Act::Wait)
    }

    /// Gives the client the inputs of `act`.
    fn act(&mut self, act: Act) {
        match act {
            Act::Wait => {}
            Act::Press(at) | Act::Settings(at) => self.press(at),
            Act::Twice(at) => {
                self.press(at);
                self.press(at);
            }
            Act::Drag(from, to) => {
                self.pointer(PointerPhase::Down, from);
                let (from, to) = (glam::Vec2::from(from), glam::Vec2::from(to));
                for step in 1..=DRAG_MOVES {
                    let along = f32::from(step) / f32::from(DRAG_MOVES);
                    self.pointer(PointerPhase::Move, from.lerp(to, along).to_array());
                }
                self.pointer(PointerPhase::Up, to.to_array());
            }
            Act::Key(code) => {
                for phase in [KeyPhase::Down, KeyPhase::Up] {
                    self.client.handle(Input::Device(DeviceInput::Key(Key {
                        code,
                        phase,
                        modifiers: Modifiers::default(),
                    })));
                }
            }
        }
    }

    fn press(&mut self, at: [f32; 2]) {
        self.pointer(PointerPhase::Down, at);
        self.pointer(PointerPhase::Up, at);
    }

    fn pointer(&mut self, phase: PointerPhase, at: [f32; 2]) {
        self.client
            .handle(Input::Device(DeviceInput::Pointer(Pointer {
                id: 1,
                kind: if self.touch {
                    PointerKind::Touch
                } else {
                    PointerKind::Mouse
                },
                phase,
                position: glam::Vec2::from(at),
                button: Button::Primary,
                wheel: glam::Vec2::ZERO,
                modifiers: Modifiers::default(),
            })));
    }

    /// Gives the client a made-up atlas cell for every glyph it asked for and a ready layer for
    /// every card face it lists, as the interface tools' stub atlas does (`app_client::driver`),
    /// so that frames are built as a host that draws would have them built. Whether it gave
    /// anything.
    fn stub_assets(&mut self) -> bool {
        let generation = self.client.face_generation();
        if generation != self.faces.0 {
            self.faces = (generation, 0);
        }
        let ready: Vec<AssetReady> = self.client.faces().all_ready().skip(self.faces.1).collect();
        self.faces.1 += ready.len();
        let gave = !ready.is_empty();
        for ready in ready {
            self.client
                .handle(Input::Device(DeviceInput::Assets(ready)));
        }
        let glyphs: Vec<GlyphCell> = self.client.wanted_glyphs().map(stub_glyph).collect();
        if !glyphs.is_empty() {
            self.client
                .handle(Input::Device(DeviceInput::Assets(AssetReady::Glyphs {
                    page: STUB_PAGE,
                    glyphs,
                })));
            return true;
        }
        gave
    }

    fn context(&self) -> Context {
        let data = self.client.data();
        let profile = data.profiles.for_size(self.size);
        Context {
            size_class: profile.size_class,
            audit: data.audit,
            checks: profile.checks,
            size: self.size,
            safe_area: profile.test_safe_area(),
            at: self.now,
        }
    }

    /// Runs "no jumps" on each script the client was given that a later one followed, whose
    /// record is then whole, or on every script left once the game is over (`all`).
    fn check_motion(&mut self, all: bool) -> Result<(), Why> {
        let history = self.client.history();
        let whole = if all {
            history.len()
        } else {
            history.len().saturating_sub(1)
        };
        let mut faults = Vec::new();
        for script in history.iter().take(whole).skip(self.scripts) {
            faults.extend(no_jumps(script).into_iter().map(|found| Fault {
                rule: found.rule,
                elements: Vec::new(),
                at: found.at,
                message: format!("the card in slot {:?} {}", found.slots, found.message),
            }));
        }
        self.scripts = self.scripts.max(whole);
        if faults.is_empty() {
            Ok(())
        } else {
            Err((FailureKind::Check, describe(&faults)))
        }
    }

    fn played(&self) -> Played {
        let view = self
            .latest
            .as_ref()
            .map(|view| serde_json::to_string(view).expect("a view serializes to JSON"));
        let mut hash = Fnv::default();
        hash.write(view.unwrap_or_default().as_bytes());
        hash.write(&self.state.to_le_bytes());
        Played {
            actions: self.actions.clone(),
            hash: hash.0,
            turn: self.latest.as_ref().map_or(0, |view| view.turn.number),
            outcome: match self.latest.as_ref().map(|view| &view.status) {
                Some(Status::Over { outcome }) => format!("{outcome:?}"),
                _ => String::new(),
            },
        }
    }
}

/// Whether the session refused a command because another answered the decision first: what a
/// player who presses twice before the game moves on gets in the app, where the session runs on
/// a thread of its own, and which the session's guards turn away by design. Every other
/// refusal is a command the client should not have sent.
fn raced(error: &SessionError) -> bool {
    matches!(
        error,
        SessionError::StaleDecision { .. }
            | SessionError::NotDeciding
            | SessionError::StalePrompt { .. }
    )
}

/// The faults a check found, one a line, with the elements each concerns.
fn describe(faults: &[Fault]) -> String {
    let lines: Vec<String> = faults
        .iter()
        .map(|fault| {
            let elements: Vec<String> = fault.elements.iter().map(Subject::describe).collect();
            let rule = format!("{:?}", fault.rule);
            if elements.is_empty() {
                format!("{rule}: {}", fault.message)
            } else {
                format!("{rule}: {} ({})", fault.message, elements.join(", "))
            }
        })
        .collect();
    format!("the interface checks found:\n  {}", lines.join("\n  "))
}

/// The run's random numbers: `SplitMix64`, which needs no dependency and gives the same numbers
/// on every platform.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number from 0 to `bound` less one. The slight bias of a remainder does not matter to
    /// a choice of input.
    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

/// The 64-bit FNV-1a hash, which is the same on every platform and in every build.
struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Self(0xCBF2_9CE4_8422_2325)
    }
}

impl Fnv {
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01B3);
        }
    }
}

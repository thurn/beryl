//! The desktop host on winit 0.30 (docs/beryl-3d.md, "Hosts"): it opens the window and its
//! surface, turns winit's events into `Input`s, draws on the display's ticks and carries out the
//! client's `Request`s. On macOS a display link supplies the ticks; elsewhere winit's redraw
//! requests do.

use kit_ui::input::Input as DeviceInput;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use app_client::Client;
use app_client::Input;
use app_client::command::Request;
use beryl_render::Renderer;
use kit_ui::input::Lifecycle;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

use crate::assets::{Assets, Scans};
use crate::clipboard::Clipboard;
use crate::display::{Display, DisplayWatch};
use crate::events::Translator;
use crate::focus::Focus;
use crate::frames::{Chosen, Feed, FrameLoop, Opened, Opening, Sleep, Ticks};
use crate::gamepad::Gamepad;
use crate::inbox::Inbox;
use crate::timing::{DisplayTick, FrameTiming, Outcome, Timing, elapsed};
use crate::winit_screen::Screen;

mod platform;
mod request;
mod saved_mode;
mod windowed;

use platform::{event_stamp, is_fullscreen, sample_pointer, set_fullscreen};
use request::carry_out;

/// What the window is (decision C15: the faster choice is the default).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMode {
    /// A window that opens behind the other windows and never takes focus or keyboard input,
    /// for runs an agent starts while a person works.
    Background,
    /// An ordinary window.
    Foreground,
    /// The whole display. A key leaves and re-enters it (`is_fullscreen_key`). On macOS it is
    /// a borderless window over the whole display that the window server composes as usual
    /// (`set_fullscreen`), not a fullscreen Space.
    Fullscreen,
}

/// How the desktop host opens its window.
#[derive(Clone, Debug)]
pub struct Options {
    pub mode: WindowMode,
    /// Whether the window follows the saved Full Screen setting while it runs: set for a
    /// person's run that has the player's saved settings, never for an agent's, a replay's or a
    /// background window.
    pub follow_saved_mode: bool,
    pub title: String,
    /// The window's size in logical points when it is not fullscreen.
    pub size: (f64, f64),
    /// The saved windowed size in logical points, which the window opens in when it follows the
    /// saved settings (`follow_saved_mode`), cut down to the display.
    pub saved_size: (u32, u32),
    /// Where the client's clock stops, in nanoseconds since it started.
    pub pause_at: Option<u64>,
    /// How long the host runs before it ends by itself, if it does.
    pub end_after: Option<Duration>,
    /// How long each finished frame is held back before it is shown, to imitate a slow GPU
    /// (`--slow-gpu`). Zero shows it at once.
    pub slow_gpu: Duration,
    /// The rate the display link is asked for from the start, which the host then never steps
    /// (`--fixed-hz`), to measure late frames at one rate. `None` paces by `crate::rate`.
    pub fixed_hz: Option<f32>,
    /// Where card images the cache lacks download from (`--images`): Scryfall in a shipped build.
    pub images: crate::ImageOrigin,
}

/// What other threads and the display link send the event loop.
#[derive(Debug)]
pub enum UserEvent {
    /// The display link fired: the display is ready for a frame.
    #[cfg(target_os = "macos")]
    Tick(DisplayTick),
    /// The system's reduce-motion accessibility preference changed.
    #[cfg(target_os = "macos")]
    ReduceMotion(bool),
    /// Inputs are waiting in the inbox.
    Inbox,
}

/// The desktop host before it runs.
pub struct WinitHost {
    event_loop: EventLoop<UserEvent>,
    options: Options,
    sender: Sender<Input>,
    receiver: Receiver<Input>,
    #[cfg(feature = "drive")]
    drive: Option<crate::drive::Drive>,
}

impl WinitHost {
    pub fn new(options: Options) -> Result<Self, String> {
        let mut builder = EventLoop::<UserEvent>::with_user_event();
        #[cfg(target_os = "macos")]
        if options.mode == WindowMode::Background {
            use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
            // An accessory app has no Dock icon and is never made the active app, so its
            // window stays behind the active app's windows and never gets the keyboard.
            builder
                .with_activation_policy(ActivationPolicy::Accessory)
                .with_activate_ignoring_other_apps(false);
        }
        let event_loop = builder
            .build()
            .map_err(|error| format!("no event loop: {error}"))?;
        let (sender, receiver) = channel();
        Ok(Self {
            event_loop,
            options,
            sender,
            receiver,
            #[cfg(feature = "drive")]
            drive: None,
        })
    }

    /// The same host playing `drive` on the display's clock, ending the run after its last
    /// action.
    #[cfg(feature = "drive")]
    #[must_use]
    pub fn driven(mut self, drive: Option<crate::drive::Drive>) -> Self {
        self.drive = drive;
        self
    }

    /// A handle other threads use to send inputs.
    pub fn inbox(&self) -> Inbox {
        let proxy = self.event_loop.create_proxy();
        Inbox::new(self.sender.clone(), move || {
            proxy.send_event(UserEvent::Inbox).is_ok()
        })
    }

    /// Runs `client` in the window until it is closed, `Options::end_after` has passed or the
    /// drive script or the feed has ended (`FrameLoop::at_end`), with `feed` added to its frame loop. `setup` prepares the renderer (its card faces, say)
    /// before the first frame, and chooses the tier the client starts in.
    pub fn run(
        self,
        client: Client,
        feed: Box<dyn Feed>,
        setup: impl FnOnce(&mut Renderer, Opening) -> Chosen,
    ) -> Result<(), String> {
        let wake = self.inbox();
        let mut app = App {
            wake,
            options: self.options,
            #[cfg(target_os = "macos")]
            proxy: self.event_loop.create_proxy(),
            inbox: self.receiver,
            client: Some((client, feed)),
            #[cfg(feature = "drive")]
            drive: self.drive,
            setup: Some(setup),
            running: None,
            started: Instant::now(),
            error: None,
        };
        self.event_loop
            .run_app(&mut app)
            .map_err(|error| format!("the event loop failed: {error}"))?;
        app.error.map_or(Ok(()), Err)
    }
}

/// Whether a key press leaves or re-enters fullscreen: F11, or ⌃⌘F on macOS. The client never
/// sees it.
pub fn is_fullscreen_key(key: PhysicalKey, control: bool, command: bool) -> bool {
    match key {
        PhysicalKey::Code(KeyCode::F11) => true,
        PhysicalKey::Code(KeyCode::KeyF) => cfg!(target_os = "macos") && control && command,
        _ => false,
    }
}

struct App<S> {
    options: Options,
    /// Wakes the event loop when an asset worker finishes a delivery.
    wake: Inbox,
    /// Where the display link sends its ticks.
    #[cfg(target_os = "macos")]
    proxy: winit::event_loop::EventLoopProxy<UserEvent>,
    inbox: Receiver<Input>,
    /// The client and the app's feed until the window opens, when they move into `running`.
    client: Option<(Client, Box<dyn Feed>)>,
    /// The drive script until the window opens, when it moves into the frame loop.
    #[cfg(feature = "drive")]
    drive: Option<crate::drive::Drive>,
    setup: Option<S>,
    running: Option<Running>,
    /// The client's time 0.
    started: Instant,
    error: Option<String>,
}

/// The window `App::open` created, with the opening size when it follows the saved settings.
struct CreatedWindow {
    window: Arc<Window>,
    followed_opening: Option<(f64, f64)>,
}

/// The host once its window is open.
struct Running {
    window: Arc<Window>,
    frames: FrameLoop<Pacer>,
    screen: Screen,
    translator: Translator,
    /// The display the window is on, followed unless the run asked for a fixed rate.
    display: Option<DisplayWatch>,
    clipboard: Clipboard,
    focus: Focus,
    gamepad: Option<Gamepad>,
    /// The mode the window was last put in, when it follows the saved setting
    /// (`Options::follow_saved_mode`).
    applied_mode: Option<app_client::settings::WindowMode>,
    /// The window's size, and a size the player is dragging it to, when it follows the saved
    /// windowed size (same condition as `applied_mode`).
    sizing: Option<windowed::Sizing>,
    /// Observes OS reduce-motion changes while the window is open.
    #[cfg(target_os = "macos")]
    _motion_observer: crate::motion::MotionObserver,
}

impl Running {
    fn focus_changed(&mut self, focused: bool) {
        // winit handles the Windows setting-change broadcast without exposing it.
        #[cfg(target_os = "windows")]
        if focused {
            crate::motion::send_system_motion(&mut self.frames, &crate::motion::SystemMotion);
        }
        if let Some(gamepad) = &self.gamepad {
            gamepad.set_focused(focused);
        }
        for release in self.focus.set_focused(focused) {
            self.frames.handle(release);
        }
        self.frames
            .handle(Input::Device(DeviceInput::Lifecycle(Lifecycle::Focused(
                focused,
            ))));
    }
}

/// Where ticks come from.
enum Pacer {
    /// A macOS display link: its ticks arrive as `UserEvent::Tick`.
    #[cfg(target_os = "macos")]
    Link(crate::macos::DisplayLink),
    /// winit's redraw requests: each `RedrawRequested` is a tick, and while frames are wanted
    /// every pass of the event loop asks for the next.
    Redraw(Arc<Window>),
}

impl Ticks for Pacer {
    fn set_running(&mut self, running: bool) {
        match self {
            #[cfg(target_os = "macos")]
            Pacer::Link(link) => link.set_running(running),
            Pacer::Redraw(window) => {
                if running {
                    window.request_redraw();
                }
            }
        }
    }

    fn set_rate(&mut self, hz: f32) {
        #[cfg(target_os = "macos")]
        if let Pacer::Link(link) = self {
            link.set_rate(hz);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = hz;
    }
}

impl<S: FnOnce(&mut Renderer, Opening) -> Chosen> App<S> {
    fn now(&self) -> u64 {
        self.started.elapsed().as_nanos() as u64
    }

    fn create_window(&self, event_loop: &ActiveEventLoop) -> Result<CreatedWindow, String> {
        let follows = self.options.follow_saved_mode && self.options.mode != WindowMode::Background;
        let opening = if follows {
            windowed::opening(event_loop, self.options.saved_size)
        } else {
            self.options.size
        };
        let attributes =
            crate::window_attributes::attributes(&self.options.title, opening, self.options.mode);
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|error| format!("no window: {error}"))?,
        );
        if self.options.mode == WindowMode::Fullscreen {
            set_fullscreen(&window, true);
        }
        Ok(CreatedWindow {
            window,
            followed_opening: follows.then_some(opening),
        })
    }

    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<Running, String> {
        let CreatedWindow {
            window,
            followed_opening,
        } = self.create_window(event_loop)?;
        let size = window.inner_size();
        let (lighting, pad_tuning) = (self.client.as_ref())
            .map(|(client, _)| (client.data().lighting, client.data().input.pad))
            .ok_or("the window opened twice")?;
        let (mut renderer, surface) =
            Renderer::for_window(Arc::clone(&window), size.width, size.height, lighting)?;
        let assets = Assets::start(&Scans::app(), self.options.images.origins(), {
            let wake = self.wake.clone();
            move || {
                wake.send(Input::Nudge);
            }
        });
        let display = Display::read(&window);
        let chosen = self.setup.take().map_or(Chosen::BASELINE, |setup| {
            setup(
                &mut renderer,
                Opening {
                    width: size.width,
                    height: size.height,
                    scale: window.scale_factor() as f32,
                    display_hz: display.hz,
                },
            )
        });
        let (client, mut feed) = self.client.take().ok_or("the window opened twice")?;
        #[cfg_attr(
            not(target_os = "macos"),
            expect(unused_mut, reason = "only macOS samples")
        )]
        let mut translator = Translator::new(size, window.scale_factor());
        #[cfg(target_os = "macos")]
        if crate::macos::pointer_now(&window).is_some() {
            translator.sample_while_held();
        }
        crate::threads::interactive_thread();
        feed.opened(&Opened {
            display_hz: display.hz,
            adapter: renderer.adapter().to_owned(),
        });
        let pacer = self.pacer(&window, display.hz);
        // winit's redraw requests cannot ask for a lower rate, so only a display link steps.
        let fixed = matches!(pacer, Pacer::Redraw(_));
        let frames = FrameLoop::new(client, pacer)
            .with_feed(feed)
            .with_assets(assets)
            .paused_at(self.options.pause_at);
        let frames = if fixed {
            frames.fixed_at(display.hz, chosen)
        } else if let Some(hz) = self.options.fixed_hz {
            // `fixed_at` asks the link for `hz` and never steps away from it.
            frames.fixed_at(hz, chosen)
        } else {
            frames.paced(display.hz, chosen)
        };
        #[cfg(feature = "drive")]
        let mut frames = frames.driven(self.drive.take());
        #[cfg(not(feature = "drive"))]
        let mut frames = frames;
        send_startup_inputs(&mut frames, &translator);
        let timing = (!fixed).then_some(self.started);
        if let Some(epoch) = timing {
            frames.start_timing(epoch);
        }
        let gamepad = (self.options.mode != WindowMode::Background)
            .then(|| Gamepad::start(self.wake.clone(), pad_tuning));
        Ok(Running {
            frames,
            screen: Screen::new(
                renderer,
                surface,
                Arc::clone(&window),
                self.options.slow_gpu,
                timing,
            ),
            translator,
            display: self
                .options
                .fixed_hz
                .is_none()
                .then(|| DisplayWatch::new(display)),
            clipboard: Clipboard::default(),
            focus: Focus::new(self.options.mode != WindowMode::Background),
            gamepad,
            applied_mode: followed_opening.map(|_| saved_mode::of_window(&window)),
            sizing: followed_opening.map(windowed::Sizing::new),
            #[cfg(target_os = "macos")]
            _motion_observer: crate::motion::observe_motion(&self.proxy),
            window,
        })
    }

    #[cfg_attr(not(target_os = "macos"), expect(clippy::unused_self))]
    fn pacer(&self, window: &Arc<Window>, display_hz: f32) -> Pacer {
        #[cfg(target_os = "macos")]
        if let Some(link) =
            crate::macos::DisplayLink::new(window, self.proxy.clone(), display_hz, self.started)
        {
            return Pacer::Link(link);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = display_hz;
        Pacer::Redraw(Arc::clone(window))
    }

    /// Whether the run has lasted `Options::end_after`.
    fn over(&self) -> bool {
        self.options
            .end_after
            .is_some_and(|end| self.started.elapsed() >= end)
    }

    fn tick(&mut self, tick: Option<DisplayTick>) {
        let now = self.now();
        let Some(running) = &mut self.running else {
            return;
        };
        let tier = running.frames.client().tier();
        sample_pointer(running);
        let fullscreen = is_fullscreen(&running.window);
        running
            .screen
            .begin(tick, running.frames.render_scale(fullscreen));
        let drawn = running.frames.tick_with_cadence(
            now,
            &mut running.screen,
            tick.and_then(|tick| tick.reported_hz),
        );
        running.screen.drain(&mut running.frames);
        let requests = tick.map(|_| Instant::now());
        if drawn.is_some() {
            while let Some(request) = running.frames.next_request() {
                if let Request::SaveSettings(settings) = &request {
                    saved_mode::follow(&running.window, &mut running.applied_mode, settings);
                    if let Some(sizing) = &mut running.sizing {
                        windowed::follow(&running.window, sizing, settings);
                    }
                }
                if let Some(answer) = carry_out(&running.window, &mut running.clipboard, request) {
                    running.frames.handle(answer);
                }
            }
        }
        if let Some(tick) = tick {
            let mut cpu = running.frames.cpu_timing();
            let draw = running.screen.timing();
            cpu.draw_ns = draw.total_ns;
            cpu.drawable_wait_ns = draw.wait_ns;
            cpu.encode_submit_ns = draw.encode_ns;
            cpu.present_call_ns = draw.present_ns;
            cpu.requests_ns = requests.map_or(0, elapsed);
            let animating =
                draw.ambient_motion || running.frames.client().playing_verbs().next().is_some();
            running.frames.note_timing(&Timing::Frame(FrameTiming {
                tick,
                handled_ns: now,
                finished_ns: elapsed(self.started),
                outcome: draw.outcome.unwrap_or(Outcome::Idle),
                submitted_ns: draw.submitted_ns,
                cpu: drawn.map(|_| cpu),
                render_size: running.screen.size(),
                fullscreen,
                tier: tier.into(),
                animating,
                searching: false, // The app's feed adds its session status.
                gpu_in_flight: draw.gpu_in_flight,
                presented_ns: None,
            }));
        }
    }
}

impl<S: FnOnce(&mut Renderer, Opening) -> Chosen> ApplicationHandler<UserEvent> for App<S> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(running) = &mut self.running {
            running
                .frames
                .handle(Input::Device(DeviceInput::Lifecycle(Lifecycle::Resumed)));
            return;
        }
        match self.open(event_loop) {
            Ok(mut running) => {
                // Inputs sent before the window opened woke a loop with no client to take them.
                for input in self.inbox.try_iter() {
                    if let Some(input) = running.focus.accept(input) {
                        running.frames.handle(input);
                    }
                }
                self.running = Some(running);
            }
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    /// winit calls this as the event loop ends: after `exit`, and on macOS from
    /// `applicationWillTerminate:` on Cmd+Q or a quit from the Dock, after which the process
    /// ends without `run_app` returning.
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(running) = &mut self.running {
            running.gamepad.take();
            running.frames.exiting();
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(running) = &mut self.running {
            running
                .frames
                .handle(Input::Device(DeviceInput::Lifecycle(Lifecycle::Suspended)));
        }
    }

    fn memory_warning(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(running) = &mut self.running {
            running.frames.low_memory(&mut running.screen.renderer);
            running
                .frames
                .handle(Input::Device(DeviceInput::Lifecycle(Lifecycle::LowMemory)));
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            #[cfg(target_os = "macos")]
            UserEvent::Tick(tick) => self.tick(Some(tick)),
            #[cfg(target_os = "macos")]
            UserEvent::ReduceMotion(reduced) => {
                if let Some(running) = &mut self.running {
                    running
                        .frames
                        .handle(crate::motion::reduce_motion_input(reduced));
                }
            }
            UserEvent::Inbox => {
                if let Some(running) = &mut self.running {
                    for input in self.inbox.try_iter() {
                        if let Input::Data(data) = &input
                            && let Some(gamepad) = &running.gamepad
                        {
                            gamepad.set_pad(data.input.pad);
                        }
                        if let Some(input) = running.focus.accept(input) {
                            running.frames.handle(input);
                        }
                    }
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::RedrawRequested) {
            let redraw = self
                .running
                .as_mut()
                .is_some_and(|running| matches!(running.frames.ticks(), Pacer::Redraw(_)));
            if redraw {
                self.tick(None);
            }
            return;
        }
        let mode = self.options.mode;
        let Some(running) = &mut self.running else {
            return;
        };
        match &event {
            WindowEvent::Occluded(occluded) => running.frames.set_monitor_visible(!occluded),
            WindowEvent::Focused(focused) => running.focus_changed(*focused),
            WindowEvent::CloseRequested => {
                event_loop.exit();
                return;
            }
            WindowEvent::KeyboardInput {
                event:
                    KeyEvent {
                        physical_key,
                        state,
                        repeat,
                        text,
                        ..
                    },
                ..
            } => {
                if mode == WindowMode::Background {
                    return;
                }
                let modifiers = running.translator.modifiers();
                if is_fullscreen_key(*physical_key, modifiers.control, modifiers.command) {
                    if *state == ElementState::Pressed && !repeat {
                        let told = saved_mode::toggled(&running.window, &mut running.applied_mode);
                        running.frames.handle(told);
                    }
                    return;
                }
                let stamp = event_stamp(&event);
                if let Some(input) = running.translator.key(*physical_key, *state, *repeat) {
                    running.focus.note_key(&input);
                    running.frames.handle_stamped(input, stamp);
                }
                if let Some(input) = running.translator.typed(text.as_deref(), *state) {
                    running.frames.handle_stamped(input, stamp);
                }
                return;
            }
            _ => {}
        }
        if let Some(watch) = &mut running.display {
            watch.follow(&event, &*running.window, &mut running.frames);
        }
        if let (WindowEvent::Resized(size), Some(sizing)) = (&event, &mut running.sizing)
            && !is_fullscreen(&running.window)
        {
            let size = size.to_logical::<f64>(running.window.scale_factor());
            sizing.resized(
                (size.width, size.height),
                self.started.elapsed().as_nanos() as u64,
            );
        }
        if let Some(input) = running.translator.window_event(
            &event,
            running.frames.client().data().pointer.wheel_notch_points,
        ) {
            if matches!(input, Input::Device(DeviceInput::Surface { .. })) {
                let size = running.translator.size();
                running.screen.renderer.resize(
                    &mut running.screen.surface,
                    size.width,
                    size.height,
                );
            }
            running.frames.handle_stamped(input, event_stamp(&event));
        }
        if matches!(event, WindowEvent::CursorMoved { .. }) {
            sample_pointer(running);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if self.over() {
            event_loop.exit();
            return;
        }
        let now = self.now();
        let end = self.options.end_after.map(|end| self.started + end);
        let Some(running) = &mut self.running else {
            return;
        };
        // Nothing recovers a lost device, so the app closes. Its game is saved as it goes, and
        // resumes at the next start.
        if running.screen.take_device_lost() {
            crate::dialog::error("Beryl", crate::dialog::DEVICE_LOST);
            event_loop.exit();
            return;
        }
        if let Some(driven) = running.frames.at_end() {
            self.error = driven.err();
            event_loop.exit();
            return;
        }
        #[cfg(target_os = "macos")]
        let was_running = match running.frames.ticks_ref() {
            Pacer::Link(link) => Some(link.state(now).running),
            Pacer::Redraw(_) => None,
        };
        if let Some(size) = running
            .sizing
            .as_mut()
            .and_then(|sizing| sizing.settled(now))
        {
            running.frames.handle(windowed::told(size));
        }
        let settle = running.sizing.and_then(|sizing| sizing.due());
        let wait = match running.frames.schedule(now) {
            Sleep::UntilEvent => None,
            Sleep::Until(at) => Some(self.started + Duration::from_nanos(at)),
        };
        let wait = match (wait, settle) {
            (wait, None) => wait,
            (None, Some(at)) => Some(self.started + Duration::from_nanos(at)),
            (Some(wait), Some(at)) => Some(wait.min(self.started + Duration::from_nanos(at))),
        };
        #[cfg(target_os = "macos")]
        if let Pacer::Link(link) = running.frames.ticks_ref() {
            let state = link.state(elapsed(self.started));
            if Some(state.running) != was_running {
                running.frames.note_timing(&Timing::Pacer(state));
            }
        }
        running.screen.drain(&mut running.frames);
        let flow = match (wait, end) {
            (Some(wait), Some(end)) => ControlFlow::WaitUntil(wait.min(end)),
            (Some(at), None) | (None, Some(at)) => ControlFlow::WaitUntil(at),
            (None, None) => ControlFlow::Wait,
        };
        event_loop.set_control_flow(flow);
    }
}

/// Sends the host facts the client needs before its first frame: the platform's shortcut
/// modifier, the operating system's language and motion preferences, and the initial surface.
fn send_startup_inputs(frames: &mut FrameLoop<Pacer>, translator: &Translator) {
    frames.handle(Input::Device(DeviceInput::Platform {
        mac: cfg!(target_os = "macos"),
    }));
    if let Some(tag) = crate::language::system_language() {
        frames.handle(Input::Device(DeviceInput::Language(tag)));
    }
    crate::motion::send_system_motion(frames, &crate::motion::SystemMotion);
    frames.handle(translator.surface());
}

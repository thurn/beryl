//! The part of the iOS and Android hosts that is Rust (docs/vellum-3d.md, "Hosts"). The
//! platform's own app owns the view and the display's ticks, and calls in: it passes the
//! native surface when it has one, says when it loses it, hands over pointer, key and text
//! events, asks for a frame on each tick of the display, and carries out what the client asks
//! of the platform. Everything else (the frame loop, the renderer, inputs from other threads)
//! happens here, so the Swift and Kotlin apps hold no logic of their own.

use glam::Vec2;
use kit_ui::input::Input as DeviceInput;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

use app_client::Client;
use app_client::Input;
use app_client::command::Request;
use kit_frame::frame::{Frame, Wake};
use kit_ui::input::{Insets, Key, Lifecycle, Pointer, Size, TextChange, Tier};
use vellum_render::Target;
use vellum_render::{DrawFailure, Native, Presented, Readback, Renderer, Surface};

use crate::assets::Assets;
use crate::frames::{Chosen, Draw, Feed, FrameLoop, Opened, Opening, Shown, Ticks};
use crate::inbox::Inbox;

/// What the platform does when an input arrives from another thread: it asks for a frame
/// soon, hopping to its main thread itself. Called from any thread.
pub type Wakeup = Arc<dyn Fn() + Send + Sync>;

/// The client and its feed for iOS and Android. When the platform supplies a surface, the
/// host starts its renderer and frame loop.
pub struct NativeSurface {
    state: State,
    receiver: Receiver<Input>,
    /// Where the glyph and face workers wake the host when they finish something.
    inbox: Inbox,
    /// The display's highest refresh rate, as the platform reads it.
    display_hz: f32,
    /// Whether the desktop window was actually fullscreen at the last tick.
    fullscreen: bool,
    /// The platform's time of the last tick that drew a frame, in nanoseconds since
    /// `started`.
    last_drawn: Option<u64>,
    /// The platform's time of the first frame asked for, in nanoseconds: the client's clock
    /// counts from it.
    started: Option<u64>,
    /// How many frames the renderer has drawn and presented (`frames_shown`).
    shown: u64,
    /// The client's time of the latest tick, in nanoseconds since `started`, and when that tick
    /// came by this process's clock, from which a pointer event between ticks is timed
    /// (`pointer`).
    ticked: Option<(u64, Instant)>,
    /// The tier Automatic graphics start in: Baseline, since phones skip the startup probe, or
    /// the tier the previous version of the library drew in (`resume_tier`).
    automatic: Tier,
    /// What runs on the renderer before the first frame and chooses the tier, in place of
    /// `automatic`: the desktop app's startup probe (`with_setup`).
    setup: Option<Setup>,
}

/// The host's setup before the first frame, as `WinitHost::run` takes it: it may draw with the
/// renderer, and chooses the tier the client starts in.
type Setup = Box<dyn FnOnce(&mut Renderer, Opening) -> Chosen>;

enum State {
    /// No surface has been passed yet, so there is no renderer.
    Waiting(Box<(Client, Box<dyn Feed>)>),
    Running(Box<Running>),
    /// Only while changing from one state to the other.
    Moving,
}

impl NativeSurface {
    /// Hosts `client` on a display whose highest rate is `display_hz`. The `feed` receives the
    /// inbox that other threads send inputs to. Sending an input also calls `wake` when the
    /// platform supplied a callback, so the platform can resume its ticks.
    #[must_use]
    pub fn new(
        client: Client,
        display_hz: f32,
        wake: Option<Wakeup>,
        feed: impl FnOnce(Inbox) -> Box<dyn Feed>,
    ) -> Self {
        let (sender, receiver): (Sender<Input>, _) = channel();
        let inbox = match wake {
            Some(wake) => Inbox::new(sender, move || {
                wake();
                true
            }),
            None => Inbox::new(sender, || true),
        };
        // A rate the platform could not read would leave the rule nothing to divide.
        let display_hz = if display_hz.is_finite() && display_hz >= 1.0 {
            display_hz
        } else {
            60.0
        };
        Self {
            state: State::Waiting(Box::new((client, feed(inbox.clone())))),
            receiver,
            inbox,
            display_hz,
            fullscreen: false,
            last_drawn: None,
            started: None,
            shown: 0,
            ticked: None,
            automatic: Tier::Baseline,
            setup: None,
        }
    }

    /// Runs `setup` on the renderer before the first frame, to choose the tier the client starts
    /// in, as the desktop's winit host does: the desktop app run through the C functions measures
    /// the GPU at startup (the tier probe), where a phone starts Automatic in Baseline.
    #[must_use]
    pub fn with_setup(
        mut self,
        setup: impl FnOnce(&mut Renderer, Opening) -> Chosen + 'static,
    ) -> Self {
        self.setup = Some(Box::new(setup));
        self
    }

    /// Sends `input` to the client as another thread would: it arrives at the next frame. For an
    /// input that no C function carries yet, such as a test's.
    pub fn send(&self, input: Input) {
        self.inbox.send(input);
    }

    /// Starts Automatic graphics in `tier`, the tier the previous version of the library chose,
    /// rather than in Baseline. Takes effect at the first surface.
    pub fn resume_tier(&mut self, tier: Tier) {
        self.automatic = tier;
    }

    /// The state handed to the next version of the library: the client's (`Client::handoff`),
    /// the tier frames are drawn in, and what the feed adds (`Feed::handoff`).
    pub fn handoff(&mut self) -> serde_json::Value {
        let (client, feed) = match &mut self.state {
            State::Waiting(waiting) => {
                let (client, feed) = &mut **waiting;
                (&*client, &mut **feed)
            }
            State::Running(running) => {
                let frames = &mut running.frames;
                let handoff = frames.client().handoff();
                let tier = frames.client().tier();
                return finish_handoff(handoff, tier, frames.feed());
            }
            State::Moving => unreachable!("a phone host is never left moving"),
        };
        finish_handoff(client.handoff(), client.tier(), feed)
    }

    /// The rate the platform should ask its display for from now on: the rate rule's choice
    /// (`crate::rate`), which starts at the display's highest.
    #[must_use]
    pub fn hz(&self) -> f32 {
        match &self.state {
            State::Running(running) => running.frames.ticks_ref().hz(),
            _ => self.display_hz,
        }
    }

    /// Retunes pacing for the display that now contains the window.
    pub fn set_display_hz(&mut self, hz: f32) {
        if hz.is_finite() && hz >= 1.0 && (self.display_hz - hz).abs() > 0.01 {
            self.display_hz = hz;
            if let State::Running(running) = &mut self.state {
                running.frames.set_display_hz(hz);
            }
        }
    }

    /// The platform has a surface to draw in, `width` by `height` physical pixels at `scale`
    /// physical pixels per point. The first one makes the renderer on a GPU that can present
    /// to it; a later one, after the last was lost, gets a surface on the same GPU.
    ///
    /// # Errors
    ///
    /// When there is no GPU adapter or device for the surface.
    ///
    /// # Safety
    ///
    /// `native` must point to a live layer or window of its kind, and stay valid until
    /// [`NativeSurface::surface_lost`] is called or the host is dropped.
    #[allow(unsafe_code)]
    pub unsafe fn surface(
        &mut self,
        native: Native,
        width: u32,
        height: u32,
        scale: f32,
        safe_area: Insets,
    ) -> Result<(), String> {
        let size = surface_input(width, height, scale, safe_area);
        match std::mem::replace(&mut self.state, State::Moving) {
            State::Waiting(waiting) => {
                let lighting = waiting.0.data().lighting;
                // SAFETY: the caller's promise, passed on.
                match unsafe { Renderer::for_native(native, width, height, lighting) } {
                    Ok((renderer, surface)) => {
                        let opening = self.opening(width, height, scale);
                        self.open(
                            *waiting,
                            renderer,
                            Output::Surface(Some(surface)),
                            (size, opening),
                        );
                        Ok(())
                    }
                    Err(error) => {
                        self.state = State::Waiting(waiting);
                        Err(error)
                    }
                }
            }
            State::Running(mut running) => {
                let Running { frames, screen } = &mut *running;
                let attached = match &mut screen.output {
                    Output::Surface(Some(surface)) => {
                        screen.renderer.resize(surface, width, height);
                        Ok(())
                    }
                    // SAFETY: the caller's promise, passed on.
                    Output::Surface(None) => {
                        unsafe { screen.renderer.attach(native, width, height) }
                            .map(|surface| screen.output = Output::Surface(Some(surface)))
                    }
                    // A headless renderer has no GPU instance to make a surface with.
                    Output::Target(_) => {
                        Err("this phone host draws offscreen and takes no surface".to_owned())
                    }
                };
                if attached.is_ok() {
                    screen.consecutive_lost = 0;
                    frames.set_monitor_visible(true);
                }
                frames.handle(size);
                self.state = State::Running(running);
                attached
            }
            State::Moving => unreachable!("a phone host is never left moving"),
        }
    }

    /// Draws into an offscreen target of `width` by `height` pixels at one pixel per point, in
    /// place of a native surface: for a host or a test that has no view to give. A release
    /// library has it too, since it needs only the renderer.
    ///
    /// # Errors
    ///
    /// When there is no GPU adapter or device.
    pub fn offscreen(&mut self, width: u32, height: u32) -> Result<(), String> {
        let size = surface_input(width, height, 1.0, Insets::default());
        match std::mem::replace(&mut self.state, State::Moving) {
            State::Waiting(waiting) => {
                let lighting = waiting.0.data().lighting;
                let renderer = match Renderer::headless(vellum_render::Limits::Downlevel, lighting)
                {
                    Ok(renderer) => renderer,
                    Err(error) => {
                        self.state = State::Waiting(waiting);
                        return Err(error);
                    }
                };
                let target = Target::offscreen(&renderer, width, height);
                let opening = self.opening(width, height, 1.0);
                self.open(*waiting, renderer, Output::Target(target), (size, opening));
            }
            State::Running(mut running) => {
                let screen = &mut running.screen;
                screen.output = Output::Target(Target::offscreen(&screen.renderer, width, height));
                running.frames.handle(size);
                self.state = State::Running(running);
            }
            State::Moving => unreachable!("a phone host is never left moving"),
        }
        Ok(())
    }

    /// The opening of a first surface or target of `width` by `height` pixels at `scale`, for
    /// the setup.
    fn opening(&self, width: u32, height: u32, scale: f32) -> Opening {
        Opening {
            width,
            height,
            scale,
            display_hz: self.display_hz,
        }
    }

    /// Starts the frame loop on the first surface or target.
    fn open(
        &mut self,
        (client, mut feed): (Client, Box<dyn Feed>),
        mut renderer: Renderer,
        output: Output,
        (size, opening): (Input, Opening),
    ) {
        // The setup runs before the feed hears of the opening, as the winit host's does, so
        // that the feed's frame log can record how the tier was chosen. Without one (a phone),
        // there is no startup probe, so Automatic starts in Baseline, or in the tier the
        // previous version of the library drew in.
        let chosen = match self.setup.take() {
            Some(setup) => setup(&mut renderer, opening),
            None => Chosen::new(
                client.graphics_setting(),
                renderer.enhanced_available(),
                self.automatic,
            ),
        };
        feed.opened(&Opened {
            display_hz: self.display_hz,
            adapter: renderer.adapter().to_owned(),
        });
        crate::threads::interactive_thread();
        let mut frames = FrameLoop::new(client, Platform::default())
            .with_feed(feed)
            .with_assets(Assets::live({
                let inbox = self.inbox.clone();
                move || {
                    inbox.send(Input::Nudge);
                }
            }))
            .paced(self.display_hz, chosen);
        frames.handle(size);
        self.state = State::Running(Box::new(Running {
            frames,
            screen: Screen::new(renderer, output),
        }));
    }

    /// The platform took the surface away (Android destroys it in the background) or forbids
    /// drawing in it (iOS in the background). The renderer drops it, and draws nothing until
    /// the next [`NativeSurface::surface`].
    pub fn surface_lost(&mut self) {
        if let State::Running(running) = &mut self.state
            && let Output::Surface(surface) = &mut running.screen.output
        {
            *surface = None;
            running.frames.set_monitor_visible(false);
        }
    }

    /// Tells the feed that the run is ending (`Feed::exiting`), whether or not a surface has
    /// been passed yet, so that it writes whatever must outlast the run before its workers stop.
    pub fn exiting(&mut self) {
        match &mut self.state {
            State::Waiting(waiting) => waiting.1.exiting(),
            State::Running(running) => running.frames.exiting(),
            State::Moving => {}
        }
    }

    /// Stops and joins every worker owned by the feed, asset service and renderer, and releases
    /// the surface and GPU device. Each subsystem is dropped inside its own panic guard so a
    /// failure in one cannot prevent the others from stopping.
    pub fn shutdown_workers(&mut self) {
        crate::frames::drop_contained(self.setup.take());
        match std::mem::replace(&mut self.state, State::Moving) {
            State::Waiting(waiting) => {
                let (client, feed) = *waiting;
                crate::frames::shutdown_feed(feed);
                crate::frames::drop_contained(client);
            }
            State::Running(running) => {
                let Running { frames, screen } = *running;
                frames.shutdown_workers();
                crate::frames::drop_contained(screen);
            }
            State::Moving => {}
        }
    }

    /// The app was suspended or resumed, or memory is low. On low memory the renderer frees
    /// its full-size faces at once, beside the client forgetting them at its next input
    /// (docs/vellum-3d.md, "Hosts": "Low memory"). Before the platform has passed a surface
    /// there is no renderer and nothing to free, so the input is ignored.
    pub fn lifecycle(&mut self, lifecycle: Lifecycle) {
        if lifecycle == Lifecycle::LowMemory
            && let State::Running(running) = &mut self.state
        {
            running.frames.low_memory(&mut running.screen.renderer);
        }
        self.give(Input::Device(DeviceInput::Lifecycle(lifecycle)));
    }

    /// A mouse, touch or pen event. Dropped before the first surface. The platform stops
    /// ticking while nothing moves, so the event takes the time that has passed since the last
    /// tick, not that tick's time (`Client::catch_up`): otherwise the tap that wakes the app
    /// would seem to last from the last tick to its lift, and would not count as a tap.
    pub fn pointer(&mut self, pointer: Pointer) {
        if let (State::Running(running), Some((since, at))) = (&mut self.state, self.ticked) {
            let elapsed = u64::try_from(at.elapsed().as_nanos()).unwrap_or(u64::MAX);
            running
                .frames
                .client()
                .catch_up(since.saturating_add(elapsed));
        }
        self.give(Input::Device(DeviceInput::Pointer(pointer)));
    }

    /// A file dropped on the window. Dropped before the first surface.
    pub fn file_dropped(&mut self, path: String, position: Vec2) {
        self.give(Input::Device(DeviceInput::FileDropped { path, position }));
    }

    /// A key event. Dropped before the first surface.
    pub fn key(&mut self, key: Key) {
        self.give(Input::Device(DeviceInput::Key(key)));
    }

    // No method here gives `Input::Nav` or `Input::Pad`, so a phone never sends them:
    // controllers are read only by the desktop host, and a phone's keys reach the client as key
    // events, which the client's bindings map to navigation actions.

    /// The edited text field's whole new contents. Dropped before the first surface.
    pub fn text(&mut self, text: String) {
        self.text_change(TextChange::Replace(text));
    }

    /// A change to the edited text field: its whole contents, characters inserted at the caret,
    /// or an input method's composing text. Dropped before the first surface.
    pub fn text_change(&mut self, change: TextChange) {
        self.give(Input::Device(DeviceInput::Text(change)));
    }

    /// The clipboard's text, the platform's answer to `Request::Paste`. Dropped before the first
    /// surface.
    pub fn paste(&mut self, text: String) {
        self.give(Input::Device(DeviceInput::Paste(text)));
    }

    /// The operating system's preferred language as a BCP 47 language tag (such as `"fr-CA"`).
    /// May be called before or after the first surface.
    pub fn language(&mut self, tag: String) {
        let input = Input::Device(DeviceInput::Language(tag));
        match &mut self.state {
            State::Waiting(waiting) => waiting.0.handle(input),
            State::Running(running) => running.frames.handle(input),
            State::Moving => unreachable!("a phone host is never left moving"),
        }
    }

    /// How many points one line of a wheel scrolls, from the client's data, for a host whose
    /// system reports wheel movement in lines.
    #[must_use]
    pub fn wheel_notch_points(&mut self) -> f32 {
        match &mut self.state {
            State::Waiting(waiting) => waiting.0.data().pointer.wheel_notch_points,
            State::Running(running) => running.frames.client().data().pointer.wheel_notch_points,
            State::Moving => unreachable!("a phone host is never left moving"),
        }
    }

    /// The client, for a test that reads what it last drew.
    pub fn client(&mut self) -> &mut Client {
        match &mut self.state {
            State::Waiting(waiting) => &mut waiting.0,
            State::Running(running) => running.frames.client(),
            State::Moving => unreachable!("a phone host is never left moving"),
        }
    }

    /// What the text field named `name` holds, with its caret and selection, for a test that
    /// edits it through the host's text calls.
    #[must_use]
    pub fn field(&mut self, name: &str) -> kit_ui::widgets::FieldState {
        match &mut self.state {
            State::Waiting(waiting) => waiting.0.field(name),
            State::Running(running) => running.frames.client().field(name),
            State::Moving => unreachable!("a phone host is never left moving"),
        }
    }

    /// The output and raster dimensions in physical pixels, for headless checks.
    #[cfg(feature = "headless")]
    #[must_use]
    pub fn render_dimensions(&self) -> Option<([u32; 2], [u32; 2])> {
        let State::Running(running) = &self.state else {
            return None;
        };
        let screen = &running.screen;
        let output = match &screen.output {
            Output::Surface(surface) => surface.as_ref()?.size(),
            Output::Target(target) => [target.width, target.height],
        };
        Some((output, screen.renderer.raster_size(output)))
    }

    /// The next thing the client asks of the platform, or `None`, as always before the first
    /// surface.
    pub fn next_request(&mut self) -> Option<Request> {
        let State::Running(running) = &mut self.state else {
            return None;
        };
        if running.screen.take_reload() {
            return Some(Request::Reload);
        }
        let previous = running.frames.client().tier();
        let scale = running.frames.render_scale(self.fullscreen);
        let request = running.frames.next_request();
        if running.frames.client().tier() != previous
            || running.frames.render_scale(self.fullscreen) != scale
        {
            // The platform already has the last frame's wake, which may tell it to pause.
            self.inbox.send(Input::Nudge);
        }
        request
    }

    /// Hands `input` to the frame loop, once there is one.
    fn give(&mut self, input: Input) {
        if let State::Running(running) = &mut self.state {
            running.frames.handle(input);
        }
    }

    /// How many frames the renderer has drawn and presented. A tick that drew nothing, or
    /// whose present was skipped, does not count.
    #[must_use]
    pub fn frames_shown(&self) -> u64 {
        self.shown
    }

    /// The display is ready for a frame at `now`, the platform's monotonic time in
    /// nanoseconds. Gives the client the inputs other threads sent, draws a frame if one is
    /// wanted, and says when the next is.
    pub fn frame(&mut self, now: u64) -> Wake {
        self.frame_with_assets(now, false, |_, _| {})
    }

    /// Draws with the desktop window's actual fullscreen state and a chance to apply newly
    /// available assets after inputs have been delivered and before the client draws.
    pub fn frame_with_assets(
        &mut self,
        now: u64,
        fullscreen: bool,
        update: impl FnOnce(&mut Client, &mut Assets),
    ) -> Wake {
        let State::Running(running) = &mut self.state else {
            return Wake::Never;
        };
        let Running { frames, screen } = &mut **running;
        if screen.reload_requested {
            return Wake::Never;
        }
        for input in self.receiver.try_iter() {
            frames.handle(input);
        }
        frames.update_assets(update);
        if std::mem::replace(&mut self.fullscreen, fullscreen) != fullscreen {
            frames.handle(Input::Nudge);
        }
        screen
            .renderer
            .set_render_scale(frames.render_scale(fullscreen));
        let started = *self.started.get_or_insert(now);
        let since = now.saturating_sub(started);
        self.ticked = Some((since, Instant::now()));
        // A display that ticks faster than the rule's rate, because the platform cannot
        // change it or ignored the request, draws only on the ticks the rate falls on.
        if due(
            self.last_drawn,
            since,
            frames.ticks_ref().hz(),
            self.display_hz,
        ) {
            if let Some(ticked) = frames.tick(since, screen) {
                self.last_drawn = Some(since);
                self.shown += u64::from(ticked.shown.is_some());
            }
            if screen.reload_requested {
                return Wake::Never;
            }
            if screen.needs_retry() {
                frames.handle(Input::Nudge);
            }
            frames.schedule(since);
        }
        match frames.next_wake(since) {
            Wake::At(at) => Wake::At(started + at),
            wake => wake,
        }
    }
}

/// `handoff`, the client's, with the tier `tier` and what `feed` adds.
fn finish_handoff(
    mut handoff: serde_json::Value,
    tier: Tier,
    feed: &mut dyn Feed,
) -> serde_json::Value {
    if let Some(object) = handoff.as_object_mut() {
        let name = match tier {
            Tier::Baseline => "baseline",
            Tier::Enhanced => "enhanced",
        };
        object.insert("tier".to_owned(), serde_json::Value::from(name));
        let mut added = serde_json::Map::new();
        feed.handoff(&mut added);
        for (key, value) in added {
            object.entry(key).or_insert(value);
        }
    }
    handoff
}

/// Whether a tick of the display at `now` should draw, when the last tick that drew was at
/// `last_drawn` (both in nanoseconds), the rate rule has chosen `hz` and the display ticks at
/// up to `display_hz`. A tick draws once the chosen rate's interval has passed, less half of
/// the display's interval for the ticks' jitter: with the display at 120 Hz and the rule at 60
/// Hz, every other tick draws. The first tick always draws.
#[must_use]
pub fn due(last_drawn: Option<u64>, now: u64, hz: f32, display_hz: f32) -> bool {
    let Some(last) = last_drawn else {
        return true;
    };
    let interval = 1e9 / f64::from(hz.max(1.0));
    let display_interval = 1e9 / f64::from(display_hz.max(1.0));
    now.saturating_sub(last) as f64 >= interval - display_interval / 2.0
}

/// The `Surface` input for a surface of `width` by `height` physical pixels at `scale`.
fn surface_input(width: u32, height: u32, scale: f32, safe_area: Insets) -> Input {
    Input::Device(DeviceInput::Surface {
        size: Size {
            width: width as f32 / scale,
            height: height as f32 / scale,
        },
        scale,
        safe_area,
    })
}

/// The frame loop and what it draws on, once the platform has passed a surface.
struct Running {
    frames: FrameLoop<Platform>,
    screen: Screen,
}

/// The platform's ticks: the Swift or Kotlin app's display link or frame callback. The app
/// asks its display for the rate stored here, which it reads from each frame's wake, and pauses
/// its ticks when the wake says no frame is wanted.
#[derive(Debug)]
pub struct Platform {
    hz: f32,
}

impl Platform {
    /// The rate the frame loop last asked for.
    #[must_use]
    pub fn hz(&self) -> f32 {
        self.hz
    }
}

impl Default for Platform {
    fn default() -> Self {
        Self { hz: 60.0 }
    }
}

impl Ticks for Platform {
    fn set_running(&mut self, _running: bool) {}

    fn set_rate(&mut self, hz: f32) {
        self.hz = hz;
    }
}

/// How many consecutive lost presents trigger a `Request::Reload`.
const LOST_PRESENTS_FOR_RELOAD: u8 = 2;

/// The renderer and what it draws in.
struct Screen {
    renderer: Renderer,
    output: Output,
    /// Consecutive frames whose present reported `DrawFailure::Lost` or `DrawFailure::DeviceLost`.
    consecutive_lost: u8,
    /// Set once two consecutive presents are lost; the screen stops drawing until the host reloads.
    reload_requested: bool,
    /// True until `NativeSurface::next_request` hands out the single `Request::Reload`.
    pending_reload: bool,
}

impl Screen {
    fn new(renderer: Renderer, output: Output) -> Self {
        Self {
            renderer,
            output,
            consecutive_lost: 0,
            reload_requested: false,
            pending_reload: false,
        }
    }

    fn record_shown(&mut self) {
        self.consecutive_lost = 0;
    }

    fn record_loss(&mut self) {
        self.consecutive_lost = self.consecutive_lost.saturating_add(1);
        if self.consecutive_lost >= LOST_PRESENTS_FOR_RELOAD && !self.reload_requested {
            self.reload_requested = true;
            self.pending_reload = true;
        }
    }

    fn needs_retry(&self) -> bool {
        self.consecutive_lost > 0 && !self.reload_requested
    }

    fn take_reload(&mut self) -> bool {
        std::mem::take(&mut self.pending_reload)
    }
}

/// What frames are drawn in.
enum Output {
    /// The platform's surface, while it has given one.
    Surface(Option<Surface>),
    /// An offscreen target, for a host or test with no view.
    Target(Target),
}

impl Draw for Screen {
    fn draw(&mut self, frame: &Frame) -> Option<Shown> {
        if self.reload_requested {
            return None;
        }
        let started = Instant::now();
        match &mut self.output {
            Output::Surface(surface) => {
                match self.renderer.present(frame, surface.as_mut()?, || {}) {
                    Presented::Shown {
                        waited,
                        present_cpu,
                        ..
                    } => {
                        self.record_shown();
                        let waited = waited.as_nanos() as u64;
                        let presented = present_cpu.as_nanos() as u64;
                        let total = started.elapsed().as_nanos() as u64;
                        Some(Shown {
                            waited,
                            encoded: total.saturating_sub(waited).saturating_sub(presented),
                            presented,
                        })
                    }
                    Presented::Skipped {
                        reason: DrawFailure::Lost | DrawFailure::DeviceLost,
                        ..
                    } => {
                        self.record_loss();
                        None
                    }
                    Presented::Skipped { .. } => {
                        self.consecutive_lost = 0;
                        None
                    }
                }
            }
            Output::Target(_)
                if self.renderer.fault().is_some() || self.renderer.take_test_lost_present() =>
            {
                self.record_loss();
                None
            }
            Output::Target(target) => {
                self.renderer.render(frame, target);
                self.record_shown();
                Some(Shown {
                    waited: 0,
                    encoded: started.elapsed().as_nanos() as u64,
                    presented: 0,
                })
            }
        }
    }

    fn capture(&mut self, frame: &Frame) -> Option<Result<Readback, String>> {
        match &self.output {
            Output::Surface(surface) => {
                Some(self.renderer.read_back_frame(frame, surface.as_ref()?))
            }
            Output::Target(target) => Some(self.renderer.read_back(target)),
        }
    }

    fn renderer(&mut self) -> Option<&mut Renderer> {
        Some(&mut self.renderer)
    }
}

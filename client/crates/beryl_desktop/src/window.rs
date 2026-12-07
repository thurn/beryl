//! The window and its event loop: opens the window as the developer host's `open` does
//! (`beryl_host/src/winit_host/mod.rs`), starts the library's client on it, sends it the
//! window's events, asks it for frames when it wants them, and carries out its requests.

use std::path::PathBuf;
use std::sync::Mutex;

use beryl_update::Layout;

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

use crate::client::{Client, Libraries, LoadedLibrary, Start};
use crate::events::{Event, Translator, is_fullscreen_key};
use crate::ffi::{Api, BERYL_LOW_MEMORY, BERYL_RESUMED, BERYL_SUSPENDED};
use crate::frames::{Clock, Plan, plan};
use crate::library::Validator;
use crate::requests::{Clipboard, Outcome, carry_out};
use crate::swap::{Kind, Library, Swapper, Version};
use crate::wake::WakeCell;

/// The window's size in logical points when it opens.
const SIZE: (f64, f64) = (1600.0, 900.0);

/// What wakes the event loop from another thread or a display link.
#[derive(Clone, Copy, Debug)]
pub enum UserEvent {
    /// The library asked for a frame soon (its wake callback).
    Wake,
    /// The display link fired.
    #[cfg_attr(not(target_os = "macos"), expect(dead_code, reason = "macOS only"))]
    Tick,
}

/// What the window's client is started with.
pub struct Launch {
    pub api: Api,
    pub validator: Validator,
    pub data_dir: PathBuf,
    /// The version `api` was loaded from.
    pub version: Version,
    pub seed: Option<crate::library::SeedAnchor>,
    pub fixture: Option<String>,
    pub channel: Option<String>,
}

/// What the library draws into: the view's `CAMetalLayer` on macOS, and the window itself
/// elsewhere.
#[cfg(target_os = "macos")]
type Layer = crate::macos::Surface;
#[cfg(not(target_os = "macos"))]
type Layer = ();

/// Opens the window and runs until it closes or the library asks to quit.
pub fn run(launch: Launch) -> Result<(), String> {
    let event_loop = EventLoop::<UserEvent>::with_user_event()
        .build()
        .map_err(|error| format!("no event loop: {error}"))?;
    let proxy = event_loop.create_proxy();
    let wake = WakeCell::leak({
        let proxy = Mutex::new(proxy.clone());
        move || {
            if let Ok(proxy) = proxy.lock() {
                // The event loop has ended if this fails, and then no frame is wanted.
                let _ = proxy.send_event(UserEvent::Wake);
            }
        }
    });
    let swapper = Swapper::new(
        Layout::new(&launch.data_dir),
        launch.version.clone(),
        launch.seed.clone(),
    );
    let mut app = App {
        swapper,
        launch,
        wake,
        proxy,
        clock: Clock::start(),
        running: None,
        error: None,
    };
    event_loop
        .run_app(&mut app)
        .map_err(|error| format!("the event loop failed: {error}"))?;
    app.error.map_or(Ok(()), Err)
}

struct App {
    launch: Launch,
    swapper: Swapper,
    wake: &'static WakeCell,
    #[cfg_attr(not(target_os = "macos"), expect(dead_code, reason = "macOS only"))]
    proxy: EventLoopProxy<UserEvent>,
    clock: Clock,
    running: Option<Running>,
    error: Option<String>,
}

/// How frames are paced: a display link on macOS, winit's redraw requests elsewhere.
enum Ticks {
    #[cfg(target_os = "macos")]
    Link(crate::macos::DisplayLink),
    Redraw,
}

/// The open window and its client. The client is the first field, so it closes before the
/// surface it draws into is dropped.
struct Running {
    client: Client,
    ticks: Ticks,
    surface: Layer,
    window: Window,
    translator: Translator,
    clipboard: Clipboard,
    fullscreen: bool,
    /// The rate the ticks ask the display for.
    hz: f32,
    /// When a paused client wants its next frame.
    timer: Option<u64>,
}

impl App {
    fn open(&mut self, event_loop: &ActiveEventLoop) -> Result<Running, String> {
        let attributes = Window::default_attributes()
            .with_title("Beryl")
            .with_inner_size(LogicalSize::new(SIZE.0, SIZE.1));
        let window = event_loop
            .create_window(attributes)
            .map_err(|error| format!("no window: {error}"))?;
        let display_hz = display_hz(&window);
        let launch = &self.launch;
        let client = Client::start(
            launch.api,
            &Start {
                data_dir: &launch.data_dir,
                version_dir: launch.version.located.version_dir.as_deref(),
                fixture: launch.fixture.as_deref(),
                display_hz,
                wake: self.wake,
                handoff: None,
                channel: launch.channel.as_deref(),
            },
        )?;
        #[cfg_attr(not(target_os = "macos"), expect(unused_mut, reason = "macOS samples"))]
        let mut translator = Translator::new(window.inner_size(), window.scale_factor());
        #[cfg(target_os = "macos")]
        let (surface, ticks) = {
            let surface = crate::macos::Surface::new(&window).ok_or("the window has no view")?;
            if crate::macos::pointer_now(&window).is_some() {
                translator.sample_while_held();
            }
            let proxy = self.proxy.clone();
            let link = crate::macos::DisplayLink::new(&surface, display_hz, move || {
                let _ = proxy.send_event(UserEvent::Tick);
            });
            (surface, link.map_or(Ticks::Redraw, Ticks::Link))
        };
        #[cfg(not(target_os = "macos"))]
        let (surface, ticks) = ((), Ticks::Redraw);
        let mut running = Running {
            client,
            ticks,
            surface,
            fullscreen: false,
            window,
            translator,
            clipboard: Clipboard::default(),
            hz: display_hz,
            timer: None,
        };
        attach(
            &mut running.client,
            &running.window,
            &running.translator,
            &running.surface,
        )?;
        running.resume();
        Ok(running)
    }

    /// Asks the client for a frame, carries out its requests and schedules the next frame. A
    /// swap the client asks for runs after its requests are drained, between frames.
    fn frame(&mut self, event_loop: &ActiveEventLoop) {
        let now = self.clock.now();
        let Some(running) = &mut self.running else {
            return;
        };
        let (launch, wake_cell, swapper) = (&self.launch, self.wake, &mut self.swapper);
        running.sample_pointer();
        let wake = running.client.frame(now);
        let mut result = running.swap(launch, wake_cell, |libraries, client| {
            swapper.after_frame(libraries, client, now)
        });
        let mut asked = None;
        while result.is_ok()
            && asked.is_none()
            && let Some(request) = running.client.next_request()
        {
            match carry_out(Some(&running.window), &mut running.clipboard, request) {
                Outcome::Done => {}
                Outcome::Paste(text) => running.client.paste(&text),
                Outcome::Quit => event_loop.exit(),
                Outcome::Swap(commit) => asked = Some(Kind::Swap(commit)),
                Outcome::Reload => asked = Some(Kind::Reload),
            }
        }
        if let (Ok(()), Some(kind)) = (&result, asked) {
            result = running.swap(launch, wake_cell, |libraries, client| {
                swapper.request(libraries, client, kind, now)
            });
        }
        if let Err(error) = result {
            // No client runs: close the window rather than send events to none.
            self.error = Some(error);
            self.running = None;
            event_loop.exit();
            return;
        }
        if running.client.failed() {
            self.error = Some("the library failed; its error log says why".into());
            event_loop.exit();
            return;
        }
        if wake.hz > 0.0 && (wake.hz - running.hz).abs() > 0.01 {
            running.hz = wake.hz;
            #[cfg(target_os = "macos")]
            if let Ticks::Link(link) = &mut running.ticks {
                link.set_rate(wake.hz);
            }
        }
        // A version on trial is asked for frames throughout, so that its trial measures drawing.
        let plan = if self.swapper.on_trial() {
            Plan::Run
        } else {
            plan(wake, now, running.hz)
        };
        match plan {
            Plan::Run => running.set_ticking(true),
            Plan::Pause => running.set_ticking(false),
            Plan::PauseUntil(at) => {
                running.set_ticking(false);
                running.timer = Some(at);
            }
        }
    }
}

impl Running {
    /// Runs `f` with the swap's calls on this window and its client.
    fn swap<R>(
        &mut self,
        launch: &Launch,
        wake: &'static WakeCell,
        f: impl FnOnce(&mut dyn Library<Loaded = LoadedLibrary, Client = Client>, &mut Client) -> R,
    ) -> R {
        let Running {
            client,
            window,
            translator,
            surface,
            ..
        } = self;
        let display_hz = display_hz(window);
        let mut libraries = Libraries {
            validator: &launch.validator,
            data_dir: &launch.data_dir,
            fixture: launch.fixture.as_deref(),
            display_hz,
            wake,
            channel: launch.channel.as_deref(),
            check_commit: false,
            attach: |client: &mut Client| attach(client, window, translator, surface),
        };
        f(&mut libraries, client)
    }

    /// Starts the ticks again: after an input, a wake or the timer.
    fn resume(&mut self) {
        self.timer = None;
        self.set_ticking(true);
    }

    fn set_ticking(&mut self, on: bool) {
        match &mut self.ticks {
            #[cfg(target_os = "macos")]
            Ticks::Link(link) => link.set_running(on),
            Ticks::Redraw => {
                if on {
                    self.window.request_redraw();
                }
            }
        }
    }

    /// While a mouse button is held, tells the client where the pointer is now, as the system
    /// has it: before each frame, so the frame draws a dragged card under the cursor, and on
    /// each move event.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(clippy::unused_self, reason = "macOS only")
    )]
    fn sample_pointer(&mut self) {
        #[cfg(target_os = "macos")]
        if let Some(position) = crate::macos::pointer_now(&self.window)
            && let Some(event) = self.translator.sampled(position)
        {
            self.client.send(event);
        }
    }

    fn toggle_fullscreen(&mut self) {
        let on = !self.fullscreen;
        // On macOS the window grows over the display and hides the menu bar and the Dock, as
        // the developer host does, rather than moving to a fullscreen Space, where the display
        // link's timestamps skipped on a ProMotion display.
        #[cfg(target_os = "macos")]
        {
            use winit::platform::macos::WindowExtMacOS;
            self.window.set_simple_fullscreen(on);
            self.fullscreen = self.window.simple_fullscreen();
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.window
                .set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
            self.fullscreen = self.window.fullscreen().is_some();
        }
    }
}

/// Gives `client` the window at its current size and scale.
#[cfg_attr(
    not(target_os = "macos"),
    expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "on macOS Layer owns a Retained<CAMetalLayer>"
    )
)]
fn attach(
    client: &mut Client,
    window: &Window,
    translator: &Translator,
    layer: &Layer,
) -> Result<(), String> {
    let _ = (window, layer);
    let size = translator.size();
    let scale = translator.scale();
    #[cfg(target_os = "macos")]
    let (kind, handles) = {
        layer.fit(scale);
        (
            crate::ffi::BERYL_WINDOW_APPKIT_VIEW,
            (layer.layer(), std::ptr::null_mut()),
        )
    };
    #[cfg(windows)]
    let (kind, handles) = (
        crate::ffi::BERYL_WINDOW_WIN32,
        crate::windows::handles(window).ok_or("the window has no Win32 handle")?,
    );
    #[cfg(target_os = "linux")]
    let (kind, handles) =
        crate::linux::handles(window).ok_or("the window has no X11 or Wayland handle")?;
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    let (kind, handles): (u32, _) = (u32::MAX, (std::ptr::null_mut(), std::ptr::null_mut()));
    // SAFETY: the layer or window lives in `Running` beside the client, which closes first.
    #[expect(unsafe_code, reason = "handing the library the window")]
    unsafe {
        client.surface_window(
            kind,
            handles,
            (size.width.max(1), size.height.max(1)),
            scale as f32,
        )
    }
}

/// The display's highest refresh rate in frames a second, or 60 where it is unknown.
fn display_hz(window: &Window) -> f32 {
    let millihertz = window.current_monitor().and_then(|monitor| {
        monitor
            .video_modes()
            .map(|mode| mode.refresh_rate_millihertz())
            .max()
            .or_else(|| monitor.refresh_rate_millihertz())
    });
    millihertz.unwrap_or(60_000) as f32 / 1000.0
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(running) = &mut self.running {
            running.client.lifecycle(BERYL_RESUMED);
            running.resume();
            return;
        }
        match self.open(event_loop) {
            Ok(running) => self.running = Some(running),
            Err(error) => {
                self.error = Some(error);
                event_loop.exit();
            }
        }
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(running) = &mut self.running {
            running.client.lifecycle(BERYL_SUSPENDED);
        }
    }

    fn memory_warning(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(running) = &mut self.running {
            running.client.lifecycle(BERYL_LOW_MEMORY);
            running.resume();
        }
    }

    /// winit calls this as the event loop ends, and on macOS from `applicationWillTerminate:`
    /// after Cmd+Q, after which the process ends without `run_app` returning. Closing the
    /// client here writes its frame log.
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.running = None;
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Tick => self.frame(event_loop),
            UserEvent::Wake => {
                if let Some(running) = &mut self.running {
                    running.resume();
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::RedrawRequested) {
            if self
                .running
                .as_ref()
                .is_some_and(|running| matches!(running.ticks, Ticks::Redraw))
            {
                self.frame(event_loop);
            }
            return;
        }
        let Some(running) = &mut self.running else {
            return;
        };
        let events: Vec<Event> = match &event {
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
                if is_fullscreen_key(*physical_key, running.translator.modifiers()) {
                    if *state == ElementState::Pressed && !repeat {
                        running.toggle_fullscreen();
                    }
                    return;
                }
                let key = running.translator.key(*physical_key, *state, *repeat);
                let typed = running.translator.typed(text.as_deref(), *state);
                key.into_iter().chain(typed).collect()
            }
            _ => running
                .translator
                .window_event(&event)
                .into_iter()
                .collect(),
        };
        let moved = matches!(event, WindowEvent::CursorMoved { .. });
        if events.is_empty() && !moved {
            return;
        }
        for event in events {
            if event == Event::Surface {
                let Running {
                    client,
                    window,
                    translator,
                    surface,
                    ..
                } = running;
                if let Err(error) = attach(client, window, translator, surface) {
                    eprintln!("{error}");
                }
            } else {
                running.client.send(event);
            }
        }
        if moved {
            running.sample_pointer();
        }
        running.resume();
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = self.clock.now();
        let Some(running) = &mut self.running else {
            return;
        };
        let flow = match running.timer {
            Some(at) if at <= now => {
                running.resume();
                ControlFlow::Wait
            }
            Some(at) => ControlFlow::WaitUntil(self.clock.instant(at)),
            None => ControlFlow::Wait,
        };
        event_loop.set_control_flow(flow);
    }
}

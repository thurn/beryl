//! Reads game controllers on a dedicated thread and forwards events through the window loop.
//!
//! Supported desktop runs use `gilrs` (`GilrsSource`); Linux has no controller source. Tests
//! inject a fake `PadSource` and `PadClock` so button presses, stick quantisation, direction
//! repeats, right-stick scrolling and disconnects are verified deterministically without hardware.

use std::collections::HashMap;
#[cfg(any(target_os = "macos", windows))]
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::ffi::VellumPadTuning as Pad;
use crate::pad_math::{self, Direction, Held};

mod event;
pub use event::{NavPhase, PadButton, PadDirection, PadEvent, PadMove, PadStick};

type SendPad<'a> = dyn Fn(PadEvent) -> bool + 'a;

pub const DEFAULT_TUNING: Pad = Pad {
    dead_zone: 0.35,
    hysteresis: 0.1,
    repeat_delay_ms: 400,
    repeat_interval_ms: 110,
};

/// Maximum time the controller thread blocks while idle so shutdown checks `stop` promptly.
const IDLE_POLL_MS: u64 = 50;

/// Interval between right-stick scroll events while the stick is held past the dead zone.
const SCROLL_TICK_MS: u64 = 16;

/// Logical points scrolled per second when the right stick is pushed all the way to the edge.
const SCROLL_POINTS_PER_SECOND: f32 = 480.0;

/// Identifies one connected controller within a `PadSource`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct PadId(pub usize);

/// One stick axis on a controller, in `-1.0..=1.0` with positive `Y` up and positive `X` right.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(
    not(any(target_os = "macos", windows)),
    allow(dead_code, reason = "Linux has no gilrs source")
)]
pub enum PadAxis {
    LeftX,
    LeftY,
    RightX,
    RightY,
}

/// One raw event from a controller backend (`GilrsSource` in production, a fake in tests).
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(
    not(any(target_os = "macos", windows)),
    allow(dead_code, reason = "Linux has no gilrs source")
)]
pub enum RawPadEvent {
    Connected(PadId),
    Disconnected(PadId),
    ButtonDown(PadId, PadButton),
    ButtonUp(PadId, PadButton),
    AxisChanged(PadId, PadAxis, f32),
}

/// Where the gamepad thread reads raw controller events.
pub trait PadSource {
    /// Blocks for at most `timeout` waiting for the next event. Returns `None` when `timeout`
    /// elapses with no event.
    fn next_event(&mut self, timeout: Duration) -> Option<RawPadEvent>;
}

/// Monotonic millisecond clock used for repeat schedules and right-stick scrolling.
pub trait PadClock: Send + 'static {
    fn now_ms(&self) -> u64;
}

/// Production clock backed by `std::time::Instant`.
struct SystemClock {
    started: Instant,
}

impl SystemClock {
    fn new() -> Self {
        Self {
            started: Instant::now(),
        }
    }
}

impl PadClock for SystemClock {
    fn now_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }
}

/// Production `PadSource` backed by `gilrs`.
#[cfg(any(target_os = "macos", windows))]
struct GilrsSource {
    gilrs: gilrs::Gilrs,
    pending: VecDeque<RawPadEvent>,
}

#[cfg(any(target_os = "macos", windows))]
impl GilrsSource {
    fn new() -> Result<Self, String> {
        let gilrs = gilrs::Gilrs::new().map_err(|error| format!("gilrs init failed: {error}"))?;
        let mut pending = VecDeque::new();
        for (id, gamepad) in gilrs.gamepads() {
            if gamepad.is_connected() {
                pending.push_back(RawPadEvent::Connected(PadId(usize::from(id))));
            }
        }
        Ok(Self { gilrs, pending })
    }
}

#[cfg(any(target_os = "macos", windows))]
impl PadSource for GilrsSource {
    fn next_event(&mut self, timeout: Duration) -> Option<RawPadEvent> {
        if let Some(event) = self.pending.pop_front() {
            return Some(event);
        }
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let event = self.gilrs.next_event_blocking(Some(remaining))?;
            if let Some(raw) = translate_gilrs(event) {
                return Some(raw);
            }
            if Instant::now() >= deadline {
                return None;
            }
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
fn translate_gilrs(event: gilrs::Event) -> Option<RawPadEvent> {
    let id = PadId(usize::from(event.id));
    match event.event {
        gilrs::EventType::Connected => Some(RawPadEvent::Connected(id)),
        gilrs::EventType::Disconnected => Some(RawPadEvent::Disconnected(id)),
        gilrs::EventType::ButtonPressed(button, _) => {
            Some(RawPadEvent::ButtonDown(id, map_button(button)?))
        }
        gilrs::EventType::ButtonReleased(button, _) => {
            Some(RawPadEvent::ButtonUp(id, map_button(button)?))
        }
        gilrs::EventType::AxisChanged(axis, value, _) => {
            Some(RawPadEvent::AxisChanged(id, map_axis(axis)?, value))
        }
        _ => None,
    }
}

#[cfg(any(target_os = "macos", windows))]
fn map_button(button: gilrs::Button) -> Option<PadButton> {
    Some(match button {
        gilrs::Button::South => PadButton::South,
        gilrs::Button::East => PadButton::East,
        gilrs::Button::West => PadButton::West,
        gilrs::Button::North => PadButton::North,
        // gilrs names the bumpers LeftTrigger/RightTrigger and the triggers *2.
        gilrs::Button::LeftTrigger => PadButton::LeftShoulder,
        gilrs::Button::RightTrigger => PadButton::RightShoulder,
        gilrs::Button::LeftTrigger2 => PadButton::LeftTrigger,
        gilrs::Button::RightTrigger2 => PadButton::RightTrigger,
        gilrs::Button::Start => PadButton::Start,
        gilrs::Button::Select => PadButton::Select,
        gilrs::Button::DPadUp => PadButton::DPadUp,
        gilrs::Button::DPadDown => PadButton::DPadDown,
        gilrs::Button::DPadLeft => PadButton::DPadLeft,
        gilrs::Button::DPadRight => PadButton::DPadRight,
        gilrs::Button::LeftThumb => PadButton::LeftStick,
        gilrs::Button::RightThumb => PadButton::RightStick,
        gilrs::Button::C | gilrs::Button::Z | gilrs::Button::Mode | gilrs::Button::Unknown => {
            return None;
        }
    })
}

#[cfg(any(target_os = "macos", windows))]
fn map_axis(axis: gilrs::Axis) -> Option<PadAxis> {
    Some(match axis {
        gilrs::Axis::LeftStickX => PadAxis::LeftX,
        gilrs::Axis::LeftStickY => PadAxis::LeftY,
        gilrs::Axis::RightStickX => PadAxis::RightX,
        gilrs::Axis::RightStickY => PadAxis::RightY,
        _ => return None,
    })
}

#[cfg(not(any(target_os = "macos", windows)))]
struct NoPadSource;

#[cfg(not(any(target_os = "macos", windows)))]
impl PadSource for NoPadSource {
    fn next_event(&mut self, _timeout: Duration) -> Option<RawPadEvent> {
        None
    }
}

/// The running controller reader thread. Dropping it stops and joins the thread.
pub struct Gamepad {
    stop: Arc<AtomicBool>,
    focused: Arc<AtomicBool>,
    pad: Arc<Mutex<Pad>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Gamepad {
    /// Starts the controller thread. On Linux, or if `gilrs` cannot initialize, the thread exits
    /// quietly without failing window startup.
    pub fn start(
        send: impl Fn(PadEvent) -> bool + Send + 'static,
        pad: Pad,
        focused: bool,
    ) -> Self {
        #[cfg(any(target_os = "macos", windows))]
        let source = GilrsSource::new;
        #[cfg(not(any(target_os = "macos", windows)))]
        let source =
            || -> Result<NoPadSource, String> { Err("no Linux controller backend".into()) };
        Self::start_with(send, pad, focused, SystemClock::new(), source)
    }

    /// Starts the controller thread with a caller-supplied `PadClock` and `PadSource` factory,
    /// used by tests to drive deterministic controller input.
    pub fn start_with<S, C>(
        send: impl Fn(PadEvent) -> bool + Send + 'static,
        pad: Pad,
        focused: bool,
        clock: C,
        make_source: impl FnOnce() -> Result<S, String> + Send + 'static,
    ) -> Self
    where
        S: PadSource,
        C: PadClock,
    {
        let stop = Arc::new(AtomicBool::new(false));
        let focused = Arc::new(AtomicBool::new(focused));
        let pad = Arc::new(Mutex::new(pad));
        let thread = std::thread::Builder::new()
            .name("vellum-gamepad".into())
            .spawn({
                let stop = Arc::clone(&stop);
                let focused = Arc::clone(&focused);
                let pad = Arc::clone(&pad);
                move || {
                    let Ok(mut source) = make_source() else {
                        return;
                    };
                    run_loop(&mut source, &clock, &send, &stop, &focused, &pad);
                }
            })
            .inspect_err(|error| {
                eprintln!("vellum: the controller reader could not start: {error}");
            })
            .ok();
        Self {
            stop,
            focused,
            pad,
            thread,
        }
    }

    /// Tells the controller thread whether the host window is focused. While unfocused, pad
    /// events are ignored and active repeats are cleared.
    pub fn set_focused(&self, focused: bool) {
        self.focused.store(focused, Ordering::Release);
    }

    /// Updates the stick dead-zone and repeat tuning used by the controller thread.
    pub fn set_pad(&self, pad: Pad) {
        if let Ok(mut guard) = self.pad.lock() {
            *guard = pad;
        }
    }
}

impl Drop for Gamepad {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Per-controller state tracked on the gamepad thread.
#[derive(Default)]
struct PadState {
    connected: bool,
    held_buttons: Vec<PadButton>,
    dpad_pressed: Vec<Direction>,
    dpad_held: Option<(Held, u64)>,
    left_x: f32,
    left_y: f32,
    stick_held: Option<(Held, u64)>,
    right_y: f32,
    last_scroll_ms: Option<u64>,
}

fn run_loop<S: PadSource, C: PadClock>(
    source: &mut S,
    clock: &C,
    send: &SendPad<'_>,
    stop: &AtomicBool,
    focused: &AtomicBool,
    pad_lock: &Mutex<Pad>,
) {
    let mut pads: HashMap<PadId, PadState> = HashMap::new();
    let mut was_focused = focused.load(Ordering::Acquire);

    while !stop.load(Ordering::Acquire) {
        let tuning = pad_lock.lock().map_or(DEFAULT_TUNING, |guard| *guard);
        let now_ms = clock.now_ms();
        let is_focused = focused.load(Ordering::Acquire);
        if was_focused && !is_focused {
            clear_active_holds(&mut pads);
        }
        was_focused = is_focused;

        let timeout = next_timeout(&pads, &tuning, now_ms, is_focused);
        let raw = source.next_event(timeout);
        if stop.load(Ordering::Acquire) {
            break;
        }

        let now_ms = clock.now_ms();
        let is_focused = focused.load(Ordering::Acquire);
        if was_focused && !is_focused {
            clear_active_holds(&mut pads);
        }
        was_focused = is_focused;

        if is_focused && !advance_timers(&mut pads, &tuning, now_ms, send) {
            break;
        }
        if let Some(event) = raw
            && !handle_event(&mut pads, &tuning, now_ms, is_focused, event, send)
        {
            break;
        }
    }
}

fn clear_active_holds(pads: &mut HashMap<PadId, PadState>) {
    for state in pads.values_mut() {
        state.dpad_held = None;
        state.stick_held = None;
        state.last_scroll_ms = None;
    }
}

fn advance_timers(
    pads: &mut HashMap<PadId, PadState>,
    tuning: &Pad,
    now_ms: u64,
    send: &SendPad<'_>,
) -> bool {
    for state in pads.values_mut() {
        for (stick, slot) in [
            (PadStick::DPad, &mut state.dpad_held),
            (PadStick::LeftStick, &mut state.stick_held),
        ] {
            if let Some((held, last_ms)) = slot {
                let repeats = held.due(tuning, *last_ms, now_ms);
                *last_ms = now_ms;
                for _ in 0..repeats {
                    let event = PadEvent::Move(PadMove {
                        stick,
                        direction: pad_direction(held.direction),
                        phase: NavPhase::Repeat,
                    });
                    if !send(event) {
                        return false;
                    }
                }
            }
        }
        if let Some(last_ms) = state.last_scroll_ms {
            let dt_ms = now_ms.saturating_sub(last_ms);
            if dt_ms >= SCROLL_TICK_MS {
                state.last_scroll_ms = Some(now_ms);
                let points = scroll_points(tuning, state.right_y, dt_ms);
                if points != 0.0 && !send(PadEvent::Scroll(points)) {
                    return false;
                }
            }
        }
    }
    true
}

fn handle_event(
    pads: &mut HashMap<PadId, PadState>,
    tuning: &Pad,
    now_ms: u64,
    focused: bool,
    event: RawPadEvent,
    send: &SendPad<'_>,
) -> bool {
    match event {
        RawPadEvent::Connected(id) => {
            let state = pads.entry(id).or_default();
            if !state.connected {
                state.connected = true;
                if focused {
                    return send(PadEvent::Connected);
                }
            }
            true
        }
        RawPadEvent::Disconnected(id) => handle_disconnect(pads, id, focused, send),
        RawPadEvent::ButtonDown(id, button) => {
            handle_button_down(pads, id, button, now_ms, focused, send)
        }
        RawPadEvent::ButtonUp(id, button) => {
            handle_button_up(pads, id, button, now_ms, focused, send)
        }
        RawPadEvent::AxisChanged(id, axis, value) => {
            handle_axis(pads, id, axis, value, tuning, now_ms, focused, send)
        }
    }
}

fn handle_disconnect(
    pads: &mut HashMap<PadId, PadState>,
    id: PadId,
    focused: bool,
    send: &SendPad<'_>,
) -> bool {
    let Some(mut state) = pads.remove(&id) else {
        return true;
    };
    if !focused {
        return true;
    }
    for button in state.held_buttons.drain(..) {
        if !send(PadEvent::Up(button)) {
            return false;
        }
    }
    for (stick, slot) in [
        (PadStick::DPad, state.dpad_held.take()),
        (PadStick::LeftStick, state.stick_held.take()),
    ] {
        if let Some((held, _)) = slot {
            let up = PadEvent::Move(PadMove {
                stick,
                direction: pad_direction(held.direction),
                phase: NavPhase::Up,
            });
            if !send(up) {
                return false;
            }
        }
    }
    send(PadEvent::Disconnected)
}

fn handle_button_down(
    pads: &mut HashMap<PadId, PadState>,
    id: PadId,
    button: PadButton,
    now_ms: u64,
    focused: bool,
    send: &SendPad<'_>,
) -> bool {
    let state = pads.entry(id).or_default();
    state.connected = true;
    if let Some(dir) = dpad_direction(button) {
        if !state.dpad_pressed.contains(&dir) {
            state.dpad_pressed.push(dir);
        }
        if !focused {
            return true;
        }
        if let Some((prev, _)) = state.dpad_held {
            if prev.direction == dir {
                return true;
            }
            let up = PadEvent::Move(PadMove {
                stick: PadStick::DPad,
                direction: pad_direction(prev.direction),
                phase: NavPhase::Up,
            });
            if !send(up) {
                return false;
            }
        }
        state.dpad_held = Some((Held::new(dir, now_ms), now_ms));
        send(PadEvent::Move(PadMove {
            stick: PadStick::DPad,
            direction: pad_direction(dir),
            phase: NavPhase::Down,
        }))
    } else {
        if state.held_buttons.contains(&button) {
            return true;
        }
        state.held_buttons.push(button);
        if focused {
            send(PadEvent::Down(button))
        } else {
            true
        }
    }
}

fn handle_button_up(
    pads: &mut HashMap<PadId, PadState>,
    id: PadId,
    button: PadButton,
    now_ms: u64,
    focused: bool,
    send: &SendPad<'_>,
) -> bool {
    let Some(state) = pads.get_mut(&id) else {
        return true;
    };
    if let Some(dir) = dpad_direction(button) {
        state.dpad_pressed.retain(|pressed| *pressed != dir);
        if state
            .dpad_held
            .is_some_and(|(held, _)| held.direction == dir)
        {
            state.dpad_held = None;
            if !focused {
                return true;
            }
            let up = PadEvent::Move(PadMove {
                stick: PadStick::DPad,
                direction: pad_direction(dir),
                phase: NavPhase::Up,
            });
            if !send(up) {
                return false;
            }
            if let Some(&next_dir) = state.dpad_pressed.last() {
                state.dpad_held = Some((Held::new(next_dir, now_ms), now_ms));
                return send(PadEvent::Move(PadMove {
                    stick: PadStick::DPad,
                    direction: pad_direction(next_dir),
                    phase: NavPhase::Down,
                }));
            }
        }
        true
    } else {
        let was_held = state.held_buttons.contains(&button);
        state.held_buttons.retain(|held| *held != button);
        if was_held && focused {
            send(PadEvent::Up(button))
        } else {
            true
        }
    }
}

#[expect(clippy::too_many_arguments)]
fn handle_axis(
    pads: &mut HashMap<PadId, PadState>,
    id: PadId,
    axis: PadAxis,
    value: f32,
    tuning: &Pad,
    now_ms: u64,
    focused: bool,
    send: &SendPad<'_>,
) -> bool {
    let state = pads.entry(id).or_default();
    state.connected = true;
    match axis {
        PadAxis::LeftX => {
            state.left_x = value;
            update_left_stick(state, tuning, now_ms, focused, send)
        }
        PadAxis::LeftY => {
            state.left_y = value;
            update_left_stick(state, tuning, now_ms, focused, send)
        }
        PadAxis::RightX => true,
        PadAxis::RightY => {
            state.right_y = value;
            if value.abs() >= tuning.dead_zone && focused {
                state.last_scroll_ms.get_or_insert(now_ms);
            } else {
                state.last_scroll_ms = None;
            }
            true
        }
    }
}

fn update_left_stick(
    state: &mut PadState,
    tuning: &Pad,
    now_ms: u64,
    focused: bool,
    send: &SendPad<'_>,
) -> bool {
    let current = state.stick_held.map(|(held, _)| held.direction);
    let next = pad_math::quantise(tuning, current, state.left_x, state.left_y);
    if next == current {
        return true;
    }
    if let Some((prev, _)) = state.stick_held.take()
        && focused
        && !send(PadEvent::Move(PadMove {
            stick: PadStick::LeftStick,
            direction: pad_direction(prev.direction),
            phase: NavPhase::Up,
        }))
    {
        return false;
    }
    if let Some(dir) = next
        && focused
    {
        state.stick_held = Some((Held::new(dir, now_ms), now_ms));
        return send(PadEvent::Move(PadMove {
            stick: PadStick::LeftStick,
            direction: pad_direction(dir),
            phase: NavPhase::Down,
        }));
    }
    true
}

fn next_timeout(
    pads: &HashMap<PadId, PadState>,
    tuning: &Pad,
    now_ms: u64,
    focused: bool,
) -> Duration {
    let mut min_ms = IDLE_POLL_MS;
    if focused {
        for state in pads.values() {
            for (held, _) in [state.dpad_held, state.stick_held].into_iter().flatten() {
                let wait = next_repeat_ms(&held, tuning, now_ms).saturating_sub(now_ms);
                min_ms = min_ms.min(wait);
            }
            if let Some(last_ms) = state.last_scroll_ms {
                let wait = last_ms
                    .saturating_add(SCROLL_TICK_MS)
                    .saturating_sub(now_ms);
                min_ms = min_ms.min(wait);
            }
        }
    }
    Duration::from_millis(min_ms)
}

fn next_repeat_ms(held: &Held, tuning: &Pad, now_ms: u64) -> u64 {
    let first = held.started_ms.saturating_add(tuning.repeat_delay_ms);
    if now_ms < first {
        return first;
    }
    let interval = tuning.repeat_interval_ms.max(1);
    let elapsed = now_ms - first;
    let next_index = elapsed / interval + 1;
    first.saturating_add(next_index.saturating_mul(interval))
}

fn scroll_points(tuning: &Pad, right_y: f32, dt_ms: u64) -> f32 {
    let magnitude = right_y.abs();
    if magnitude < tuning.dead_zone {
        return 0.0;
    }
    let span = (1.0 - tuning.dead_zone).max(f32::EPSILON);
    let strength = ((magnitude - tuning.dead_zone) / span).clamp(0.0, 1.0);
    // Positive `right_y` is stick up (scroll toward start -> negative points); negative `right_y`
    // is stick down (scroll toward end -> positive points).
    let direction = -right_y.signum();
    direction * strength * SCROLL_POINTS_PER_SECOND * (dt_ms as f32 / 1000.0)
}

fn dpad_direction(button: PadButton) -> Option<Direction> {
    Some(match button {
        PadButton::DPadUp => Direction::Up,
        PadButton::DPadDown => Direction::Down,
        PadButton::DPadLeft => Direction::Left,
        PadButton::DPadRight => Direction::Right,
        _ => return None,
    })
}

fn pad_direction(direction: Direction) -> PadDirection {
    match direction {
        Direction::Up => PadDirection::Up,
        Direction::Down => PadDirection::Down,
        Direction::Left => PadDirection::Left,
        Direction::Right => PadDirection::Right,
    }
}

#[cfg(test)]
mod tests;

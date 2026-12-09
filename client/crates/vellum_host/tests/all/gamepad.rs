//! Deterministic host tests for controller reading (`vellum_host::gamepad`) and window focus
//! release (`vellum_host::focus`). Feeds synthetic raw events through `PadSource` with a fake
//! clock and checks the `Input`s delivered through `Inbox` and `Focus`.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use app_client::Input;
use kit_base::data::input::Pad;
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{
    Key, KeyCode, KeyPhase, Modifiers, NavPhase, PadButton, PadDirection, PadEvent, PadMove,
    PadStick,
};
use vellum_host::Inbox;
use vellum_host::focus::Focus;
use vellum_host::gamepad::{Gamepad, PadAxis, PadClock, PadId, PadSource, RawPadEvent};

const PAD: Pad = Pad {
    dead_zone: 0.35,
    hysteresis: 0.10,
    repeat_delay_ms: 400,
    repeat_interval_ms: 110,
};

struct FakeClock(Arc<AtomicU64>);

impl PadClock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::Acquire)
    }
}

enum Step {
    Event(RawPadEvent),
    Advance(u64),
    Fence(Sender<()>),
}

struct Queue {
    steps: VecDeque<Step>,
    closed: bool,
}

struct FakeSource {
    queue: Arc<(Mutex<Queue>, Condvar)>,
    clock: Arc<AtomicU64>,
}

impl PadSource for FakeSource {
    fn next_event(&mut self, _timeout: Duration) -> Option<RawPadEvent> {
        let (lock, cvar) = &*self.queue;
        let mut queue = lock.lock().expect("queue lock");
        loop {
            if let Some(step) = queue.steps.pop_front() {
                match step {
                    Step::Event(event) => return Some(event),
                    Step::Advance(ms) => {
                        self.clock.fetch_add(ms, Ordering::AcqRel);
                        return None;
                    }
                    Step::Fence(done) => {
                        let _ = done.send(());
                        continue;
                    }
                }
            }
            if queue.closed {
                return None;
            }
            let (guard, timed_out) = cvar
                .wait_timeout(queue, Duration::from_millis(5))
                .expect("queue wait");
            queue = guard;
            if timed_out.timed_out() && queue.steps.is_empty() {
                return None;
            }
        }
    }
}

struct Harness {
    gamepad: Option<Gamepad>,
    queue: Arc<(Mutex<Queue>, Condvar)>,
    rx: Receiver<Input>,
}

impl Harness {
    fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let inbox = Inbox::new(tx, || true);
        let clock = Arc::new(AtomicU64::new(0));
        let queue = Arc::new((
            Mutex::new(Queue {
                steps: VecDeque::new(),
                closed: false,
            }),
            Condvar::new(),
        ));
        let source_queue = Arc::clone(&queue);
        let source_clock = Arc::clone(&clock);
        let gamepad = Gamepad::start_with(inbox, PAD, FakeClock(clock), move || {
            Ok(FakeSource {
                queue: source_queue,
                clock: source_clock,
            })
        });
        Self {
            gamepad: Some(gamepad),
            queue,
            rx,
        }
    }

    fn push(&self, step: Step) {
        let (lock, cvar) = &*self.queue;
        let mut queue = lock.lock().expect("queue lock");
        queue.steps.push_back(step);
        cvar.notify_one();
    }

    fn send(&self, event: RawPadEvent) {
        self.push(Step::Event(event));
    }

    fn advance(&self, ms: u64) {
        self.push(Step::Advance(ms));
    }

    fn sync(&self) {
        let (tx, rx) = mpsc::channel();
        self.push(Step::Fence(tx));
        rx.recv_timeout(Duration::from_secs(2))
            .expect("gamepad thread synced");
    }

    fn drain_pad(&self) -> Vec<PadEvent> {
        self.sync();
        let mut out = Vec::new();
        while let Ok(input) = self.rx.try_recv() {
            if let Input::Device(DeviceInput::Pad(event)) = input {
                out.push(event);
            }
        }
        out
    }

    fn set_focused(&self, focused: bool) {
        if let Some(gamepad) = &self.gamepad {
            gamepad.set_focused(focused);
        }
        self.advance(0);
        self.sync();
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        {
            let (lock, cvar) = &*self.queue;
            let mut queue = lock.lock().expect("queue lock");
            queue.closed = true;
            cvar.notify_all();
        }
        self.gamepad.take();
    }
}

fn moved(stick: PadStick, direction: PadDirection, phase: NavPhase) -> PadEvent {
    PadEvent::Move(PadMove {
        stick,
        direction,
        phase,
    })
}

#[test]
fn buttons_and_dpad_repeats_on_fake_clock() {
    let harness = Harness::new();
    let pad = PadId(0);

    harness.send(RawPadEvent::Connected(pad));
    harness.send(RawPadEvent::ButtonDown(pad, PadButton::South));
    harness.send(RawPadEvent::ButtonUp(pad, PadButton::South));
    harness.send(RawPadEvent::ButtonDown(pad, PadButton::DPadRight));
    // Before repeat_delay_ms (400 ms): no repeat yet.
    harness.advance(399);
    // At 400 ms: first repeat.
    harness.advance(1);
    // At 620 ms (+220 ms = 2 * repeat_interval_ms): two more repeats.
    harness.advance(220);
    harness.send(RawPadEvent::ButtonUp(pad, PadButton::DPadRight));
    // After release: advancing the clock produces no further repeats.
    harness.advance(500);

    assert_eq!(
        harness.drain_pad(),
        vec![
            PadEvent::Connected,
            PadEvent::Down(PadButton::South),
            PadEvent::Up(PadButton::South),
            moved(PadStick::DPad, PadDirection::Right, NavPhase::Down),
            moved(PadStick::DPad, PadDirection::Right, NavPhase::Repeat),
            moved(PadStick::DPad, PadDirection::Right, NavPhase::Repeat),
            moved(PadStick::DPad, PadDirection::Right, NavPhase::Repeat),
            moved(PadStick::DPad, PadDirection::Right, NavPhase::Up),
        ]
    );
}

#[test]
fn left_stick_quantises_repeats_and_right_stick_scrolls() {
    let harness = Harness::new();
    let pad = PadId(0);

    // Inside dead zone: nothing sent.
    harness.send(RawPadEvent::AxisChanged(pad, PadAxis::LeftX, 0.2));
    // Past dead zone: Down.
    harness.send(RawPadEvent::AxisChanged(pad, PadAxis::LeftX, -0.8));
    // First repeat at 400 ms.
    harness.advance(400);
    // Back inside dead_zone - hysteresis (0.25): Up.
    harness.send(RawPadEvent::AxisChanged(pad, PadAxis::LeftX, -0.1));

    // Right stick pushed down (-1.0) scrolls toward the end (positive points).
    harness.send(RawPadEvent::AxisChanged(pad, PadAxis::RightY, -1.0));
    harness.advance(100);
    // Right stick pushed up (+1.0) scrolls toward the start (negative points).
    harness.send(RawPadEvent::AxisChanged(pad, PadAxis::RightY, 1.0));
    harness.advance(100);
    // Return to centre: stops scrolling.
    harness.send(RawPadEvent::AxisChanged(pad, PadAxis::RightY, 0.0));
    harness.advance(200);

    let events = harness.drain_pad();
    assert_eq!(
        events[..3],
        [
            moved(PadStick::LeftStick, PadDirection::Left, NavPhase::Down),
            moved(PadStick::LeftStick, PadDirection::Left, NavPhase::Repeat),
            moved(PadStick::LeftStick, PadDirection::Left, NavPhase::Up),
        ]
    );
    assert_eq!(events.len(), 5);
    match (events[3], events[4]) {
        (PadEvent::Scroll(down), PadEvent::Scroll(up)) => {
            assert!(down > 0.0, "stick down should scroll positively: {down}");
            assert!(up < 0.0, "stick up should scroll negatively: {up}");
            assert!(
                (down + up).abs() < 1e-3,
                "symmetric deflection: {down} vs {up}"
            );
        }
        other => panic!("expected two scroll events, got {other:?}"),
    }
}

#[test]
fn disconnect_releases_held_buttons_and_directions_for_that_pad() {
    let harness = Harness::new();
    let pad_a = PadId(0);
    let pad_b = PadId(1);

    harness.send(RawPadEvent::Connected(pad_a));
    harness.send(RawPadEvent::Connected(pad_b));
    harness.send(RawPadEvent::ButtonDown(pad_a, PadButton::LeftTrigger));
    harness.send(RawPadEvent::ButtonDown(pad_a, PadButton::North));
    harness.send(RawPadEvent::AxisChanged(pad_a, PadAxis::LeftY, 0.9));
    harness.send(RawPadEvent::ButtonDown(pad_b, PadButton::South));
    // Disconnect pad_a only: its held buttons and stick direction are released, then Disconnected.
    harness.send(RawPadEvent::Disconnected(pad_a));
    // pad_b is still connected and releases its button normally.
    harness.send(RawPadEvent::ButtonUp(pad_b, PadButton::South));

    assert_eq!(
        harness.drain_pad(),
        vec![
            PadEvent::Connected,
            PadEvent::Connected,
            PadEvent::Down(PadButton::LeftTrigger),
            PadEvent::Down(PadButton::North),
            moved(PadStick::LeftStick, PadDirection::Up, NavPhase::Down),
            PadEvent::Down(PadButton::South),
            PadEvent::Up(PadButton::LeftTrigger),
            PadEvent::Up(PadButton::North),
            moved(PadStick::LeftStick, PadDirection::Up, NavPhase::Up),
            PadEvent::Disconnected,
            PadEvent::Up(PadButton::South),
        ]
    );
}

#[test]
fn focus_loss_releases_held_keys_and_buttons_and_ignores_pad_while_unfocused() {
    let harness = Harness::new();
    let mut focus = Focus::new(true);
    let pad = PadId(0);

    // Hold a keyboard key and a controller button + stick direction while focused.
    let key_down = Input::Device(DeviceInput::Key(Key {
        code: KeyCode::Space,
        phase: KeyPhase::Down,
        modifiers: Modifiers::default(),
    }));
    focus.note_key(&key_down);

    harness.send(RawPadEvent::ButtonDown(pad, PadButton::East));
    harness.send(RawPadEvent::ButtonDown(pad, PadButton::DPadDown));
    for event in harness.drain_pad() {
        assert!(
            focus
                .accept(Input::Device(DeviceInput::Pad(event)))
                .is_some()
        );
    }

    // Losing focus releases the held key, button, and d-pad direction.
    harness.set_focused(false);
    let released = focus.set_focused(false);
    assert_eq!(
        released,
        vec![
            Input::Device(DeviceInput::Key(Key {
                code: KeyCode::Space,
                phase: KeyPhase::Up,
                modifiers: Modifiers::default(),
            })),
            Input::Device(DeviceInput::Pad(PadEvent::Up(PadButton::East))),
            Input::Device(DeviceInput::Pad(moved(
                PadStick::DPad,
                PadDirection::Down,
                NavPhase::Up,
            ))),
        ]
    );

    // While unfocused, pad events from the source are ignored and repeats do not fire.
    harness.send(RawPadEvent::ButtonDown(pad, PadButton::West));
    harness.advance(600);
    assert!(harness.drain_pad().is_empty());
    // Even an in-flight pad event arriving at Focus while unfocused is dropped.
    assert!(
        focus
            .accept(Input::Device(DeviceInput::Pad(PadEvent::Down(
                PadButton::North
            ))))
            .is_none()
    );

    // Regaining focus restores pad input.
    let _ = focus.set_focused(true);
    harness.set_focused(true);
    harness.send(RawPadEvent::ButtonDown(pad, PadButton::Start));
    harness.send(RawPadEvent::ButtonUp(pad, PadButton::Start));
    let resumed: Vec<PadEvent> = harness
        .drain_pad()
        .into_iter()
        .filter_map(
            |event| match focus.accept(Input::Device(DeviceInput::Pad(event))) {
                Some(Input::Device(DeviceInput::Pad(p))) => Some(p),
                _ => None,
            },
        )
        .collect();
    assert_eq!(
        resumed,
        vec![
            PadEvent::Down(PadButton::Start),
            PadEvent::Up(PadButton::Start),
        ]
    );
}

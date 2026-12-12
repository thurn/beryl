use super::*;
use std::sync::atomic::AtomicU64;

#[derive(Clone, Default)]
struct FakeClock(Arc<AtomicU64>);

impl PadClock for FakeClock {
    fn now_ms(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

struct FakeSource<'a> {
    steps: std::vec::IntoIter<(u64, Option<RawPadEvent>)>,
    clock: FakeClock,
    done: &'a AtomicBool,
}

impl PadSource for FakeSource<'_> {
    fn next_event(&mut self, _timeout: Duration) -> Option<RawPadEvent> {
        if let Some((time, event)) = self.steps.next() {
            self.clock.0.store(time, Ordering::Relaxed);
            return event;
        }
        self.done.store(true, Ordering::Release);
        None
    }
}

#[test]
fn forwards_buttons_directions_repeats_scroll_and_disconnect() {
    let id = PadId(1);
    let clock = FakeClock::default();
    let done = AtomicBool::new(false);
    let mut source = FakeSource {
        clock: clock.clone(),
        done: &done,
        steps: vec![
            (0, Some(RawPadEvent::Connected(id))),
            (0, Some(RawPadEvent::ButtonDown(id, PadButton::South))),
            (0, Some(RawPadEvent::AxisChanged(id, PadAxis::LeftX, 0.34))),
            (10, Some(RawPadEvent::AxisChanged(id, PadAxis::LeftX, 0.8))),
            (20, Some(RawPadEvent::AxisChanged(id, PadAxis::LeftX, 0.30))),
            (400, None),
            (410, None),
            (
                410,
                Some(RawPadEvent::AxisChanged(id, PadAxis::RightY, -1.0)),
            ),
            (426, None),
            (450, Some(RawPadEvent::Disconnected(id))),
        ]
        .into_iter(),
    };
    let events = Mutex::new(Vec::new());
    run_loop(
        &mut source,
        &clock,
        &|event| {
            events.lock().unwrap().push(event);
            true
        },
        &done,
        &AtomicBool::new(true),
        &Mutex::new(DEFAULT_TUNING),
    );
    let events = events.into_inner().unwrap();
    let movement = |phase| {
        PadEvent::Move(PadMove {
            stick: PadStick::LeftStick,
            direction: PadDirection::Right,
            phase,
        })
    };
    assert_eq!(
        &events[..4],
        &[
            PadEvent::Connected,
            PadEvent::Down(PadButton::South),
            movement(NavPhase::Down),
            movement(NavPhase::Repeat)
        ]
    );
    assert!(matches!(events[4], PadEvent::Scroll(points) if points > 0.0));
    assert_eq!(
        &events[events.len() - 3..],
        &[
            PadEvent::Disconnected,
            PadEvent::Up(PadButton::South),
            movement(NavPhase::Up)
        ]
    );
}

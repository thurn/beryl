//! `Client::frame` allocates nothing while a recorded game plays (docs/vellum-3d.md, "The
//! frame": no allocation), with every script the session timed, and while a card is held. This
//! binary counts the heap allocations made inside `frame`, on the thread of each test.

#[path = "../../../test_data.rs"]
mod test_data;

use kit_ui::input::Input as DeviceInput;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use app_client::Input;
use app_client::driver::{REPLY_DELAY, TICK, plays_on};
use app_client::{Client, Config};
use glam::Vec2;
use kit_frame::frame::Role;
use kit_frame::frame::Wake;
use kit_ui::input::Size;
use kit_ui::input::{Button, Insets, Modifiers, Pointer, PointerKind, PointerPhase};
use vellum_inspect::pages::recording;
use vellum_protocol::protocol::Side;

/// The system allocator, counting the allocations this thread makes while `COUNTING` is set.
struct Counting;

thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

fn count() {
    if COUNTING.with(Cell::get) {
        ALLOCATIONS.with(|n| n.set(n.get() + 1));
    }
}

#[expect(unsafe_code, reason = "a global allocator is an unsafe trait")]
// SAFETY: every call is passed straight to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        // SAFETY: the caller upholds `alloc`'s contract, which is the system allocator's.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: `pointer` came from `alloc` above, so from the system allocator.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count();
        // SAFETY: as for `dealloc`, and the caller upholds `realloc`'s contract.
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Plays `verbs-zones`, whose scripts move cards between every zone, and `pay-default`, whose
/// prompts fill the flat layer, as the test driver does, giving each view 400 milliseconds
/// after the table rests in the one before, and counts what every frame allocates.
#[test]
fn frames_allocate_nothing_across_recorded_games() {
    for name in ["verbs-zones", "pay-default"] {
        let (frames, allocated) = play(name);
        assert!(frames > 20, "{name}: the game played: {frames} frames");
        assert_eq!(
            allocated,
            [],
            "{name}: frames that allocated, as (milliseconds, allocations)"
        );
    }
}

/// Plays `name` from the first seat, and returns how many frames it took and the frames that
/// allocated, as (milliseconds, allocations).
fn play(name: &str) -> (usize, Vec<(u64, usize)>) {
    let views = recording(name, Side::YOU)
        .and_then(|recording| recording.views())
        .unwrap_or_else(|why| panic!("{why}"));
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 1600.0,
            height: 900.0,
        },
        scale: 1.0,
        safe_area: Insets::default(),
    }));
    let mut next = 0;
    let mut now = 0;
    let mut frames = 0;
    let mut allocated = Vec::new();
    loop {
        // Gives the next view, and every view after it that follows unasked.
        while let Some(update) = views.get(next) {
            next += 1;
            client.handle(Input::Update(Box::new(update.clone())));
            if !plays_on(update) {
                break;
            }
        }
        loop {
            client.prepare(now);
            COUNTING.with(|counting| counting.set(true));
            ALLOCATIONS.with(|n| n.set(0));
            client.frame(now);
            COUNTING.with(|counting| counting.set(false));
            let made = ALLOCATIONS.with(Cell::get);
            if made > 0 {
                allocated.push((now / 1_000_000, made));
            }
            frames += 1;
            now = match client.wake() {
                Wake::Never => break,
                Wake::Now => now + TICK.0,
                Wake::At(at) => at.max(now + 1),
            };
        }
        if next >= views.len() {
            break;
        }
        now += REPLY_DELAY.0;
    }
    (frames, allocated)
}

/// Counts the allocations `client.frame(now)` makes, after `client.prepare(now)`, as a host
/// calls it.
fn counted(client: &mut Client, now: u64) -> usize {
    client.prepare(now);
    COUNTING.with(|counting| counting.set(true));
    ALLOCATIONS.with(|n| n.set(0));
    client.frame(now);
    COUNTING.with(|counting| counting.set(false));
    ALLOCATIONS.with(Cell::get)
}

/// Picks up Trinket Mage at `shape-zone`'s first prompt and carries it across the table, a
/// frame after each move, then holds it still while its lean settles: no frame allocates.
#[test]
fn frames_allocate_nothing_while_a_card_is_held() {
    let views = recording("shape-zone", Side::YOU)
        .and_then(|recording| recording.views())
        .unwrap_or_else(|why| panic!("{why}"));
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 1600.0,
            height: 900.0,
        },
        scale: 1.0,
        safe_area: Insets::default(),
    }));
    client.handle(Input::Update(Box::new(views[0].clone())));
    let mut now = 0;
    while {
        client.frame(now);
        client.wake() != Wake::Never
    } {
        now += TICK.0;
    }
    let frame = client.frame(now);
    let card = (frame.resolved.iter())
        .find(|element| element.role == Role::Card && frame.name(element.name) == "Trinket Mage")
        .expect("Trinket Mage is in the hand");
    let start = card.corners.iter().copied().sum::<Vec2>() / 4.0;
    let pointer = |phase, position| {
        Input::Device(DeviceInput::Pointer(Pointer {
            id: 0,
            kind: PointerKind::Mouse,
            phase,
            position,
            button: Button::Primary,
            wheel: Vec2::ZERO,
            modifiers: Modifiers::default(),
        }))
    };
    client.handle(pointer(PointerPhase::Down, start));
    let mut allocated = Vec::new();
    for step in 1..=60_u16 {
        let at = start + Vec2::new(4.0, -5.0) * f32::from(step.min(30));
        if step <= 30 {
            client.handle(pointer(PointerPhase::Move, at));
        }
        now += TICK.0;
        let made = counted(&mut client, now);
        if made > 0 {
            allocated.push((step, made));
        }
    }
    assert!(client.pointer().held().is_some(), "the card is held");
    assert_eq!(
        allocated,
        [],
        "frames that allocated, as (frame, allocations)"
    );
}

#[test]
fn frames_allocate_nothing_on_stress_boards() {
    use vellum_inspect::{gate::Playback, stress::Board};

    for name in Board::ALL.map(Board::name) {
        let mut board = Playback::new(name).unwrap();
        while let Some(moment) = board.moment() {
            board.handle();
            ALLOCATIONS.with(|n| n.set(0));
            COUNTING.with(|counting| counting.set(true));
            std::hint::black_box(board.frame());
            COUNTING.with(|counting| counting.set(false));
            assert_eq!(
                ALLOCATIONS.with(Cell::get),
                0,
                "{name} frame {}",
                moment.frame
            );
        }
    }
}

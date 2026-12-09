//! Measures the peak live heap bytes allocated on the frame thread while one recorded game plays
//! through the windowless app path with the real asset workers over an empty scan folder and no
//! network, and holds it to the `memory.peak_bytes` limit in `data/client/budgets.json`.

#[path = "../../../test_data.rs"]
mod test_data;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use app_client::driver::{REPLY_DELAY, plays_on};
use app_client::{Client, Config, Input};
use kit_frame::frame::Wake;
use kit_ui::input::Size;
use serde::Deserialize;
use vellum_host::{Chosen, Feed, ImageOrigin, Scans, Ticked, Windowless, WindowlessOptions};
use vellum_inspect::pages::recording;
use vellum_protocol::GameUpdate;
use vellum_protocol::card_records::CardRecords;
use vellum_protocol::protocol::Side;

/// Tracks live heap bytes and their high-water mark for threads that opt in via `COUNTED`.
///
/// Each non-zero allocation stores a `usize` flag right before the user pointer so that
/// cross-thread frees (such as asset worker deliveries dropped on the frame thread) only
/// subtract bytes that were counted when allocated.
struct Counting;

thread_local! {
    static COUNTED: Cell<bool> = const { Cell::new(false) };
}

static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static PEAK_BYTES: AtomicUsize = AtomicUsize::new(0);

fn is_counted() -> bool {
    COUNTED.try_with(Cell::get).unwrap_or(false)
}

fn record_alloc(bytes: usize) {
    let live = LIVE_BYTES.fetch_add(bytes, Ordering::Relaxed) + bytes;
    PEAK_BYTES.fetch_max(live, Ordering::Relaxed);
}

fn record_dealloc(bytes: usize) {
    LIVE_BYTES.fetch_sub(bytes, Ordering::Relaxed);
}

const fn header_offset(layout: Layout) -> usize {
    let min = size_of::<usize>();
    if layout.align() > min {
        layout.align()
    } else {
        min
    }
}

fn backing_layout(layout: Layout, offset: usize) -> Option<Layout> {
    let size = offset.checked_add(layout.size())?;
    let align = layout.align().max(align_of::<usize>());
    Layout::from_size_align(size, align).ok()
}

/// Returns the aligned tag slot immediately preceding `user`.
///
/// # Safety
///
/// `user` must have been returned by [`Counting::alloc`] for a non-zero layout, so
/// `user - size_of::<usize>()` is within the backing allocation and aligned for `usize`.
#[expect(
    unsafe_code,
    reason = "pointer arithmetic into the allocator's tag slot"
)]
#[expect(
    clippy::cast_ptr_alignment,
    reason = "backing allocation is aligned to at least align_of::<usize>() and offset >= size_of::<usize>()"
)]
unsafe fn tag_ptr(user: *mut u8) -> *mut usize {
    // SAFETY: caller guarantees `user` is preceded by at least `size_of::<usize>()` aligned bytes.
    unsafe { user.cast::<usize>().sub(1) }
}

#[expect(unsafe_code, reason = "a global allocator is an unsafe trait")]
// SAFETY: every allocation is backed by `System` with a `usize` tag stored at `user - size_of::<usize>()`.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.size() == 0 {
            // SAFETY: caller upholds `alloc`'s contract.
            return unsafe { System.alloc(layout) };
        }
        let offset = header_offset(layout);
        let Some(backing) = backing_layout(layout, offset) else {
            return std::ptr::null_mut();
        };
        // SAFETY: `backing` has non-zero size and valid alignment.
        let base = unsafe { System.alloc(backing) };
        if base.is_null() {
            return base;
        }
        // SAFETY: `base` points to at least `offset + layout.size()` bytes, and `offset >= size_of::<usize>()`.
        let user = unsafe { base.add(offset) };
        let counted = is_counted();
        // SAFETY: `user - size_of::<usize>()` is within the allocation and aligned for `usize`.
        unsafe { tag_ptr(user).write(usize::from(counted)) };
        if counted {
            record_alloc(layout.size());
        }
        user
    }

    unsafe fn dealloc(&self, user: *mut u8, layout: Layout) {
        if layout.size() == 0 {
            // SAFETY: `user` came from `System.alloc` for this zero-sized layout.
            unsafe { System.dealloc(user, layout) };
            return;
        }
        // SAFETY: `alloc` wrote the `usize` tag at `user - size_of::<usize>()`.
        let counted = unsafe { tag_ptr(user).read() } != 0;
        if counted {
            record_dealloc(layout.size());
        }
        let offset = header_offset(layout);
        let backing = backing_layout(layout, offset).expect("layout matched alloc");
        // SAFETY: `user.sub(offset)` is the base pointer returned by `System.alloc(backing)`.
        unsafe { System.dealloc(user.sub(offset), backing) };
    }

    unsafe fn realloc(&self, user: *mut u8, old_layout: Layout, new_size: usize) -> *mut u8 {
        if old_layout.size() == 0 {
            let Ok(new_layout) = Layout::from_size_align(new_size, old_layout.align()) else {
                return std::ptr::null_mut();
            };
            // SAFETY: caller upholds `realloc`'s contract.
            let new_ptr = unsafe { self.alloc(new_layout) };
            if !new_ptr.is_null() {
                // SAFETY: `user` was allocated with `old_layout`.
                unsafe { self.dealloc(user, old_layout) };
            }
            return new_ptr;
        }
        if new_size == 0 {
            // SAFETY: `user` was allocated with `old_layout`.
            unsafe { self.dealloc(user, old_layout) };
            let new_layout = Layout::from_size_align(0, old_layout.align()).expect("valid align");
            // SAFETY: zero-sized allocation.
            return unsafe { self.alloc(new_layout) };
        }
        // SAFETY: `alloc` wrote the `usize` tag at `user - size_of::<usize>()`.
        let counted = unsafe { tag_ptr(user).read() } != 0;
        let offset = header_offset(old_layout);
        let old_backing = backing_layout(old_layout, offset).expect("layout matched alloc");
        let Some(new_total) = offset.checked_add(new_size) else {
            return std::ptr::null_mut();
        };
        // SAFETY: `user.sub(offset)` is the base pointer returned by `System.alloc(old_backing)`.
        let new_base = unsafe { System.realloc(user.sub(offset), old_backing, new_total) };
        if new_base.is_null() {
            return new_base;
        }
        if counted {
            if new_size >= old_layout.size() {
                record_alloc(new_size - old_layout.size());
            } else {
                record_dealloc(old_layout.size() - new_size);
            }
        }
        // SAFETY: `new_base` points to at least `offset + new_size` bytes.
        unsafe { new_base.add(offset) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

struct CountedGuard;

impl CountedGuard {
    fn enter() -> Self {
        COUNTED.with(|c| c.set(true));
        Self
    }
}

impl Drop for CountedGuard {
    fn drop(&mut self) {
        COUNTED.with(|c| c.set(false));
    }
}

struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("vellum-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create scratch scan dir");
        Self(dir)
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct RecordingFeed {
    cards: Option<CardRecords>,
    views: Vec<GameUpdate>,
    next: usize,
    due: Option<u64>,
    started: bool,
    ended: bool,
}

impl RecordingFeed {
    fn new(cards: Option<CardRecords>, views: Vec<GameUpdate>) -> Self {
        Self {
            cards,
            views,
            next: 0,
            due: None,
            started: false,
            ended: false,
        }
    }

    fn feed_batch(&mut self, client: &mut Client) {
        while let Some(update) = self.views.get(self.next) {
            self.next += 1;
            client.handle(Input::Update(Box::new(update.clone())));
            if !plays_on(update) {
                break;
            }
        }
    }
}

impl Feed for RecordingFeed {
    fn before(&mut self, client: &mut Client, clock: u64) {
        if !self.started {
            self.started = true;
            if let Some(cards) = self.cards.take() {
                client.handle(Input::Cards(Box::new(cards)));
            }
            self.feed_batch(client);
            return;
        }
        if let Some(due) = self.due
            && clock >= due
        {
            self.due = None;
            self.feed_batch(client);
        }
    }

    fn after(&mut self, client: &mut Client, ticked: &Ticked) {
        if client.wake() != Wake::Never {
            return;
        }
        if self.next < self.views.len() {
            if self.due.is_none() {
                self.due = Some(ticked.clock + REPLY_DELAY.0);
            }
            return;
        }
        let frame = client.last_frame();
        if client.missing_glyphs() == 0 && frame.undrawn.is_empty() && frame.faceless_cards() == 0 {
            self.ended = true;
        }
    }

    fn wake(&self) -> Wake {
        match self.due {
            Some(at) => Wake::At(at),
            None => Wake::Never,
        }
    }

    fn ended(&self) -> bool {
        self.ended
    }
}

#[derive(Deserialize)]
struct BudgetsFile {
    memory: MemoryBudgets,
}

#[derive(Deserialize)]
struct MemoryBudgets {
    peak_bytes: PeakBudget,
}

#[derive(Deserialize)]
struct PeakBudget {
    max: usize,
}

fn verify_peak_budget(peak: usize, budgets_json: &str) -> Result<usize, String> {
    let budgets: BudgetsFile = serde_json::from_str(budgets_json)
        .map_err(|error| format!("parse budgets.json: {error}"))?;
    let max = budgets.memory.peak_bytes.max;
    if peak > max {
        return Err(format!(
            "peak live bytes {peak} exceeded memory.peak_bytes.max {max}"
        ));
    }
    Ok(max)
}

fn measure_recorded_game_peak() -> usize {
    let rec = recording("verbs-zones", Side::You).unwrap_or_else(|why| panic!("{why}"));
    let cards = rec.card_records().unwrap_or_else(|why| panic!("{why}"));
    let views = rec.views().unwrap_or_else(|why| panic!("{why}"));

    let dir = ScratchDir::new("peak-allocation");
    let scans = Scans::in_dir(&dir.0);

    LIVE_BYTES.store(0, Ordering::Relaxed);
    PEAK_BYTES.store(0, Ordering::Relaxed);

    let _guard = CountedGuard::enter();
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    client.handle(Input::Agents(Vec::new()));
    let feed = RecordingFeed::new(cards, views);

    Windowless::new(WindowlessOptions {
        size: Size {
            width: 1600.0,
            height: 900.0,
        },
        scale: 2.0,
        hz: 60.0,
        pause_at: None,
        end_after: Some(Duration::from_mins(2)),
        slow_gpu: Duration::ZERO,
    })
    .with_scans(scans, ImageOrigin::Nowhere.origins())
    .run(client, Box::new(feed), |_, _| Chosen::BASELINE)
    .expect("run recorded game in windowless host");

    PEAK_BYTES.load(Ordering::Relaxed)
}

#[test]
fn recorded_game_peak_bytes_stay_within_budget() {
    let peak = measure_recorded_game_peak();
    println!("peak_bytes={peak}");
    let budgets =
        vellum_test_files::read_to_string("data/client/budgets.json").expect("read budgets.json");
    let max = verify_peak_budget(peak, &budgets).unwrap_or_else(|why| panic!("{why}"));
    assert!(peak > 0, "peak bytes must be positive: {peak}");
    assert!(peak <= max);
}

#[test]
fn too_small_memory_budget_fails() {
    let budgets =
        vellum_test_files::read_to_string("data/client/budgets.json").expect("read budgets.json");
    let mut value: serde_json::Value =
        serde_json::from_str(&budgets).expect("parse budgets.json as JSON");
    value["memory"]["peak_bytes"]["max"] = serde_json::json!(1024);
    let tiny = serde_json::to_string(&value).expect("serialize tiny budgets.json");
    let err = verify_peak_budget(2048, &tiny)
        .expect_err("a deliberately small memory.peak_bytes limit must fail");
    assert!(err.contains("exceeded"), "{err}");
}

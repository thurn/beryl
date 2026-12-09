//! Plays the gated boards natively and prints what each frame did as JSON, for `just client gate`
//! (`tools/src/vellum_tools/client/gate.py`), which holds the numbers to the limits in
//! `data/client/budgets.json` (docs/vellum-3d.md, "Performance gates").
//!
//! For each frame it prints the client core's work counters, the draw list's load, and the heap
//! allocations made inside `Client::frame`, which a counting global allocator sees. For each
//! board it prints the allocations made in `Client::handle`, the backtrace of the first
//! allocation inside a frame, if any, and the frames `rank` picks, among which the
//! instruction-count gate expects the frame with the most instructions.
//!
//! It then plays each board again in the Enhanced tier and prints, under the board's name with
//! an `enhanced` suffix (`stress-verbs enhanced`), each frame's particles and resolved elements,
//! which the gate holds to the tier's particle limit and to the Baseline playback's count.
//!
//! Usage: `gate [--board <name>]...`, every board of `vellum_inspect::gate::BOARDS` when none is
//! named. `gate --list` prints the boards' names, one a line, and plays none: Ignite's `client-gate`
//! family has one check per board (`tools/src/vellum_tools/ignite/client.py`).

use std::alloc::{GlobalAlloc, Layout, System};
use std::backtrace::Backtrace;
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

use kit_ui::input::Tier;
use serde_json::{Value, json};
use vellum_inspect::gate::{BOARDS, Playback, rank};

/// What the program is doing, so that the allocator knows which count an allocation joins.
const ELSEWHERE: u8 = 0;
const HANDLE: u8 = 1;
const FRAME: u8 = 2;

static REGION: AtomicU8 = AtomicU8::new(ELSEWHERE);
static HANDLE_ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static FRAME_ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
/// Set while the first frame allocation's backtrace is taken, which itself allocates.
static CAPTURING: AtomicBool = AtomicBool::new(false);
/// The backtrace of the first allocation inside a frame, once there has been one.
static FIRST: Mutex<Option<Backtrace>> = Mutex::new(None);

/// The system allocator, counting the allocations made inside `Client::handle` and
/// `Client::frame`.
struct Counting;

impl Counting {
    fn count() {
        if CAPTURING.load(Ordering::Relaxed) {
            return;
        }
        match REGION.load(Ordering::Relaxed) {
            HANDLE => {
                HANDLE_ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            }
            FRAME if FRAME_ALLOCATIONS.fetch_add(1, Ordering::Relaxed) == 0 => {
                CAPTURING.store(true, Ordering::Relaxed);
                let backtrace = Backtrace::force_capture();
                if let Ok(mut first) = FIRST.lock() {
                    *first = Some(backtrace);
                }
                CAPTURING.store(false, Ordering::Relaxed);
            }
            _ => {}
        }
    }
}

#[expect(unsafe_code, reason = "a global allocator is an unsafe trait")]
// SAFETY: every call is passed straight to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        Self::count();
        // SAFETY: the caller upholds `alloc`'s contract, which is the system allocator's.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // SAFETY: `pointer` came from `alloc` above, so from the system allocator.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        Self::count();
        // SAFETY: as for `dealloc`, and the caller upholds `realloc`'s contract.
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Plays the board called `name` and returns what it did.
fn measure(name: &str) -> Option<Value> {
    let mut playback = Playback::new(name)?;
    HANDLE_ALLOCATIONS.store(0, Ordering::Relaxed);
    FRAME_ALLOCATIONS.store(0, Ordering::Relaxed);
    *FIRST.lock().ok()? = None;
    let mut frames = Vec::new();
    let mut first_allocation = None;
    while let Some(moment) = playback.moment() {
        REGION.store(HANDLE, Ordering::Relaxed);
        playback.handle();
        let before = FRAME_ALLOCATIONS.load(Ordering::Relaxed);
        REGION.store(FRAME, Ordering::Relaxed);
        let frame = playback.frame();
        REGION.store(ELSEWHERE, Ordering::Relaxed);
        let allocations = FRAME_ALLOCATIONS.load(Ordering::Relaxed) - before;
        if allocations > 0 && first_allocation.is_none() {
            first_allocation = Some(moment.frame);
        }
        let (work, load) = (frame.work, frame.load);
        let areas = frame.areas();
        frames.push(json!({
            "frame": moment.frame,
            "ms": moment.now / 1_000_000,
            "phase": moment.phase.name(),
            "elements": work.elements,
            "segments": work.segments,
            "records": work.records,
            "layout_nodes": work.layout_nodes,
            "text_runs": work.text_runs,
            "placed": work.placed,
            "steps": work.steps,
            "focus_probes": work.focus_probes,
            "draw_calls": load.draw_calls,
            "instances": load.instances,
            "upload_bytes": load.upload_bytes,
            "blended_area": areas.blended,
            "shadow_blended_area": areas.contact_shadows,
            "scene_blended_area": areas.scene_blended,
            "layer_blended_area": areas.layer_blended,
            "frame_allocations": allocations,
            "resolved": frame.resolved.len(),
        }));
    }
    let backtrace = FIRST
        .lock()
        .ok()?
        .take()
        .map(|backtrace| backtrace.to_string());
    Some(json!({
        "name": name,
        "handle_allocations": HANDLE_ALLOCATIONS.load(Ordering::Relaxed),
        "frames": frames,
        "ranked": rank(name)?,
        "first_frame_allocation": first_allocation.map(|frame| json!({
            "frame": frame,
            "backtrace": backtrace,
        })),
    }))
}

/// Plays the board called `name` in the Enhanced tier and returns each frame's particles and
/// resolved elements. Its other work is the Baseline playback's, which the tier check holds.
fn enhanced(name: &str) -> Option<Value> {
    let mut playback = Playback::new(name)?.with_tier(Tier::Enhanced);
    let mut frames = Vec::new();
    while let Some(moment) = playback.moment() {
        playback.handle();
        let frame = playback.frame();
        frames.push(json!({
            "frame": moment.frame,
            "ms": moment.now / 1_000_000,
            "phase": moment.phase.name(),
            "particles": frame.load.particles,
            "resolved": frame.resolved.len(),
        }));
    }
    Some(json!({ "name": format!("{name} enhanced"), "frames": frames }))
}

fn main() -> ExitCode {
    let mut names = Vec::new();
    let mut arguments = std::env::args().skip(1).peekable();
    if arguments.peek().is_some_and(|a| a == "--list") {
        for name in BOARDS {
            println!("{name}");
        }
        return ExitCode::SUCCESS;
    }
    while let Some(argument) = arguments.next() {
        let ("--board", Some(name)) = (argument.as_str(), arguments.next()) else {
            eprintln!("usage: gate [--board <name>]... | --list; the boards are {BOARDS:?}");
            return ExitCode::from(2);
        };
        names.push(name);
    }
    if names.is_empty() {
        names = BOARDS.iter().map(|name| (*name).to_owned()).collect();
    }
    let mut boards = Vec::new();
    let mut tiered = Vec::new();
    for name in &names {
        let (Some(board), Some(enhanced)) = (measure(name), enhanced(name)) else {
            eprintln!("gate: no gated board {name:?}; the boards are {BOARDS:?}");
            return ExitCode::from(2);
        };
        boards.push(board);
        tiered.push(enhanced);
    }
    println!("{}", json!({ "boards": boards, "enhanced": tiered }));
    ExitCode::SUCCESS
}

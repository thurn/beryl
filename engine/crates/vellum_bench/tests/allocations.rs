//! No heap allocation in the rollout loop (architecture §17.4, §18): a counting allocator
//! around rollouts from every position of the rollout benchmark's corpus, each played to
//! the end under the rollout policy, mid-game positions with their stacks, payments and
//! resolutions. One rollout per position, not the benchmark's four: in a debug build all of
//! them, and the recording the benchmarks need, took over 20 s of the fast check.
//!
//! The global allocator counts every thread's allocations, so this binary runs without the
//! test harness and its threads.

// A global allocator is an `unsafe impl`; it only forwards to the system allocator.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use vellum_bench::rollout::{self, Corpus, ROLLOUTS};
use vellum_engine::Scratch;
use vellum_search::RolloutPolicy;

struct Counting;

static COUNTING: AtomicBool = AtomicBool::new(false);
static ALLOCATIONS: AtomicU64 = AtomicU64::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if COUNTING.load(Ordering::Relaxed) {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn main() {
    // cargo-nextest lists every test binary, harness-less ones too, by running it with
    // `--list`. Answer the way the test harness would, so that listing or building the
    // workspace's tests never runs this binary's whole workload or trips on its output.
    if std::env::args().any(|arg| arg == "--list") {
        if !std::env::args().any(|arg| arg == "--ignored") {
            println!("allocations: test");
        }
        return;
    }
    let c = Corpus::new();
    let policy = RolloutPolicy::new(&c.table);
    let starts: Vec<_> = c.starts().into_iter().step_by(ROLLOUTS as usize).collect();
    let (mut x, mut s) = (Scratch::new(), Box::new(starts[0]));
    COUNTING.store(true, Ordering::Relaxed);
    rollout::roll(&c.table, &starts, &policy, &mut s, &mut x);
    COUNTING.store(false, Ordering::Relaxed);
    let allocations = ALLOCATIONS.load(Ordering::Relaxed);
    assert_eq!(
        allocations,
        0,
        "{allocations} allocations in {} rollouts",
        starts.len()
    );
    assert!(starts.len() == c.positions.len() && x.counts.decisions > 1000);
    println!(
        "allocations: no heap allocation in {} rollouts, {} decisions, from the rollout \
         benchmark's positions",
        starts.len(),
        x.counts.decisions
    );
}

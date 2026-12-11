//! No heap allocation in the rollout loop (architecture §17.4, §18): a counting allocator
//! around the champion's softmax rollouts from every reached decision of the champion
//! benchmark's corpus (the `profile` group's `rollouts` subject) that is in `Small`, each
//! played to the end, mid-game positions with their stacks, payments and resolutions. The
//! pairings in `CLEAN` must allocate nothing; the others still allocate in cold paths.
//!
//! The global allocator counts every thread's allocations, so this binary runs without the
//! test harness and its threads.

// A global allocator is an `unsafe impl`; it only forwards to the system allocator.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use vellum_bench::lucca::Workload;
use vellum_bench::lucca::profile::{self, Profile};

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
    // Each file of the corpus is measured apart: the champion's softmax rollouts from the
    // decisions of that file reached in `Small`. A file whose decisions were reached in `Large`
    // (the game outgrew `Small`) has no `Small` rollouts and is skipped, because `Large` has
    // room to grow and its rollouts may allocate when a list grows.
    let mut failures = Vec::new();
    let (mut measured, mut rollouts) = (0, 0);
    for w in Workload::all() {
        let pairing = w.set.pairing;
        let p = Profile::new(vec![w]);
        if p.small.starts.is_empty() {
            continue;
        }
        let mut m = p.memory();
        ALLOCATIONS.store(0, Ordering::Relaxed);
        COUNTING.store(true, Ordering::Relaxed);
        profile::roll_small(&p, &mut m);
        COUNTING.store(false, Ordering::Relaxed);
        let allocations = ALLOCATIONS.load(Ordering::Relaxed);
        measured += 1;
        rollouts += p.small.starts.len();
        // The rollouts of most pairings still allocate, in paths that were written as cold:
        // the rich mana payment solver and combat requirements among them. Those pairings are not asserted on, so that this test holds
        // the ones that are clean and fails when one of them starts to allocate or when
        // another becomes clean (add it to `CLEAN`).
        let clean = CLEAN.contains(&pairing);
        if clean != (allocations == 0) {
            failures.push(format!(
                "{}: {allocations} allocations in {} rollouts, expected {}",
                pairing.map_or("dandan".to_owned(), vellum_bench::lucca::file_name),
                p.small.starts.len(),
                if clean {
                    "none"
                } else {
                    "some, or add it to CLEAN"
                }
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(measured > 0 && rollouts > 0);
    println!(
        "allocations: {measured} files of the champion benchmark's corpus reach decisions in \
         Small, {rollouts} rollouts; the {} in CLEAN allocate nothing",
        CLEAN.len()
    );
}

/// The pairings (by index in `vellum_bench::lucca::PAIRINGS`) whose `Small` rollouts allocate
/// nothing today.
const CLEAN: [Option<usize>; 5] = [Some(7), Some(20), Some(25), Some(27), Some(35)];

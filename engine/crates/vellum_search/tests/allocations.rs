//! No heap allocation on the hot path (architecture §17.4, §18): a counting allocator around
//! games of the fixed decks, from the first `next` to the end, with the agents' choices, a
//! determinization and an invariant check at every decision; and around rollouts of the test
//! pairings under the rollout policy, its questions answered inline.
//!
//! The global allocator counts every thread's allocations, so this binary runs without the
//! test harness and its threads.

// A global allocator is an `unsafe impl`; it only forwards to the system allocator.
#![allow(unsafe_code)]

#[path = "all/common/mod.rs"]
mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use common::{agents, play, table_of};
use vellum_engine::rng::SplitMix64;
use vellum_engine::{Observation, Outcome, Profile, Scratch, State};
use vellum_search::{RolloutPolicy, rollout};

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

/// The deck the games are played between, against itself. A game between other test decks
/// allocates somewhere on its way: that is the card's code, which this test cannot hold a
/// deck to as cards are written.
const DECK: &str = "legacy-doomsday";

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
    // Use `Scratch::unchecked()` so debug-only `check_references` oracles (which allocate
    // `Vec`s and `BTreeSet`s by design) do not run on the hot path, and use fixed decks so
    // adding new cards with out-of-line allocating paths (such as `rich` mana) cannot break
    // this check.
    for seed in 0..4 {
        let t = table_of([DECK; 2]);
        let profile = if seed % 2 == 0 {
            Profile::EXACT
        } else {
            Profile::SMART
        };
        let mut s = State::new(&t, seed, profile).unwrap();
        let mut x = Scratch::unchecked();
        let mut agents = agents(seed);
        let mut rng = SplitMix64::new(seed);
        let mut decisions = 0u32;
        COUNTING.store(true, Ordering::Relaxed);
        let outcome = play(&t, &mut s, &mut x, &mut agents, |s, d| {
            decisions += 1;
            let det = Observation::new(s, d.decider).determinize(&t, &mut rng);
            assert!(det.check_invariants(&t).is_ok());
        });
        COUNTING.store(false, Ordering::Relaxed);
        let allocations = ALLOCATIONS.swap(0, Ordering::Relaxed);
        assert!(decisions > 40, "seed {seed}: a short game");
        assert_eq!(
            allocations, 0,
            "seed {seed}: {allocations} allocations in a game that ended {outcome:?}"
        );
    }
    println!("allocations: no heap allocation in 4 fixed-deck games");

    let mut x = Scratch::unchecked();
    for seed in 0..8 {
        let t = table_of([DECK; 2]);
        let policy = RolloutPolicy::new(&t);
        let mut s = State::new(&t, seed, Profile::SMART).unwrap();
        let before = x.counts.decisions;
        COUNTING.store(true, Ordering::Relaxed);
        let outcome = rollout(&mut s, &t, &mut x, &policy);
        COUNTING.store(false, Ordering::Relaxed);
        let allocations = ALLOCATIONS.swap(0, Ordering::Relaxed);
        assert!(
            x.counts.decisions - before > 40,
            "seed {seed}: a short rollout"
        );
        assert!(
            matches!(outcome, Outcome::Win(_)),
            "seed {seed}: {outcome:?}"
        );
        assert_eq!(
            allocations, 0,
            "seed {seed}: {allocations} allocations in a rollout"
        );
    }
    println!("allocations: no heap allocation in 8 rollouts under the rollout policy");
}

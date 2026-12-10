//! The champion benchmark's decisions old against new, interleaved A B B A
//! (`vellum_bench::abba`): `just bench -p vellum_bench --bench lucca_abba` (`-- --quick` for a
//! fast look). Each call builds fresh agents and decides every decision of the Legacy pairings
//! (`decks`) or of Dandân (`dandan`); building the agents is timed too, a small part of a call.
//! Until an optimization puts its old version in A, both sides run the current code: a null
//! comparison whose interval shows the noise floor on this machine.

use std::hint::black_box;

use vellum_bench::lucca::{MINIATURE, WORK, Workload, measure_set};
use vellum_bench::{abba, cores};

/// Every decision of `workloads` decided by a fresh champion. The steps spent.
fn run(workloads: &[Workload]) -> u64 {
    workloads
        .iter()
        .flat_map(|w| measure_set(black_box(w), WORK, 1, Some(MINIATURE), &mut || {}))
        .map(|m| m.work)
        .sum()
}

fn main() {
    if !cores::prefer_fastest_cores() && cfg!(any(target_os = "macos", windows)) {
        eprintln!("lucca_abba: couldn't request the fastest cores");
    }
    let config = abba::Config::from_args(std::env::args().skip(1));
    let mut decks = Workload::all();
    let dandan = vec![decks.pop().expect("Dandân's decisions")];

    let report = abba::compare(
        "decks (A old, B new)",
        &config,
        || run(&decks),
        || run(&decks),
    );
    report.print();
    let report = abba::compare(
        "dandan (A old, B new)",
        &config,
        || run(&dandan),
        || run(&dandan),
    );
    report.print();
}

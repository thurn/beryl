//! Instruction counts of the champion benchmark (`vellum_bench::lucca`) with Gungraun:
//! `just bench-count --bench lucca_counts`. The `decide` group has one benchmark per pairing
//! of the Legacy decks, counting the champion's two decisions there; the gate is their sum.
//! `dandan` counts Dandân's eight decisions, as a trend. Only `choose` is counted: loading the
//! corpus, reaching each decision and building the agents run with collection off, turned on
//! and off around `choose` with Callgrind's client requests. Divide by the steps `lucca_steps`
//! prints for the count per step.
//!
//! The `profile` group is for `callgrind_annotate` and is not gated: the champion's softmax
//! rollouts from the reached decisions, the engine alone replaying such rollouts, and the
//! rollout policy alone (`vellum_bench::lucca::profile`). Valgrind needs Linux; elsewhere this
//! is a stub.

#[cfg(target_os = "linux")]
use {
    gungraun::prelude::*,
    gungraun::{Callgrind, EntryPoint},
    std::hint::black_box,
    vellum_bench::callgrind::{Request, client_request},
    vellum_bench::lucca::profile::{self as subjects, Profile},
    vellum_bench::lucca::{MINIATURE, WORK, Workload, measure_set},
};

/// The steps the decisions spent, counting only their `choose`.
#[cfg(target_os = "linux")]
fn measure(w: &Workload) -> u64 {
    measure_set(black_box(w), WORK, 1, Some(MINIATURE), &mut || {
        client_request(Request::ToggleCollect);
    })
    .iter()
    .map(|m| m.work)
    .sum()
}

/// `subject` with collection on, the profile built before.
#[cfg(target_os = "linux")]
fn counted(subject: impl FnOnce() -> u64) -> u64 {
    client_request(Request::ToggleCollect);
    let out = subject();
    client_request(Request::ToggleCollect);
    out
}

// One benchmark per pairing, named as `lucca::file_name` names its file with underscores for
// hyphens. (Gungraun's macros reject doc comments here.)
#[cfg(target_os = "linux")]
#[library_benchmark]
#[bench::dimir_hogaak_dimir_hogaak(Workload::new(Some(0)))]
#[bench::dimir_hogaak_legacy_omni_aluren(Workload::new(Some(1)))]
#[bench::dimir_hogaak_legacy_jeskai_control(Workload::new(Some(2)))]
#[bench::dimir_hogaak_legacy_deadguy_ale(Workload::new(Some(3)))]
#[bench::dimir_hogaak_legacy_eldrazi_aggro(Workload::new(Some(4)))]
#[bench::dimir_hogaak_legacy_lands(Workload::new(Some(5)))]
#[bench::dimir_hogaak_legacy_badgermole_elves(Workload::new(Some(6)))]
#[bench::dimir_hogaak_legacy_doomsday(Workload::new(Some(7)))]
#[bench::legacy_omni_aluren_legacy_omni_aluren(Workload::new(Some(8)))]
#[bench::legacy_omni_aluren_legacy_jeskai_control(Workload::new(Some(9)))]
#[bench::legacy_omni_aluren_legacy_deadguy_ale(Workload::new(Some(10)))]
#[bench::legacy_omni_aluren_legacy_eldrazi_aggro(Workload::new(Some(11)))]
#[bench::legacy_omni_aluren_legacy_lands(Workload::new(Some(12)))]
#[bench::legacy_omni_aluren_legacy_badgermole_elves(Workload::new(Some(13)))]
#[bench::legacy_omni_aluren_legacy_doomsday(Workload::new(Some(14)))]
#[bench::legacy_jeskai_control_legacy_jeskai_control(Workload::new(Some(15)))]
#[bench::legacy_jeskai_control_legacy_deadguy_ale(Workload::new(Some(16)))]
#[bench::legacy_jeskai_control_legacy_eldrazi_aggro(Workload::new(Some(17)))]
#[bench::legacy_jeskai_control_legacy_lands(Workload::new(Some(18)))]
#[bench::legacy_jeskai_control_legacy_badgermole_elves(Workload::new(Some(19)))]
#[bench::legacy_jeskai_control_legacy_doomsday(Workload::new(Some(20)))]
#[bench::legacy_deadguy_ale_legacy_deadguy_ale(Workload::new(Some(21)))]
#[bench::legacy_deadguy_ale_legacy_eldrazi_aggro(Workload::new(Some(22)))]
#[bench::legacy_deadguy_ale_legacy_lands(Workload::new(Some(23)))]
#[bench::legacy_deadguy_ale_legacy_badgermole_elves(Workload::new(Some(24)))]
#[bench::legacy_deadguy_ale_legacy_doomsday(Workload::new(Some(25)))]
#[bench::legacy_eldrazi_aggro_legacy_eldrazi_aggro(Workload::new(Some(26)))]
#[bench::legacy_eldrazi_aggro_legacy_lands(Workload::new(Some(27)))]
#[bench::legacy_eldrazi_aggro_legacy_badgermole_elves(Workload::new(Some(28)))]
#[bench::legacy_eldrazi_aggro_legacy_doomsday(Workload::new(Some(29)))]
#[bench::legacy_lands_legacy_lands(Workload::new(Some(30)))]
#[bench::legacy_lands_legacy_badgermole_elves(Workload::new(Some(31)))]
#[bench::legacy_lands_legacy_doomsday(Workload::new(Some(32)))]
#[bench::legacy_badgermole_elves_legacy_badgermole_elves(Workload::new(Some(33)))]
#[bench::legacy_badgermole_elves_legacy_doomsday(Workload::new(Some(34)))]
#[bench::legacy_doomsday_legacy_doomsday(Workload::new(Some(35)))]
fn pairing(w: Workload) -> u64 {
    black_box(measure(&w))
}

#[cfg(target_os = "linux")]
#[library_benchmark]
#[bench::forgetful_fish(Workload::new(None))]
fn shared_deck(w: Workload) -> u64 {
    black_box(measure(&w))
}

#[cfg(target_os = "linux")]
#[library_benchmark]
#[bench::corpus(Profile::new(Workload::all()))]
fn rollouts(p: Profile) -> u64 {
    let mut m = p.memory();
    black_box(counted(|| subjects::roll(black_box(&p), &mut m)))
}

#[cfg(target_os = "linux")]
#[library_benchmark]
#[bench::corpus(Profile::new(Workload::all()))]
fn next_apply(p: Profile) -> u64 {
    let mut m = p.memory();
    black_box(counted(|| subjects::replay(black_box(&p), &mut m)))
}

#[cfg(target_os = "linux")]
#[library_benchmark]
#[bench::corpus(Profile::new(Workload::all()))]
fn policy(p: Profile) -> u64 {
    black_box(counted(|| subjects::decide(black_box(&p))))
}

// On ARM64, Callgrind mistook successive calls to the same function for recursion and kept
// collecting past it (as an earlier benchmark found), so every group toggles collection at explicit
// boundaries instead of counting from an entry point.
#[cfg(target_os = "linux")]
library_benchmark_group!(
    name = decide,
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::with_args(["collect-atstart=no"]).entry_point(EntryPoint::None)),
    benchmarks = [pairing]
);

#[cfg(target_os = "linux")]
library_benchmark_group!(
    name = dandan,
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::with_args(["collect-atstart=no"]).entry_point(EntryPoint::None)),
    benchmarks = [shared_deck]
);

#[cfg(target_os = "linux")]
library_benchmark_group!(
    name = profile,
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::with_args(["collect-atstart=no"]).entry_point(EntryPoint::None)),
    benchmarks = [rollouts, next_apply, policy]
);

#[cfg(target_os = "linux")]
main!(library_benchmark_groups = decide, dandan, profile);

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("lucca_counts: Gungraun needs Valgrind, on Linux; run `just bench-count`");
}

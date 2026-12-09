//! Instruction counts of the present-cost benchmark (`vellum_bench::family`) with Gungraun:
//! `just count-gate --family <name>`. Both benchmarks run every family's paired rollouts in
//! full; `present` counts only the rollout's own transitions (`family::present_step`) and
//! `control` only the same transitions on the control states (`family::control_step`), so
//! building each control state and matching the choice in it are counted by neither. Their
//! ratio is the family's present cost. Valgrind needs Linux; elsewhere this is a stub.
//!
//! Both take their families from the family files in `vellum_card_names/families`
//! (`present_cost_families!`), as `family::FAMILIES` does, so adding a family's file adds its
//! benchmarks.

#[cfg(target_os = "linux")]
use {
    gungraun::prelude::*,
    gungraun::{Callgrind, EntryPoint},
    std::hint::black_box,
    vellum_bench::callgrind::{Request, client_request},
    vellum_bench::family::{self, FamilyWorkload, TransitionSide},
};

// On ARM64, Callgrind mistook successive calls to the same step function for recursion and
// kept collecting after the step. Toggle collection at the two explicit boundaries instead.
#[cfg(target_os = "linux")]
fn measure(w: &FamilyWorkload, side: TransitionSide) -> u64 {
    family::roll_paired_with_measurement(black_box(w), |transition, _| {
        if transition == side {
            client_request(Request::ToggleCollect);
        }
    })
    .paired
}

/// Both benchmarks, each with a `#[bench::<id>]` per family of `present_cost_families!`, the
/// ID being the family's name with underscores for hyphens, as the count gate's tools spell it.
#[cfg(target_os = "linux")]
macro_rules! benchmarks {
    ($(($id:ident, $name:literal, $swaps:tt, $groups:tt)),* $(,)?) => {
        #[library_benchmark]
        $(#[bench::$id(FamilyWorkload::new($name))])*
        fn present(w: FamilyWorkload) -> u64 {
            black_box(measure(&w, TransitionSide::Present))
        }

        #[library_benchmark]
        $(#[bench::$id(FamilyWorkload::new($name))])*
        fn control(w: FamilyWorkload) -> u64 {
            black_box(measure(&w, TransitionSide::Control))
        }
    };
}

#[cfg(target_os = "linux")]
vellum_cards::decks::present_cost_families!(benchmarks);

#[cfg(target_os = "linux")]
library_benchmark_group!(
    name = present_cost,
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::with_args(["collect-atstart=no"]).entry_point(EntryPoint::None)),
    benchmarks = [present, control]
);

#[cfg(target_os = "linux")]
main!(library_benchmark_groups = present_cost);

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("family_counts: Gungraun needs Valgrind, on Linux; run `just count-gate --family`");
}

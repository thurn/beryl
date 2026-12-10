//! Wall-clock timing of the champion benchmark (`vellum_bench::lucca`) with Criterion:
//! `just bench -p vellum_bench --bench lucca_timing`, which builds the `search` profile.
//! `decks` times the champion's 72 decisions in the Legacy pairings, and `dandan` its 8 in
//! Dandân, each with fresh agents built before the timed run. Throughputs are in engine steps,
//! so each reads as steps per core-second.

use std::hint::black_box;
use std::time::Duration;

use criterion::{BatchSize, Criterion, Throughput, criterion_group};
use vellum_bench::cores;
use vellum_bench::lucca::{MINIATURE, WORK, Workload, decide};
use vellum_search::GameAgent;

/// Fresh agents for every decision of `workloads`.
fn agents(workloads: &[Workload]) -> Vec<Vec<Box<dyn GameAgent + Send>>> {
    workloads
        .iter()
        .map(|w| w.agents(WORK, 1, Some(MINIATURE)))
        .collect()
}

/// Every decision of `workloads` decided by its agent. The steps spent.
fn run(workloads: &[Workload], agents: &mut [Vec<Box<dyn GameAgent + Send>>]) -> u64 {
    let mut steps = 0;
    for (w, agents) in workloads.iter().zip(agents) {
        for (agent, r) in agents.iter_mut().zip(&w.reached) {
            steps += decide(&w.set.table, agent.as_mut(), black_box(r), &mut || {}).work;
        }
    }
    steps
}

fn champion(c: &mut Criterion) {
    let mut all = Workload::all();
    let dandan = vec![all.pop().expect("Dandân's decisions")];
    let decks = all;
    let mut group = c.benchmark_group("champion");
    for (name, workloads) in [("decks", &decks), ("dandan", &dandan)] {
        let steps = run(workloads, &mut agents(workloads));
        let decisions: usize = workloads.iter().map(|w| w.reached.len()).sum();
        println!("champion {name}: {decisions} decisions, {steps} steps");
        group.throughput(Throughput::Elements(steps));
        group.bench_function(name, |b| {
            b.iter_batched(
                || agents(workloads),
                |mut a| run(workloads, &mut a),
                BatchSize::PerIteration,
            );
        });
    }
    group.finish();
}

/// As `example_timing`, but with fewer samples: one sample decides every decision.
fn config() -> Criterion {
    Criterion::default()
        .warm_up_time(Duration::from_secs(5))
        .measurement_time(Duration::from_secs(30))
        .sample_size(20)
        .noise_threshold(0.02)
        .significance_level(0.01)
}

criterion_group! {
    name = benches;
    config = config();
    targets = champion
}

// `criterion_main!`, plus a request for the fastest cores before anything is timed.
fn main() {
    cores::prefer_fastest_cores();
    benches();
    Criterion::default().configure_from_args().final_summary();
}

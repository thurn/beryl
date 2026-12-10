//! The champion benchmark's decisions (`vellum_bench::lucca`), run natively, as JSON lines:
//!
//! - one line per pairing, `{"pairing": "<a>--<b>", "steps": N}`, and one for Dandân,
//!   `{"pairing": "dandan", ...}`: the engine steps its decisions spent, which the gate tooling
//!   divides `lucca_counts`' counts by;
//! - one line per decision kind (and `all`) of the 72 pairing decisions, with the share of
//!   their steps each phase of the search took ([`vellum_search::Phases`]).
//!
//! `cargo bench --bench lucca_steps -- [--reference] [--work N] [--pimc N] [--scoring N]`.
//! The settings default to the benchmark's ([`WORK`], [`MINIATURE`]). With `--reference`, it
//! also searches the same 72 decisions as the app does, at `DEEP_WORK` on every core with no
//! miniature, prints their shares, and gives each benchmark line the largest gap in
//! percentage points over the phases with at least 5% of the reference's steps: the measure
//! by which the benchmark's settings were chosen.

use vellum_bench::lucca::{
    Kind, MINIATURE, Measured, WORK, Workload, measure_set, reference_threads,
};
use vellum_search::{DEEP_WORK, Miniature, Phases};

/// The phases a share is given for, by name.
fn phases(p: &Phases) -> [(&'static str, u64); 6] {
    [
        ("rollout", p.rollout),
        ("tree", p.tree),
        ("worlds", p.world_steps()),
        ("evaluations", p.evaluation_steps()),
        ("iterations", p.iteration_steps()),
        ("paired", p.paired),
    ]
}

/// The phases of `decisions` of `kind` (all for none), summed, with their count.
fn total(decisions: &[(Kind, Measured)], kind: Option<Kind>) -> (usize, Phases) {
    let mut sum = Phases::default();
    let mut n = 0;
    for (k, m) in decisions {
        if kind.is_none_or(|kind| kind == *k) {
            n += 1;
            let p = m.phases;
            sum.rollout += p.rollout;
            sum.tree += p.tree;
            sum.worlds += p.worlds;
            sum.evaluations += p.evaluations;
            sum.iterations += p.iterations;
            sum.paired += p.paired;
        }
    }
    (n, sum)
}

/// Each phase's share of `p`'s steps.
fn shares(p: &Phases) -> [(&'static str, f64); 6] {
    let steps = p.steps().max(1) as f64;
    phases(p).map(|(name, s)| (name, s as f64 / steps))
}

/// The largest gap in percentage points between `bench`'s and `reference`'s shares, over the
/// phases with at least 5% of the reference's steps, and the phase it is in.
fn gap(bench: &Phases, reference: &Phases) -> (f64, &'static str) {
    shares(bench)
        .iter()
        .zip(shares(reference))
        .filter(|(_, (_, r))| *r >= 0.05)
        .map(|((name, b), (_, r))| ((b - r).abs() * 100.0, *name))
        .fold((0.0, ""), |best, g| if g.0 > best.0 { g } else { best })
}

fn line(search: &str, kind: &str, n: usize, p: &Phases, reference: Option<&Phases>) -> String {
    let shares: Vec<String> = shares(p)
        .iter()
        .map(|(name, s)| format!("\"{name}\": {s:.4}"))
        .collect();
    let gap = reference.map_or(String::new(), |r| {
        let (points, phase) = gap(p, r);
        format!(", \"gap\": {points:.2}, \"gap_phase\": \"{phase}\"")
    });
    format!(
        "{{\"search\": \"{search}\", \"kind\": \"{kind}\", \"decisions\": {n}, \"steps\": {}, \"shares\": {{{}}}{gap}}}",
        p.steps(),
        shares.join(", ")
    )
}

/// The value after `flag` in `args`, if given.
fn value(args: &[String], flag: &str) -> Option<u64> {
    let i = args.iter().position(|a| a == flag)?;
    let v = args
        .get(i + 1)
        .unwrap_or_else(|| panic!("{flag} needs a value"));
    Some(v.parse().unwrap_or_else(|e| panic!("{flag} {v}: {e}")))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let work = value(&args, "--work").unwrap_or(WORK);
    let narrow = |v: u64| u16::try_from(v).expect("a world count that fits u16");
    let miniature = Miniature {
        pimc_worlds: value(&args, "--pimc").map_or(MINIATURE.pimc_worlds, narrow),
        scoring_worlds: value(&args, "--scoring").map_or(MINIATURE.scoring_worlds, narrow),
    };
    let workloads = Workload::all();

    let mut bench = Vec::new();
    for w in &workloads {
        let measured = measure_set(w, work, 1, Some(miniature), &mut || {});
        let steps: u64 = measured.iter().map(|m| m.work).sum();
        let name = w.set.file.decks.join("--");
        let name = if w.set.pairing.is_some() {
            name
        } else {
            "dandan".to_owned()
        };
        println!("{{\"pairing\": \"{name}\", \"steps\": {steps}}}");
        if w.set.pairing.is_some() {
            let kinds = w.set.file.positions.iter().map(|p| p.kind);
            bench.extend(kinds.zip(measured));
        }
    }

    let mut reference = Vec::new();
    if args.iter().any(|a| a == "--reference") {
        for w in workloads.iter().filter(|w| w.set.pairing.is_some()) {
            let measured = measure_set(w, DEEP_WORK, reference_threads(), None, &mut || {});
            let kinds = w.set.file.positions.iter().map(|p| p.kind);
            reference.extend(kinds.zip(measured));
        }
    }

    let settings = format!(
        "work {work}, pimc_worlds {}, scoring_worlds {}",
        miniature.pimc_worlds, miniature.scoring_worlds
    );
    for (kind, name) in [
        (Some(Kind::Turn), "turn"),
        (Some(Kind::Reply), "reply"),
        (None, "all"),
    ] {
        let (n, p) = total(&bench, kind);
        let r = (!reference.is_empty()).then(|| total(&reference, kind));
        println!("{}", line(&settings, name, n, &p, r.as_ref().map(|r| &r.1)));
        if let Some((n, r)) = r {
            println!("{}", line("reference", name, n, &r, None));
        }
    }
}

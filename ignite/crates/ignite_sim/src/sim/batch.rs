//! Running many scenarios: each scenario's seeds, in parallel threads up to a job count, measured
//! with what the snapshot knows beyond the log ([`facts`]), and the scenarios `ablate` and
//! `sweep` make.
//!
//! Every run is independent and the results are put back in the order asked, so the report is
//! the same whatever the job count.
//!
//! Assumptions:
//!
//! - **Repair kinds** of replayed non-product tickets come from the ticket's labels (`regression`,
//!   `flaky`, `justiciar`) and, failing those, the rows that name it (`regressions`, flaky
//!   `fix_outcomes`, `emergencies` that declared or imposed a freeze). The ticket's labels are
//!   what the hub itself filed them with, so they are the better evidence; the rows cover tickets
//!   whose labels were edited since.
//! - **A redo** is the work a product ticket does after tip verification reverted its landing; the
//!   metrics part counts its claims under `revert-redo`, as no snapshot ticket is of that kind.
//! - **Snapshot files** are told by the SQLite header, as the extractor names its output freely.
//! - **Ablating a protected check** is not a policy Ignite allows ("Tip verification" never
//!   switches off a protected check), so a family or check with a protected check is marked
//!   `(protected)` in its column and still run, to show what the protection is worth.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::events::TicketId;
use crate::metrics::{self, Facts, Metrics};
use crate::scenario::{Scenario, ScenarioError};
use crate::snapshot::Snapshot;

/// A scenario to run, with the name its report column takes.
#[derive(Clone, Debug)]
pub struct Named {
    pub name: String,
    pub scenario: Scenario,
}

/// What the log does not say about `snapshot` under `scenario`: the tickets `[classify]` marked
/// as not product work at extraction (`TicketId(i)` is the snapshot's `i`th ticket, as the
/// agents part numbers them), each machine's cores, and `[tip] billions`.
pub fn facts(snapshot: &Snapshot, scenario: &Scenario) -> Facts {
    Facts {
        non_product: (0u32..)
            .zip(&snapshot.tickets)
            .filter(|(_, t)| !t.product)
            .map(|(i, _)| TicketId(i))
            .collect(),
        // The cores the ledger schedules (`effective_cores`, with `[fleet]` overrides), which is
        // what a machine's utilisation is a share of.
        machine_cores: crate::world::World::new(snapshot, scenario, 0)
            .machines()
            .iter()
            .map(|m| (m.id, f64::from(m.cores)))
            .collect(),
        floor_billions: scenario.tip.billions,
        repair_kind: repair_kinds(snapshot),
    }
}

/// The repair kind of each snapshot ticket that is not product work, from its labels and from
/// the rows that name it: `regression`, `flaky`, `justiciar` or `freeze-recovery`. A ticket with
/// none of them is left out and reports as `other`. The first of the order just given wins, so a
/// regression ticket that also carries the `justiciar` label counts as a regression.
pub fn repair_kinds(snapshot: &Snapshot) -> BTreeMap<TicketId, String> {
    let index: BTreeMap<&str, TicketId> = (0u32..)
        .zip(&snapshot.tickets)
        .map(|(i, t)| (t.id.as_str(), TicketId(i)))
        .collect();
    let named = |name: &str| index.get(name).copied();
    let mut by_rows: BTreeMap<TicketId, &'static str> = BTreeMap::new();
    for e in &snapshot.emergencies {
        if matches!(e.kind.as_str(), "declare" | "impose")
            && let Some(t) = e.ticket.as_deref().and_then(named)
        {
            by_rows.insert(t, "freeze-recovery");
        }
    }
    for f in snapshot.fix_outcomes.iter().filter(|f| f.source == "flaky") {
        if let Some(t) = named(&f.ticket) {
            by_rows.insert(t, "flaky");
        }
    }
    for r in &snapshot.regressions {
        if let Some(t) = named(&r.ticket) {
            by_rows.insert(t, "regression");
        }
    }
    let mut out = BTreeMap::new();
    for (i, t) in (0u32..).zip(&snapshot.tickets) {
        let has = |l: &str| t.labels.iter().any(|x| x == l);
        let kind = if has("regression") {
            Some("regression")
        } else if has("flaky") {
            Some("flaky")
        } else if has(ignite_core::dispatch::JUSTICIAR) {
            Some("justiciar")
        } else {
            None
        };
        if let Some(kind) = kind.or_else(|| by_rows.get(&TicketId(i)).copied()) {
            out.insert(TicketId(i), kind.to_owned());
        }
    }
    out
}

/// The seeds a scenario runs: `seed` alone when given, else `[sim] seeds` seeds from 0.
pub fn seeds(scenario: &Scenario, seed: Option<u64>) -> Vec<u64> {
    match seed {
        Some(seed) => vec![seed],
        None => (0..u64::from(scenario.sim.seeds)).collect(),
    }
}

/// Runs every scenario of `runs` with its seeds on up to `jobs` threads and measures each run
/// over its scenario's window. The result has one entry per scenario, its metrics in seed order.
pub fn run_all(
    snapshot: &Snapshot,
    runs: &[Named],
    seed: Option<u64>,
    jobs: usize,
) -> Result<Vec<(String, Vec<Metrics>)>, ScenarioError> {
    let work: Vec<(usize, u64)> = runs
        .iter()
        .enumerate()
        .flat_map(|(i, n)| seeds(&n.scenario, seed).into_iter().map(move |s| (i, s)))
        .collect();
    let next = Mutex::new(0usize);
    let results: Mutex<Vec<Option<Result<Metrics, ScenarioError>>>> =
        Mutex::new(work.iter().map(|_| None).collect());
    std::thread::scope(|scope| {
        for _ in 0..jobs.clamp(1, work.len().max(1)) {
            scope.spawn(|| {
                loop {
                    let index = {
                        let mut next = next.lock().expect("no thread panics holding it");
                        let index = *next;
                        *next += 1;
                        index
                    };
                    let Some(&(i, seed)) = work.get(index) else {
                        return;
                    };
                    let result = measure_one(snapshot, &runs[i].scenario, seed);
                    results.lock().expect("no thread panics holding it")[index] = Some(result);
                }
            });
        }
    });
    let mut out: Vec<(String, Vec<Metrics>)> =
        runs.iter().map(|n| (n.name.clone(), Vec::new())).collect();
    let results = results.into_inner().expect("every thread has ended");
    for ((i, _), result) in work.iter().zip(results) {
        out[*i].1.push(result.expect("every piece of work ran")?);
    }
    Ok(out)
}

/// One run of `scenario` with `seed`, measured over its window.
pub fn measure_one(
    snapshot: &Snapshot,
    scenario: &Scenario,
    seed: u64,
) -> Result<Metrics, ScenarioError> {
    let (from, to) = scenario.window()?;
    let outcome = super::run(snapshot, scenario, seed)?;
    Ok(metrics::measure_with(
        &outcome.log,
        from,
        to,
        &facts(snapshot, scenario),
    ))
}

/// What `ablate` deletes in turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ablation {
    /// Each family of the snapshot's checks.
    Families,
    /// Each check whose name matches the glob (`*` matches any run of characters).
    Checks(String),
}

/// `base`, then `base` with each family or matching check deleted in turn (added to
/// `[checks] delete`), each named by what it deletes.
pub fn ablations(snapshot: &Snapshot, base: &Scenario, what: &Ablation) -> Vec<Named> {
    let targets: BTreeSet<&str> = match what {
        Ablation::Families => snapshot.checks.iter().map(|c| c.family.as_str()).collect(),
        Ablation::Checks(glob) => snapshot
            .checks
            .iter()
            .map(|c| c.name.as_str())
            .filter(|name| crate::defects::glob(glob, name))
            .collect(),
    };
    let mut out = vec![Named {
        name: "base".to_owned(),
        scenario: base.clone(),
    }];
    for target in targets {
        let mut scenario = base.clone();
        scenario.checks.delete.push(target.to_owned());
        // Ignite never switches off a protected check, so a deletion that includes one is not a
        // change a policy could make; the column says so.
        let protected = snapshot.checks.iter().any(|c| {
            c.protected
                && match what {
                    Ablation::Families => c.family == target,
                    Ablation::Checks(_) => c.name == target,
                }
        });
        out.push(Named {
            name: format!("-{target}{}", if protected { " (protected)" } else { "" }),
            scenario,
        });
    }
    out
}

/// The newest snapshot in `$IGNITE_HOME/sim/` (`~/.config/ignite/sim/` when `IGNITE_HOME` is not
/// set), by modification time.
pub fn default_snapshot() -> Result<PathBuf, String> {
    let home = match std::env::var_os("IGNITE_HOME") {
        Some(home) => PathBuf::from(home),
        None => PathBuf::from(std::env::var_os("HOME").ok_or("HOME is not set")?)
            .join(".config")
            .join("ignite"),
    };
    newest_in(&home.join("sim"))
}

/// The most recently modified snapshot in `dir`: a file that starts with the header every
/// SQLite database has, so a note or a scenario left in the directory is never taken.
pub fn newest_in(dir: &Path) -> Result<PathBuf, String> {
    let entries =
        std::fs::read_dir(dir).map_err(|e| format!("{}: {e}; pass --snapshot", dir.display()))?;
    entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            (meta.is_file() && is_snapshot(&e.path())).then(|| (meta.modified().ok(), e.path()))
        })
        .max()
        .map(|(_, path)| path)
        .ok_or_else(|| format!("{} holds no snapshot; pass --snapshot", dir.display()))
}

fn is_snapshot(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 16];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && &head == b"SQLite format 3\0"
}

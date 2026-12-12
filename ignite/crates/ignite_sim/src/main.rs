//! `ignite-sim`: replays a window of Ignite's history under a scenario. See the crate's
//! `lib.rs` for the parts of the model.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use clap::{Parser, Subcommand};
use ignite_core::time::{SystemClock, Timestamp};
use ignite_core::traits::Clock;
use ignite_sim::builds::Builds;
use ignite_sim::defects::Defects;
use ignite_sim::extract::{self, ExtractArgs};
use ignite_sim::scenario::{Scenario, sweep};
use ignite_sim::sim::batch::{self, Ablation, Named};
use ignite_sim::snapshot::Snapshot;

#[derive(Parser)]
#[command(
    name = "ignite-sim",
    about = "Replays Ignite's history under other policies"
)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Writes a snapshot of a window of the hub database.
    Extract {
        /// The hub database.
        #[arg(long)]
        hub: PathBuf,
        /// The repository checkout, for its configuration files.
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        /// Start of the warm-up (RFC 3339).
        #[arg(long)]
        warmup_from: String,
        #[arg(long)]
        from: String,
        #[arg(long)]
        to: String,
        /// The scenario whose `[classify]` marks product tickets.
        #[arg(long)]
        scenario: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    /// Runs one or more scenarios, side by side, with paired differences from the first.
    Run {
        #[arg(required = true)]
        scenarios: Vec<PathBuf>,
        #[command(flatten)]
        common: Common,
        /// Overrides a knob, as `dotted.key=value`; may repeat.
        #[arg(long = "set")]
        sets: Vec<String>,
        /// Before each seed's run, prints what a part built from the snapshot (`defects` or
        /// `builds`).
        #[arg(long)]
        explain: Option<String>,
    },
    /// Runs every scenario of a sweep file.
    Sweep {
        sweep: PathBuf,
        #[command(flatten)]
        common: Common,
    },
    /// Runs a scenario, then the same with each family, or each check matching a glob, deleted
    /// in turn.
    Ablate {
        scenario: PathBuf,
        #[command(flatten)]
        common: Common,
        #[arg(long = "set")]
        sets: Vec<String>,
        /// Deletes each family in turn.
        #[arg(long, conflicts_with = "checks", required_unless_present = "checks")]
        families: bool,
        /// Deletes each check whose name matches this glob in turn (`*` matches any run).
        #[arg(long)]
        checks: Option<String>,
    },
    /// Replays the snapshot with historical supply and compares the result with what happened.
    Validate {
        scenario: PathBuf,
        #[command(flatten)]
        common: Common,
        #[arg(long = "set")]
        sets: Vec<String>,
    },
}

/// Options every simulating verb takes.
#[derive(clap::Args)]
struct Common {
    /// The snapshot; the newest file in `$IGNITE_HOME/sim/` when not given.
    #[arg(long)]
    snapshot: Option<PathBuf>,
    /// Runs only this seed, instead of `[sim] seeds` seeds from 0.
    #[arg(long, conflicts_with = "seeds")]
    seed: Option<u64>,
    /// Runs this many seeds from 0, instead of `[sim] seeds`.
    #[arg(long)]
    seeds: Option<u32>,
    /// Prints JSON instead of text.
    #[arg(long)]
    json: bool,
    /// Runs up to this many simulations at once, each on its own thread; by default, and at
    /// most, one per available core.
    #[arg(long)]
    jobs: Option<usize>,
    /// Fast mode: models each family's checks as a few cost buckets instead of one by one
    /// (`snapshot::buckets` says what that simplifies). Runs in seconds rather than minutes,
    /// but answers nothing about a single check.
    #[arg(long)]
    fast: bool,
}

impl Common {
    /// The threads to run simulations on: `--jobs`, at most one per available core.
    fn jobs(&self) -> usize {
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        self.jobs.unwrap_or(cores).clamp(1, cores)
    }

    fn snapshot(&self) -> Result<Snapshot, Box<dyn Error>> {
        let path = match &self.snapshot {
            Some(path) => path.clone(),
            None => batch::default_snapshot()?,
        };
        let mut snapshot = Snapshot::open(&path)?;
        if self.fast {
            let done = ignite_sim::snapshot::buckets::bucket(&mut snapshot);
            eprintln!(
                "fast mode: {} checks modelled as {} units",
                done.checks, done.units
            );
        }
        Ok(snapshot)
    }

    /// `scenario` with `--seeds` applied.
    fn seeded(&self, mut scenario: Scenario) -> Scenario {
        if let Some(n) = self.seeds {
            scenario.sim.seeds = n;
        }
        scenario
    }
}

fn main() -> ExitCode {
    let result = match Args::parse().command {
        Command::Extract {
            hub,
            repo,
            warmup_from,
            from,
            to,
            scenario,
            out,
        } => extract(
            hub,
            repo,
            [warmup_from.as_str(), from.as_str(), to.as_str()],
            &scenario,
            &out,
        ),
        Command::Run {
            scenarios,
            common,
            sets,
            explain,
        } => run(&scenarios, &common, &sets, explain.as_deref()),
        Command::Sweep { sweep, common } => run_sweep(&sweep, &common),
        Command::Ablate {
            scenario,
            common,
            sets,
            checks,
            ..
        } => ablate(&scenario, &common, &sets, checks),
        Command::Validate {
            scenario,
            common,
            sets,
        } => validate(&scenario, &common, &sets),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ignite-sim: {e}");
            ExitCode::from(1)
        }
    }
}

/// Writes the snapshot of a window and prints each table's rows, the file's size and the time
/// each part took.
fn extract(
    hub: PathBuf,
    repo: PathBuf,
    [warmup_from, from, to]: [&str; 3],
    scenario: &Path,
    out: &Path,
) -> Result<(), Box<dyn Error>> {
    let time = |text: &str| {
        Timestamp::parse(text).map_err(|_| format!("not an RFC 3339 UTC time: {text}"))
    };
    let args = ExtractArgs {
        hub,
        repo,
        warmup_from: time(warmup_from)?,
        from: time(from)?,
        to: time(to)?,
        classify: Scenario::load(scenario, &[])?.classify,
        now: SystemClock.now(),
    };
    let started = Instant::now();
    let mut clock = || started.elapsed().as_secs_f64();
    let (snapshot, timings) = extract::extract(&args, &mut clock)?;
    if let Some(dir) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    snapshot.write(out)?;
    for (table, rows) in extract::counts(&snapshot) {
        println!("{table:<16} {rows:>10} rows");
    }
    for (part, seconds) in timings {
        println!("{part:<16} {seconds:>10.1} s");
    }
    let bytes = std::fs::metadata(out)?.len();
    #[expect(clippy::cast_precision_loss)]
    let mib = bytes as f64 / (1024.0 * 1024.0);
    println!("{} {mib:.1} MiB", out.display());
    println!("elapsed {:.1} s", started.elapsed().as_secs_f64());
    Ok(())
}

/// The name of a scenario file's report column.
fn stem(path: &Path) -> String {
    path.file_stem().map_or_else(
        || "scenario".to_owned(),
        |s| s.to_string_lossy().into_owned(),
    )
}

/// Runs `named` and prints the report over the first scenario's window.
fn report(snapshot: &Snapshot, named: &[Named], common: &Common) -> Result<(), Box<dyn Error>> {
    let first = named.first().ok_or("no scenario to run")?;
    let (from, to) = first.scenario.window()?;
    let runs = batch::run_all(snapshot, named, common.seed, common.jobs())?;
    let report = ignite_sim::metrics::Report::new(from, to, &runs);
    if common.json {
        println!("{}", report.json());
    } else {
        print!("{}", report.text());
    }
    Ok(())
}

fn run(
    scenarios: &[PathBuf],
    common: &Common,
    sets: &[String],
    explain: Option<&str>,
) -> Result<(), Box<dyn Error>> {
    if let Some(part) = explain.filter(|p| !matches!(*p, "defects" | "builds")) {
        return Err(format!("--explain {part}: known parts are defects and builds").into());
    }
    let snapshot = common.snapshot()?;
    let mut named = Vec::new();
    for path in scenarios {
        let scenario = common.seeded(Scenario::load(path, sets)?);
        for seed in batch::seeds(&scenario, common.seed) {
            match explain {
                Some("defects") => {
                    println!("seed {seed}:");
                    print!("{}", Defects::new(&snapshot, &scenario, seed).explain());
                }
                Some("builds") => {
                    println!("seed {seed}:");
                    print!("{}", Builds::new(&snapshot, &scenario, seed).explain());
                }
                _ => {}
            }
        }
        named.push(Named {
            name: stem(path),
            scenario,
        });
    }
    report(&snapshot, &named, common)
}

fn run_sweep(path: &Path, common: &Common) -> Result<(), Box<dyn Error>> {
    let snapshot = common.snapshot()?;
    let named: Vec<Named> = sweep(path)?
        .into_iter()
        .map(|n| Named {
            name: n.name,
            scenario: common.seeded(n.scenario),
        })
        .collect();
    report(&snapshot, &named, common)
}

fn ablate(
    path: &Path,
    common: &Common,
    sets: &[String],
    checks: Option<String>,
) -> Result<(), Box<dyn Error>> {
    if common.fast && checks.is_some() {
        return Err("`--checks` asks about single checks, which `--fast` does not model".into());
    }
    let snapshot = common.snapshot()?;
    let base = common.seeded(Scenario::load(path, sets)?);
    let what = match checks {
        Some(glob) => Ablation::Checks(glob),
        None => Ablation::Families,
    };
    report(
        &snapshot,
        &batch::ablations(&snapshot, &base, &what),
        common,
    )
}

fn validate(path: &Path, common: &Common, sets: &[String]) -> Result<(), Box<dyn Error>> {
    let snapshot = common.snapshot()?;
    let scenario = common.seeded(Scenario::load(path, sets)?);
    let seeds = batch::seeds(&scenario, common.seed);
    let (text, rows) = ignite_sim::sim::validate::validate(&snapshot, &scenario, &seeds)?;
    if common.json {
        let rows: Vec<serde_json::Value> = rows
            .iter()
            .map(|r| {
                serde_json::json!({
                    "figure": r.name,
                    "recorded": r.recorded,
                    "simulated": r.simulated,
                    "within": r.within,
                })
            })
            .collect();
        println!("{}", serde_json::Value::Array(rows));
    } else {
        print!("{text}");
    }
    Ok(())
}

//! `ignite-sim`: replays a window of Ignite's history under a scenario. See the crate's
//! `lib.rs` for the parts of the model.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use ignite_sim::builds::Builds;
use ignite_sim::defects::Defects;
use ignite_sim::scenario::Scenario;
use ignite_sim::sim;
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
        #[arg(long)]
        snapshot: PathBuf,
        /// Overrides a knob, as `dotted.key=value`; may repeat.
        #[arg(long = "set")]
        sets: Vec<String>,
        /// Runs only this seed, instead of `[sim] seeds` seeds from 0.
        #[arg(long)]
        seed: Option<u64>,
        /// Prints JSON instead of text.
        #[arg(long)]
        json: bool,
        /// Before each seed's run, prints what a part built from the snapshot (`defects` or
        /// `builds`).
        #[arg(long)]
        explain: Option<String>,
    },
    /// Runs every scenario of a sweep file.
    Sweep {
        sweep: PathBuf,
        #[arg(long)]
        snapshot: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Runs a scenario with each family, or each check matching a glob, deleted in turn.
    Ablate {
        scenario: PathBuf,
        #[arg(long)]
        snapshot: PathBuf,
        #[arg(long)]
        families: bool,
        #[arg(long)]
        checks: Option<String>,
    },
    /// Replays the snapshot under the baseline and compares the result with what happened.
    Validate {
        scenario: PathBuf,
        #[arg(long)]
        snapshot: PathBuf,
    },
}

fn main() -> ExitCode {
    match Args::parse().command {
        Command::Run {
            scenarios,
            snapshot,
            sets,
            seed,
            json,
            explain,
        } => match run(&scenarios, &snapshot, &sets, seed, json, explain.as_deref()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("ignite-sim: {e}");
                ExitCode::from(1)
            }
        },
        Command::Extract { .. }
        | Command::Sweep { .. }
        | Command::Ablate { .. }
        | Command::Validate { .. } => {
            eprintln!("not implemented yet");
            ExitCode::from(1)
        }
    }
}

fn run(
    scenarios: &[std::path::PathBuf],
    snapshot: &std::path::Path,
    sets: &[String],
    seed: Option<u64>,
    json: bool,
    explain: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(part) = explain.filter(|p| !matches!(*p, "defects" | "builds")) {
        return Err(format!("--explain {part}: known parts are defects and builds").into());
    }
    let snapshot = Snapshot::open(snapshot)?;
    let mut runs = Vec::new();
    let mut window = None;
    for path in scenarios {
        let scenario = Scenario::load(path, sets)?;
        let seeds: Vec<u64> = match seed {
            Some(seed) => vec![seed],
            None => (0..u64::from(scenario.sim.seeds)).collect(),
        };
        let (from, to) = scenario.window()?;
        window.get_or_insert((from, to));
        let facts = ignite_sim::metrics::Facts {
            floor_billions: scenario.tip.billions,
            ..Default::default()
        };
        let mut per_seed = Vec::new();
        for seed in seeds {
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
            let outcome = sim::run(&snapshot, &scenario, seed)?;
            per_seed.push(ignite_sim::metrics::measure_with(
                &outcome.log,
                from,
                to,
                &facts,
            ));
        }
        let name = path.file_stem().map_or_else(
            || "scenario".to_owned(),
            |s| s.to_string_lossy().into_owned(),
        );
        runs.push((name, per_seed));
    }
    let (from, to) = window.expect("clap requires a scenario");
    let report = ignite_sim::metrics::Report::new(from, to, &runs);
    if json {
        println!("{}", report.json());
    } else {
        print!("{}", report.text());
    }
    Ok(())
}

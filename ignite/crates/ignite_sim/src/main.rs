//! `ignite-sim`: replays a window of Ignite's history under a scenario. See the crate's
//! `lib.rs` for the parts of the model.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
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
    /// Runs one scenario.
    Run {
        scenario: PathBuf,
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
        /// Before each seed's run, prints what a part built from the snapshot (`defects`).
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
            scenario,
            snapshot,
            sets,
            seed,
            json,
            explain,
        } => match run(&scenario, &snapshot, &sets, seed, json, explain.as_deref()) {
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
    scenario: &std::path::Path,
    snapshot: &std::path::Path,
    sets: &[String],
    seed: Option<u64>,
    json: bool,
    explain: Option<&str>,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(part) = explain.filter(|p| *p != "defects") {
        return Err(format!("--explain {part}: known parts are defects").into());
    }
    let scenario = Scenario::load(scenario, sets)?;
    let snapshot = Snapshot::open(snapshot)?;
    let seeds: Vec<u64> = match seed {
        Some(seed) => vec![seed],
        None => (0..u64::from(scenario.sim.seeds)).collect(),
    };
    for seed in seeds {
        if explain.is_some() {
            println!("seed {seed}:");
            print!("{}", Defects::new(&snapshot, &scenario, seed).explain());
        }
        let outcome = sim::run(&snapshot, &scenario, seed)?;
        let (from, to) = scenario.window()?;
        let metrics = ignite_sim::metrics::measure(&outcome.log, from, to);
        if json {
            println!("{}", ignite_sim::metrics::json(&metrics));
        } else {
            println!(
                "seed {seed}: {} events, {} log rows, {} to {}",
                outcome.events,
                outcome.log.len(),
                outcome.started.pt(),
                outcome.ended.pt()
            );
            print!("{}", ignite_sim::metrics::text(&metrics));
        }
    }
    Ok(())
}

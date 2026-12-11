//! The simulator's `extract` part: reads the hub database, read-only, and writes a snapshot of
//! one window (see `crate::snapshot` for each table). The window is the warm-up's start to the
//! window's end; rows outside it are left out, and a time after the window's end (a claim that
//! ended later, a ticket closed later) reads as not yet happened.
//!
//! Each module below fills a group of tables and lists its own assumptions. These hold for all:
//!
//! - Machines are named by their hostnames, as the simulator and the fleet settings name them.
//!   A hub record names a fleet machine by the id its daemon made, which the extractor maps
//!   through the hub's `machines` table; a cloud session's container keeps its `cloud-` name.
//! - No ticket title, body, note, comment text or command output is read into the snapshot.
//!   The `landed` column of a ticket holds a landing note beside its commits and files, and the
//!   note is dropped when the column is parsed.
//! - The design asked for reads through indexed columns only. Two tables have no index the
//!   extractor can use, and each is read in one sequential pass: `results` (about 11 million
//!   rows on 2026-12-11) for the failures, and `check_stats` (about 10 million) for the check
//!   areas. Both passes are timed in the extraction's printout.

mod checks;
mod classify;
mod commands;
mod fleet;
mod pattern;
mod repo;
mod tickets;
mod tips;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::PathBuf;

use ignite_core::time::Timestamp;
use rusqlite::{Connection, OpenFlags, Params, Row};

use crate::scenario::Classify;
use crate::snapshot::{Meta, SCHEMA_VERSION, Snapshot, SnapshotError};

pub use classify::Classifier;
pub use pattern::Pattern;

/// What to extract.
#[derive(Clone, Debug)]
pub struct ExtractArgs {
    /// The hub database, opened with `?mode=ro`.
    pub hub: PathBuf,
    /// The repository checkout, for the configuration files at the window's ends.
    pub repo: PathBuf,
    pub warmup_from: Timestamp,
    pub from: Timestamp,
    pub to: Timestamp,
    /// The rules that mark a ticket as product work.
    pub classify: Classify,
    /// When the extraction ran, for `meta.extracted`.
    pub now: Timestamp,
}

/// How many seconds each part of an extraction took, in the order they ran.
pub type Timings = Vec<(&'static str, f64)>;

/// Reads the window `args` names from the hub. `clock` gives the wall time in seconds, for the
/// timings it returns.
pub fn extract(
    args: &ExtractArgs,
    clock: &mut dyn FnMut() -> f64,
) -> Result<(Snapshot, Timings), SnapshotError> {
    let mut timings = Timings::new();
    let mut last = clock();
    let mut lap = |name: &'static str, timings: &mut Timings| {
        let now = clock();
        timings.push((name, now - last));
        last = now;
    };
    let src = Source::open(args)?;
    let branch = repo::branch(&args.repo)?;
    let warm_commit = repo::commit_at(&args.repo, &branch, args.warmup_from)?;
    let to_commit = repo::commit_at(&args.repo, &branch, args.to)?;
    let (mut manifests, _) = repo::manifests(&args.repo, &warm_commit, "warmup")?;
    let (at_to, config) = repo::manifests(&args.repo, &to_commit, "to")?;
    manifests.extend(at_to);
    // From two days before the warm-up, for tickets that landed just before it.
    let landed = repo::landed(
        &args.repo,
        &branch,
        args.warmup_from.plus_seconds(-2.0 * 86_400.0),
        args.to,
    )?;
    lap("repository", &mut timings);

    let mut snapshot = Snapshot {
        meta: Meta {
            schema_version: SCHEMA_VERSION,
            window_from: args.from,
            window_to: args.to,
            warmup_from: args.warmup_from,
            ignite_commit: src.ignite_commit()?,
            repository_commit: to_commit,
            extracted: args.now,
        },
        manifests,
        ..Snapshot::default()
    };
    snapshot.commands = commands::commands(&src)?;
    lap("commands", &mut timings);
    snapshot.failures = commands::failures(&src, &snapshot.commands)?;
    lap("failures", &mut timings);
    snapshot.builds = commands::builds(&src, &snapshot.commands)?;
    lap("builds", &mut timings);
    let load = fleet::load(&src)?;
    snapshot.machines = fleet::machines(&src, &snapshot.commands, &load, &config)?;
    snapshot.machine_states = fleet::states(&src, &snapshot.machines)?;
    snapshot.outside_load = load.rows;
    lap("machines", &mut timings);
    let classifier = Classifier::new(&args.classify)?;
    let all = tickets::read(&src)?;
    snapshot.tickets = tickets::tickets(&src, &all, &classifier, &landed)?;
    snapshot.edges = tickets::edges(&src, &snapshot.tickets)?;
    let changes = tickets::history(&src, &snapshot.tickets)?;
    snapshot.allocations = tickets::allocations(&src, &all, &snapshot.tickets, &changes);
    snapshot.claims = tickets::claims(&src, &changes)?;
    lap("tickets", &mut timings);
    tips::fill(&src, &all, &mut snapshot)?;
    lap("tips", &mut timings);
    snapshot.checks = checks::checks(&src, &config)?;
    snapshot.check_states = checks::states(&src)?;
    snapshot.check_days = checks::days(&src)?;
    lap("checks", &mut timings);
    snapshot.check_areas = checks::areas(&src, &snapshot.checks)?;
    lap("check areas", &mut timings);
    Ok((snapshot, timings))
}

/// Each table's name and row count.
pub fn counts(s: &Snapshot) -> Vec<(&'static str, usize)> {
    vec![
        ("meta", 1),
        ("machines", s.machines.len()),
        ("machine_states", s.machine_states.len()),
        ("outside_load", s.outside_load.len()),
        ("tickets", s.tickets.len()),
        ("allocations", s.allocations.len()),
        ("edges", s.edges.len()),
        ("claims", s.claims.len()),
        ("commands", s.commands.len()),
        ("failures", s.failures.len()),
        ("builds", s.builds.len()),
        ("tips", s.tips.len()),
        ("tip_rounds", s.tip_rounds.len()),
        ("tip_round_spans", s.tip_round_spans.len()),
        ("tip_costs", s.tip_costs.len()),
        ("regressions", s.regressions.len()),
        ("fix_outcomes", s.fix_outcomes.len()),
        ("reverts", s.reverts.len()),
        ("emergencies", s.emergencies.len()),
        ("checks", s.checks.len()),
        ("check_areas", s.check_areas.len()),
        ("check_days", s.check_days.len()),
        ("check_states", s.check_states.len()),
        ("flakes", s.flakes.len()),
        ("explore", s.explore.len()),
        ("manifests", s.manifests.len()),
    ]
}

/// The open hub database and what every part needs to read it.
pub(crate) struct Source<'a> {
    conn: Connection,
    args: &'a ExtractArgs,
    /// Machine names by the ids the daemons made.
    names: BTreeMap<String, String>,
}

impl<'a> Source<'a> {
    fn open(args: &'a ExtractArgs) -> Result<Self, SnapshotError> {
        let uri = format!("file:{}?mode=ro", args.hub.display());
        let conn = Connection::open_with_flags(
            &uri,
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_URI
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| SnapshotError(format!("{}: {e}", args.hub.display())))?;
        let mut src = Source {
            conn,
            args,
            names: BTreeMap::new(),
        };
        src.names = src
            .all("SELECT id, name FROM machines", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .into_iter()
            .collect();
        Ok(src)
    }

    /// A machine's name: the hostname for a daemon's id, else the text as recorded.
    fn name(&self, machine: &str) -> String {
        self.names
            .get(machine)
            .cloned()
            .unwrap_or_else(|| machine.to_owned())
    }

    /// The warm-up's start and the window's end, as the hub writes times.
    fn bounds(&self) -> (String, String) {
        (self.args.warmup_from.to_string(), self.args.to.to_string())
    }

    fn all<T, P: Params>(
        &self,
        sql: &str,
        params: P,
        f: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>, SnapshotError> {
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map(params, f)?;
        Ok(rows.collect::<rusqlite::Result<Vec<T>>>()?)
    }

    /// The Ignite commit that made the last record before the window's end.
    fn ignite_commit(&self) -> Result<String, SnapshotError> {
        let (_, to) = self.bounds();
        let found = self.all(
            "SELECT ignite FROM records WHERE at < ?1 ORDER BY at DESC LIMIT 1",
            [to],
            |r| r.get::<_, String>(0),
        )?;
        Ok(found.into_iter().next().unwrap_or_default())
    }
}

fn time(text: &str) -> Result<Timestamp, SnapshotError> {
    Timestamp::parse(text).map_err(|_| SnapshotError(format!("not a time: {text:?}")))
}

/// `text` as a time when it is before `to`; a later time has not happened in the window.
fn before(text: Option<&str>, to: Timestamp) -> Result<Option<Timestamp>, SnapshotError> {
    Ok(text.map(time).transpose()?.filter(|&t| t < to))
}

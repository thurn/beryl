//! Small snapshots built in code, for tests. Times are given in hours after the warm-up's start;
//! the default window warms up from 2026-12-01 00:00 PT, measures from 2026-12-03 00:00 PT to
//! 2026-12-08 00:00 PT (the baseline scenario's window), and names nothing of any repository.

use std::path::Path;

use ignite_core::time::Timestamp;

use crate::snapshot::{
    Check, CheckArea, Claim, Command, Failure, FixOutcome, Machine, Meta, Regression,
    SCHEMA_VERSION, Snapshot, SnapshotError, Ticket, Tip,
};

/// Builds a [`Snapshot`] row by row.
#[derive(Clone, Debug)]
pub struct FixtureBuilder {
    snapshot: Snapshot,
    next_command: i64,
}

impl Default for FixtureBuilder {
    fn default() -> Self {
        Self::new()
    }
}

fn time(text: &str) -> Timestamp {
    Timestamp::parse(text).expect("fixture times are valid")
}

impl FixtureBuilder {
    pub fn new() -> Self {
        let warmup = time("2026-12-01T08:00:00Z");
        FixtureBuilder {
            snapshot: Snapshot {
                meta: Meta {
                    schema_version: SCHEMA_VERSION,
                    window_from: time("2026-12-03T08:00:00Z"),
                    window_to: time("2026-12-08T08:00:00Z"),
                    warmup_from: warmup,
                    ignite_commit: "ignite0".to_owned(),
                    repository_commit: "repo0".to_owned(),
                    extracted: time("2026-12-08T09:00:00Z"),
                },
                ..Snapshot::default()
            },
            next_command: 1,
        }
    }

    /// The moment `hours` after the warm-up's start.
    pub fn at(&self, hours: f64) -> Timestamp {
        self.snapshot.meta.warmup_from.plus_seconds(hours * 3600.0)
    }

    /// Sets the warm-up start and the measured window.
    #[must_use]
    pub fn window(mut self, warmup_from: Timestamp, from: Timestamp, to: Timestamp) -> Self {
        self.snapshot.meta.warmup_from = warmup_from;
        self.snapshot.meta.window_from = from;
        self.snapshot.meta.window_to = to;
        self
    }

    /// A fleet machine of speed 1.0 with `cores` cores and `workers` worker slots.
    #[must_use]
    pub fn machine(mut self, name: &str, cores: u32, workers: u32) -> Self {
        self.snapshot.machines.push(Machine {
            name: name.to_owned(),
            os: "linux".to_owned(),
            physical_cores: cores,
            logical_cores: cores,
            memory_mb: 32_768,
            speed: 1.0,
            tip_build_cores: cores.div_ceil(2),
            worker_slots: workers,
            tree_slots: workers + 1,
            kind: "fleet".to_owned(),
            first: None,
            last: None,
        });
        self
    }

    /// A task ticket created at the warm-up's start that changed `files` in `areas`.
    #[must_use]
    pub fn ticket(mut self, id: &str, product: bool, areas: &[&str]) -> Self {
        let created = self.at(0.0);
        self.snapshot.tickets.push(Ticket {
            id: id.to_owned(),
            parent: None,
            epic: None,
            labels: Vec::new(),
            priority: 2,
            kind: "task".to_owned(),
            created,
            closed: None,
            estimate_minutes: None,
            product,
            commits: Vec::new(),
            files: areas.iter().map(|a| format!("{a}/lib.rs")).collect(),
            areas: areas.iter().map(|a| (*a).to_owned()).collect(),
        });
        self
    }

    /// A claim of `ticket` by `session` on `machine`, between the hours given.
    #[must_use]
    pub fn claim(
        mut self,
        ticket: &str,
        session: &str,
        machine: &str,
        hours: (f64, f64),
        how: &str,
    ) -> Self {
        let (claimed, ended) = (self.at(hours.0), self.at(hours.1));
        self.snapshot.claims.push(Claim {
            ticket: ticket.to_owned(),
            session: session.to_owned(),
            machine: machine.to_owned(),
            provider: "claude".to_owned(),
            claimed,
            ended: Some(ended),
            how: how.to_owned(),
        });
        self
    }

    /// A command of `session`'s claim on `ticket`, started at `hour`, that passed. Its id is
    /// the next in sequence from 1.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn command(
        mut self,
        machine: &str,
        ticket: &str,
        session: &str,
        verb: &str,
        class: &str,
        family: Option<&str>,
        hour: f64,
        wall_cpu_s: (f64, f64),
    ) -> Self {
        let started = self.at(hour);
        self.snapshot.commands.push(Command {
            id: self.next_command,
            machine: machine.to_owned(),
            ticket: Some(ticket.to_owned()),
            session: Some(session.to_owned()),
            tree: Some(format!("tree-{session}")),
            verb: verb.to_owned(),
            class: class.to_owned(),
            family: family.map(str::to_owned),
            started,
            queued_s: 0.0,
            wall_s: wall_cpu_s.0,
            cpu_s: wall_cpu_s.1,
            instructions: None,
            peak_mb: 512,
            outcome: Some("pass".to_owned()),
            commit_sha: None,
        });
        self.next_command += 1;
        self
    }

    /// A regression check of `family` costing `billions` billion instructions, on.
    #[must_use]
    pub fn check(mut self, name: &str, family: &str, billions: f64) -> Self {
        self.snapshot.checks.push(Check {
            name: name.to_owned(),
            family: family.to_owned(),
            kind: "regression".to_owned(),
            platform: None,
            state: "on".to_owned(),
            median_cost: Some(billions),
            unit: "instructions".to_owned(),
            protected: false,
        });
        self
    }

    /// `check`'s runs and failures after changes to `area`.
    #[must_use]
    pub fn record(mut self, check: &str, area: &str, runs: u32, failures: u32) -> Self {
        let family = self
            .snapshot
            .checks
            .iter()
            .find(|c| c.name == check)
            .map_or_else(String::new, |c| c.family.clone());
        self.snapshot.check_areas.push(CheckArea {
            check_name: Some(check.to_owned()),
            family,
            area: area.to_owned(),
            runs,
            failures,
            checks: 1,
        });
        self
    }

    /// A tip first seen at `seen` hours, verified at `verified` hours when given.
    #[must_use]
    pub fn tip(mut self, commit: &str, seen: f64, verified: Option<f64>, state: &str) -> Self {
        let seen = self.at(seen);
        let verified = verified.map(|h| self.at(h));
        self.snapshot.tips.push(Tip {
            commit_sha: commit.to_owned(),
            seen,
            verified,
            state: state.to_owned(),
        });
        self
    }

    /// A regression of `check` that `first_bad` brought, filed as `ticket` at `filed` hours.
    #[must_use]
    pub fn regression(
        mut self,
        check: &str,
        ticket: &str,
        first_bad: &str,
        last_good: &str,
        filed: f64,
    ) -> Self {
        let created = self.at(filed);
        self.snapshot.regressions.push(Regression {
            check_name: check.to_owned(),
            ticket: ticket.to_owned(),
            first_bad: first_bad.to_owned(),
            last_good: last_good.to_owned(),
            state: "open".to_owned(),
            platform: None,
            culprit_ticket: None,
            created: Some(created),
            closed: None,
        });
        self
    }

    /// A defect: `check` failed in `command` (flaky when the rerun passed), and, when `fixed`
    /// gives a ticket and hour, that ticket's product fix closed it.
    #[must_use]
    pub fn defect(
        mut self,
        command: i64,
        check: &str,
        flaky: bool,
        fixed: Option<(&str, f64)>,
    ) -> Self {
        let family = self
            .snapshot
            .checks
            .iter()
            .find(|c| c.name == check)
            .map_or_else(String::new, |c| c.family.clone());
        self.snapshot.failures.push(Failure {
            command,
            check_name: check.to_owned(),
            family,
            platform: None,
            flaky,
        });
        if let Some((ticket, hour)) = fixed {
            let at = self.at(hour);
            self.snapshot.fix_outcomes.push(FixOutcome {
                check_name: check.to_owned(),
                ticket: ticket.to_owned(),
                at,
                outcome: "product".to_owned(),
                source: if flaky { "flaky" } else { "regression" }.to_owned(),
                first_bad: None,
                fixing_commit: None,
            });
        }
        self
    }

    /// The snapshot so far, for rows no helper writes.
    pub fn snapshot_mut(&mut self) -> &mut Snapshot {
        &mut self.snapshot
    }

    pub fn build(self) -> Snapshot {
        self.snapshot
    }

    /// Writes the snapshot to `path` and returns it.
    pub fn write(self, path: &Path) -> Result<Snapshot, SnapshotError> {
        self.snapshot.write(path)?;
        Ok(self.snapshot)
    }
}

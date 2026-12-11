//! Probe turns: running one, acting on its result, keeping a pass across a daemon restart, and
//! the order the apps are probed in.
//!
//! The daemon restarts into each release that changes its code, about 28 times a day. It used
//! to withhold an app's slots after every restart until a new probe passed, and on a loaded
//! machine that probe waited for a core behind builds and behind the probes of apps that take no
//! work: on 2026-12-10 multivac offered no `claude` slot for 9 minutes after one restart, with 3
//! slots free and 84 tickets ready. So a pass is stored with the identity of the CLI program it
//! ran, and a restarted daemon keeps it while the program is unchanged and the pass is under
//! [`PASS_KEEPS_S`] old. Probes run without waiting for cores, and the apps the fleet lets take
//! work are probed first.

use std::time::UNIX_EPOCH;

use ignite_core::cli::{CliApp, HoldReason, TurnEnd, TurnSpec};
use ignite_core::protocol::Class;
use ignite_core::time::Timestamp;
use ignite_core::traits::{CommandSpec, Result};
use ignite_store::local::cli_probes;
use ignite_store::local::rows::CliProbe;

use super::{
    Health, PROBE_HANG_S, PROBE_PROMPT, Probe, hold_cause, hold_row, probe_model,
    reports_plan_usage, store_error,
};
use crate::doctor::{Host as _, NativeHost};
use crate::server::Context;

/// How long a stored pass lets a restarted daemon offer an app's slots without a new probe. A
/// login can lapse without the program changing, so a pass older than a day is probed again.
/// A turn that fails for such a reason also puts the app on a hold, which forgets the pass.
pub const PASS_KEEPS_S: f64 = 86_400.0;

/// Names a CLI program as it is now, from the program name in `[pool.cli.<app>]`; `None` when
/// it cannot be found.
pub type Identify = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// The program on the PATH, its links resolved, with its size and modification time. An update
/// of the CLI changes one of them: the native Claude installer links the command to a file
/// named for its version, and a package manager rewrites the file.
pub fn program_identity(program: &str) -> Option<String> {
    let path = NativeHost.tool_path(program)?;
    let resolved = ignite_os::paths::canonicalize(&path).unwrap_or(path);
    let metadata = std::fs::metadata(&resolved).ok()?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some(format!(
        "{} {} {modified}",
        resolved.display(),
        metadata.len()
    ))
}

impl Health {
    /// The identity of `name`'s CLI program now.
    fn identity(&self, ctx: &Context, name: &str) -> Option<String> {
        let program = ctx.config.cli_program(name)?;
        (self.identify)(&program.program)
    }

    /// Keeps the pass an earlier daemon stored for `name` when its CLI program is unchanged and
    /// the pass is under [`PASS_KEEPS_S`] old, so its slots are offered without a new probe.
    /// Returns whether it was kept.
    pub(super) fn restore(&self, ctx: &Context, name: &str, now: Timestamp) -> bool {
        let Some(identity) = self.identity(ctx, name) else {
            return false;
        };
        let stored = match self.pool.with_database(|conn| cli_probes::get(conn, name)) {
            Ok(stored) => stored,
            Err(error) => {
                eprintln!("ignite: the last {name} probe not read: {error}");
                return false;
            }
        };
        let kept = stored.is_some_and(|row| {
            row.program == identity
                && Timestamp::parse(&row.passed_at)
                    .is_ok_and(|at| now.seconds_since(at) < PASS_KEEPS_S)
        });
        if kept {
            self.probed().insert(name.to_owned());
        }
        kept
    }

    /// Stores a pass of `name`'s probe with its program's identity, for the next daemon.
    fn remember_pass(&self, ctx: &Context, name: &str, now: Timestamp) -> Result<()> {
        let identity = self.identity(ctx, name);
        self.pool
            .with_database(|conn| match &identity {
                Some(program) => cli_probes::put(
                    conn,
                    &CliProbe {
                        app: name.to_owned(),
                        program: program.clone(),
                        passed_at: now.to_string(),
                    },
                ),
                None => cli_probes::forget(conn, name),
            })
            .map_err(|e| store_error(&e))
    }

    /// `apps` in the order their probes run: first those the fleet lets take unpinned work
    /// and that are on no usage hold, then the rest (pinned only, off, or on a usage hold), each
    /// group in the order given. With no fleet notice stored, the order is unchanged.
    pub(super) fn probe_order<'a>(
        &self,
        apps: &[(&'a str, &'a dyn CliApp)],
        now: Timestamp,
    ) -> Vec<(&'a str, &'a dyn CliApp)> {
        let providers = crate::fleet_notice::current(&self.pool)
            .map(|notice| notice.providers)
            .unwrap_or_default();
        let usage_holds = crate::dispatchd::usage_holds(&self.pool, now);
        let takes_work = |name: &str| {
            providers
                .get(name)
                .copied()
                .unwrap_or_default()
                .takes_ticket(false)
                && !usage_holds.contains_key(name)
        };
        let mut ordered = apps.to_vec();
        ordered.sort_by_key(|&(name, _)| !takes_work(name));
        ordered
    }

    /// Runs one probe turn of `app` in the Ignite home and waits for it.
    pub(super) fn probe(&self, ctx: &Context, name: &str, app: &dyn CliApp) -> Probe {
        let failed = |reason, message: String| Probe::Failed {
            end: TurnEnd::Hold { reason, message },
        };
        let Some(program) = ctx.config.cli_program(name) else {
            return failed(
                HoldReason::ProgramMissing,
                format!("ignite.toml has no [pool.cli.{name}] table"),
            );
        };
        let Some(model) = probe_model(&ctx.config, name) else {
            return failed(
                HoldReason::ModelRefused,
                format!("[pool.models.{name}] names no model"),
            );
        };
        let spec = TurnSpec {
            app: name.to_owned(),
            program: program.program.clone(),
            args: program.args.clone(),
            model,
            effort: None,
            transcript: None,
            new_transcript: None,
            prompt: PROBE_PROMPT.to_owned(),
        };
        let cwd = self.home.join("probe");
        if let Err(error) = std::fs::create_dir_all(&cwd) {
            return failed(
                HoldReason::ProgramMissing,
                format!("{} could not be made: {error}", cwd.display()),
            );
        }
        let started = ctx.clock.now();
        let launcher = self.probe_launcher.as_ref().unwrap_or(&ctx.launcher);
        let result = launcher.run(&CommandSpec {
            args: app.command(&spec),
            cwd,
            env: crate::clid::browser::no_browser_env(&self.home),
            class: Class::Agent,
            cores: 0,
            resources: Vec::new(),
            grows: false,
            tree: None,
            ticket: None,
            hang_limit_s: Some(PROBE_HANG_S),
            reserve: None,
        });
        let output = std::fs::read_to_string(&result.output).unwrap_or_default();
        let events = app.read(&output);
        let end = if result.hung {
            TurnEnd::Interrupted
        } else {
            app.classify(&events, result.exit)
        };
        if matches!(end, TurnEnd::PlanLimit { .. }) && !reports_plan_usage(program.dialect(name)) {
            return Probe::Failed { end };
        }
        let now = ctx.clock.now();
        if let Err(error) = self.record_usage(ctx, name, &events.usage, now) {
            eprintln!("ignite: usage of a {name} probe not stored: {error}");
        }
        self.record_codex_usage(ctx, name, &events, Some(started));
        let agy_samples = self.record_agy_usage(ctx, name);
        let limit_samples = if agy_samples.is_empty() {
            &events.usage
        } else {
            &agy_samples
        };
        match end {
            TurnEnd::Clean => Probe::Passed,
            TurnEnd::PlanLimit { window } => {
                if let Err(error) =
                    self.plan_limit(ctx, name, window.as_deref(), limit_samples, now)
                {
                    eprintln!("ignite: plan-limit sample of a {name} probe not stored: {error}");
                }
                Probe::Passed
            }
            end => Probe::Failed { end },
        }
    }

    /// Probes `app` and acts on the result: a pass ends its hold, if any, and lets its slots be
    /// offered; a failure records the probe's time and cause and starts a hold if needed.
    pub(super) fn probe_and_apply(&self, ctx: &Context, name: &str, app: &dyn CliApp) {
        let outcome = self.probe(ctx, name, app);
        let now = ctx.clock.now();
        match &outcome {
            Probe::Passed => match self
                .clear_reported(ctx, name)
                .and_then(|()| self.remember_pass(ctx, name, now))
                .and_then(|()| self.end_hold(name, now))
            {
                Ok(resumed) if resumed > 0 => {
                    eprintln!("ignite: a {name} probe passed; {resumed} parked slots queued");
                }
                Ok(_) => {}
                Err(error) => eprintln!("ignite: the {name} CLI hold was not ended: {error}"),
            },
            Probe::Failed { end } => {
                let (reason, message) = hold_cause(end);
                let mut row = hold_row(name, reason, &message, None, now);
                row.probed_at.clone_from(&row.since);
                row.probe_reason = Some(row.reason.clone());
                row.probe_message.clone_from(&row.message);
                if let Err(error) = self.record_hold(&row) {
                    eprintln!("ignite: the {name} CLI hold was not stored: {error}");
                }
            }
        }
    }
}

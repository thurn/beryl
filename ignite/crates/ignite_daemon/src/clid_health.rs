//! Tracks CLI holds, probes, plan usage and turn costs.
//!
//! - A CLI hold (a row of `cli_holds`) means the app's turns fail for a reason that is not the
//!   session's own: the CLI is not logged in, refuses the model, is missing, exits before its
//!   first line, meets an API error or reaches a plan limit outside the Claude dialect.
//!   A hold blocks new turns ([`Health::may_start`]) and hand-offs ([`Health::offers`]). Slots
//!   blocked from starting their next turn are parked with their tickets held.
//! - Each hold posts one desktop notification when it starts and sends one justiciar report,
//!   tried again each [`Health::tick`] until the hub takes it. When a probe ends a reported
//!   hold, the daemon tells the hub before it offers the app's slots again, and the hub closes
//!   the ticket if no worker has claimed it.
//! - A probe turn is a one-word turn on the cheapest tier of `[pool.models.<app>]`, run in the
//!   Ignite home and never in the checkout, without waiting for cores. One runs for every app in
//!   CLI mode when the daemon starts, before the app's slots are first offered, unless a pass is
//!   stored for the same CLI program from the last day (see `clid_health_probe.rs`), and one
//!   every [`PROBE_EVERY_S`] while the app is held. A probe that succeeds ends the hold so
//!   parked slots can start their next turn after checking that their ticket claims are still
//!   current.
//! - A Claude-dialect turn that reaches its plan limit stores a 100% sample for the window,
//!   so the hub stops affected hand-offs for that provider until the window resets.
//! - Claude streams usage samples during a turn. Codex saves them to its session transcript.
//!   The daemon stores both as rows of `plan_usage` and sends them to the hub.
//! - Each turn's cost and token counts go to the hub's metrics under [`TURN_SOURCE`], with its
//!   ticket, through the outbox, so none is lost while the hub is down.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use ignite_core::cli::{CliApp, Hold, HoldReason, ProbeFailure, SlotState, TurnEnd, UsageSample};
use ignite_core::config::Config;
use ignite_core::plan_usage::parse_resets_at;
use ignite_core::protocol::hub::{JusticiarCleared, JusticiarRecovery, JusticiarReport};
use ignite_core::time::Timestamp;
use ignite_core::traits::{Error, Launcher, Result};
use ignite_store::local::rows::{CliHold, PlanUsage};
use ignite_store::local::{cli_probes, cli_slots, plan_usage};

use crate::pool::Pool;
use crate::server::Context;

fn requirements_met(ctx: &Context, name: &str) -> bool {
    let home = ignite_core::config::home_dir(|name| std::env::var_os(name));
    ctx.config
        .cli_program(name)
        .is_none_or(|program| program.requirements_met(home.as_deref()))
}

/// Seconds between probe turns while an app is on a CLI hold.
pub const PROBE_EVERY_S: f64 = 300.0;
/// The prompt of a probe turn.
pub const PROBE_PROMPT: &str = "Reply with the single word: ready";
/// Seconds a probe turn may run before its supervisor ends it.
pub const PROBE_HANG_S: u64 = 300;
/// The source under which each turn's cost is posted to the hub's metrics.
pub const TURN_SOURCE: &str = "cli_turn";
/// The tiers a probe prefers, cheapest first. An app whose `[pool.models.<app>]` names none of
/// them probes on its first tier.
pub const PROBE_TIERS: [&str; 4] = ["light", "haiku", "sonnet", "opus"];
/// How long a plan-limit sample holds when nothing says when its window resets: long enough
/// not to hand out tickets that would meet the limit again at once, short enough that a wrong
/// guess costs an hour at most.
pub const UNKNOWN_RESET_S: f64 = 3600.0;
const PLAN_LIMIT_MESSAGE: &str = "The plan's limit was reached.";

#[path = "clid_agy_usage.rs"]
mod agy_usage;
#[path = "clid_codex_usage.rs"]
mod codex_usage;
#[path = "clid_health_effects.rs"]
mod effects;
#[path = "clid_health_probe.rs"]
mod probe;

pub use effects::{HealthEffects, record_turn};
pub use probe::{Identify, PASS_KEEPS_S, program_identity};

/// Whether a CLI dialect reports plan-window usage samples so a `PlanLimit` end posts a
/// 100% sample instead of putting the provider on a local CLI hold.
fn reports_plan_usage(dialect: &str) -> bool {
    matches!(dialect, "claude" | "agy")
}

/// The start of the `park_reason` the loop gives a slot that a CLI hold parked (see `end`).
const HOLD_PARK_PREFIX: &str = "CLI hold (";
/// What `decide` says when it parks a turn that would have started during a hold.
const DECIDE_HOLD_TEXT: &str = " is on a CLI hold (";

/// Whether a probe turn for the app on `hold` is due at `now`, given when the last one ran:
/// [`PROBE_EVERY_S`] after the later of that and the hold's start.
pub fn probe_due(hold: &Hold, last_probe: Option<Timestamp>, now: Timestamp) -> bool {
    let last = last_probe.map_or(hold.since, |at| at.max(hold.since));
    now.seconds_since(last) >= PROBE_EVERY_S
}

/// The `park_reason` of a slot parked by `hold`. A slot parked with this reason starts its next
/// turn when the hold ends.
pub fn hold_park_reason(hold: &Hold) -> String {
    format!(
        "{HOLD_PARK_PREFIX}{}): {}",
        hold.reason.as_str(),
        hold.message
    )
}

/// Whether a slot's `park_reason` says a CLI hold parked it: [`hold_park_reason`]'s text, or the
/// report `decide` gives a turn it did not start because the app was held. Any other parked
/// slot waits for a person.
pub fn parked_by_hold(reason: Option<&str>) -> bool {
    reason.is_some_and(|text| text.starts_with(HOLD_PARK_PREFIX) || text.contains(DECIDE_HOLD_TEXT))
}

/// The label `get_usage` gives the window the CLI calls `window`: `seven_day` is
/// "Weekly · all models", `five_hour` is "5-hour", `seven_day_<family>` is
/// "Weekly · <Family>", and any other window keeps its own name, which holds every hand-off for its
/// provider (see `ignite_core::plan_usage`).
pub fn window_label(window: &str) -> String {
    match window {
        "seven_day" => "Weekly · all models".to_owned(),
        "five_hour" => ignite_core::plan_usage::FIVE_HOUR_LABEL.to_owned(),
        other => match other.strip_prefix("seven_day_") {
            Some(family) if !family.is_empty() => {
                let mut chars = family.chars();
                let first = chars.next().map(|c| c.to_uppercase().collect::<String>());
                format!("Weekly · {}{}", first.unwrap_or_default(), chars.as_str())
            }
            _ => other.to_owned(),
        },
    }
}

/// A utilization from 0 to 1 as a percentage, rounded to hundredths so that 0.81 is 81.
fn percent(utilization: f64) -> f64 {
    (utilization * 10_000.0).round() / 100.0
}

/// The `plan_usage` rows of a turn's usage samples, one per sample.
fn usage_rows(
    provider: &str,
    samples: &[UsageSample],
    machine: &str,
    now: Timestamp,
) -> Vec<PlanUsage> {
    samples
        .iter()
        .map(|sample| PlanUsage {
            id: 0,
            at: now.to_string(),
            machine: machine.to_owned(),
            status: "ok".to_owned(),
            label: Some(window_label(&sample.window)),
            percent_used: Some(percent(sample.utilization)),
            resets_at: sample.resets_at.clone(),
            note: sample
                .status
                .as_deref()
                .filter(|status| *status != "allowed")
                .map(|status| format!("CLI status {status}")),
            posted: 0,
            provider: provider.to_owned(),
        })
        .collect()
}

/// The model ID a probe of `app` runs on: the cheapest of [`PROBE_TIERS`] that
/// `[pool.models.<app>]` names, else its first tier, else the cheapest tier's own name.
pub fn probe_model(config: &Config, app: &str) -> Option<String> {
    let Some(table) = config.pool.models.get(app) else {
        return PROBE_TIERS.first().map(|tier| (*tier).to_owned());
    };
    PROBE_TIERS
        .iter()
        .find_map(|tier| table.get(*tier))
        .or_else(|| table.values().next())
        .cloned()
}

/// The model a worker uses for an untiered ticket: the app's `light` model, else its `sonnet`
/// model for a table written before the semantic tiers existed.
pub fn default_model(config: &Config, app: &str) -> Option<String> {
    let table = config.pool.models.get(app);
    table
        .and_then(|table| table.get("light").or_else(|| table.get("sonnet")).cloned())
        .or_else(|| table.is_none().then(|| "sonnet".to_owned()))
        .or_else(|| probe_model(config, app))
}

fn store_error(error: &ignite_store::StoreError) -> Error {
    Error::Io(error.to_string())
}

/// The hold a `cli_holds` row stores. A reason this build does not know still holds, as an API
/// error, so that a newer build's hold is never ignored.
pub(super) fn hold_of(row: &CliHold, fallback_since: Timestamp) -> Hold {
    let reason = HoldReason::parse(&row.reason).unwrap_or(HoldReason::ApiError);
    Hold {
        app: row.app.clone(),
        reason,
        since: row
            .since
            .as_deref()
            .and_then(|at| Timestamp::parse(at).ok())
            .unwrap_or(fallback_since),
        cli_version: row.cli_version.clone(),
        message: row.message.clone().unwrap_or_default(),
        latest_probe_failure: row.probe_reason.as_deref().map(|reason| ProbeFailure {
            reason: HoldReason::parse(reason).unwrap_or(HoldReason::ApiError),
            message: row.probe_message.clone().unwrap_or_default(),
        }),
    }
}

/// Whether a probe that ran after `row`'s hold started has failed. A hold that a failed probe
/// started has `probed_at` equal to `since`, so it waits for the next probe too.
fn probe_confirmed(row: &CliHold) -> bool {
    let at = |field: &Option<String>| field.as_deref().and_then(|t| Timestamp::parse(t).ok());
    matches!((at(&row.since), at(&row.probed_at)), (Some(since), Some(probed)) if probed > since)
}

fn hold_row(
    app: &str,
    reason: HoldReason,
    message: &str,
    cli_version: Option<&str>,
    now: Timestamp,
) -> CliHold {
    CliHold {
        app: app.to_owned(),
        reason: reason.as_str().to_owned(),
        since: Some(now.to_string()),
        cli_version: cli_version.map(str::to_owned),
        message: Some(first_line(message)),
        probed_at: None,
        reported: 0,
        probe_reason: None,
        probe_message: None,
    }
}

/// The first line of `text`, at most 200 characters.
fn first_line(text: &str) -> String {
    text.lines()
        .next()
        .unwrap_or("")
        .chars()
        .take(200)
        .collect()
}

/// How a probe turn went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Probe {
    /// The turn ended cleanly, or at the plan's limit, which also shows the CLI works.
    Passed,
    /// The turn failed; `end` is how it ended.
    Failed { end: TurnEnd },
}

/// Posts a desktop notification with a title and text.
pub type Notify = Box<dyn Fn(&str, &str) + Send + Sync>;

/// Each app's CLI hold and probe, over the daemon's local database.
pub struct Health {
    pool: Arc<Pool>,
    /// The Ignite home, where probe turns run.
    home: PathBuf,
    /// The machine's hostname, for notifications and reports.
    host: String,
    notify: Notify,
    /// Names the CLI program on the PATH as it is now (see [`probe::program_identity`]).
    identify: Identify,
    /// Runs probe turns. `None` runs them through the context's launcher.
    probe_launcher: Option<Arc<dyn Launcher>>,
    /// The apps a probe has passed for since the daemon started, or whose stored pass the
    /// daemon kept ([`Health::restore`]). Only these are offered.
    probed: Mutex<BTreeSet<String>>,
    /// Each reported hold that a probe ended and whose end the hub has not yet taken, as its
    /// app and its report's evidence (see [`Health::send_cleared`]).
    cleared: Mutex<BTreeSet<(String, String)>>,
}

impl Health {
    pub fn new(pool: Arc<Pool>, home: PathBuf, host: String) -> Health {
        Health {
            pool,
            home,
            host,
            notify: Box::new(ignite_os::notify::post),
            identify: Box::new(probe::program_identity),
            probe_launcher: None,
            probed: Mutex::new(BTreeSet::new()),
            cleared: Mutex::new(BTreeSet::new()),
        }
    }

    /// Posts notifications through `notify` instead of the system's.
    #[must_use]
    pub fn with_notify(mut self, notify: Notify) -> Health {
        self.notify = notify;
        self
    }

    /// Names CLI programs through `identify` instead of reading the PATH.
    #[must_use]
    pub fn with_identify(mut self, identify: Identify) -> Health {
        self.identify = identify;
        self
    }

    /// Runs probe turns through `launcher`, such as one that starts them without waiting for
    /// cores ([`crate::supervise::Unscheduled`]).
    #[must_use]
    pub fn with_probe_launcher(mut self, launcher: Arc<dyn Launcher>) -> Health {
        self.probe_launcher = Some(launcher);
        self
    }

    fn probed(&self) -> std::sync::MutexGuard<'_, BTreeSet<String>> {
        self.probed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every app's CLI hold. A database that cannot be read reports none, and says so.
    pub fn holds(&self) -> Vec<Hold> {
        match self.pool.with_database(|conn| cli_slots::holds(conn)) {
            Ok(rows) => rows
                .iter()
                .map(|row| hold_of(row, Timestamp::EPOCH))
                .collect(),
            Err(error) => {
                eprintln!("ignite: CLI holds not read: {error}");
                Vec::new()
            }
        }
    }

    /// `app`'s CLI hold, if it is on one.
    pub fn hold(&self, app: &str) -> Option<Hold> {
        self.holds().into_iter().find(|hold| hold.app == app)
    }

    /// Whether a turn may start for `app`: it is on no CLI hold.
    pub fn may_start(&self, app: &str) -> bool {
        self.hold(app).is_none()
    }

    /// Whether `app`'s slots may be offered to the hub: a probe has passed since the daemon
    /// started, or an earlier daemon's pass was kept, and the app is on no CLI hold.
    pub fn offers(&self, app: &str) -> bool {
        self.probed().contains(app) && self.may_start(app)
    }

    /// Puts `app` on a CLI hold, unless it is on one already. A new hold posts its
    /// notification at once; its justiciar report goes at the next [`Health::tick`]. Returns
    /// whether the hold is new.
    pub fn start_hold(
        &self,
        app: &str,
        reason: HoldReason,
        message: &str,
        cli_version: Option<&str>,
        now: Timestamp,
    ) -> Result<bool> {
        self.record_hold(&hold_row(app, reason, message, cli_version, now))
    }

    fn record_hold(&self, row: &CliHold) -> Result<bool> {
        let new = {
            let _admission = super::lock(&self.pool.cli_admission);
            self.pool
                .with_database(|conn| {
                    cli_probes::forget(conn, &row.app)?;
                    cli_slots::record_hold(conn, row)
                })
                .map_err(|e| store_error(&e))?
        };
        if new {
            let hold = hold_of(row, Timestamp::EPOCH);
            let app = &hold.app;
            (self.notify)(
                &format!("Ignite holds {app} CLI workers on {}", self.host),
                &format!(
                    "{}: {}{}. No {app} turn starts until a probe turn passes; one runs every 5 \
                     minutes.",
                    hold.reason.as_str(),
                    hold.message,
                    version_note(hold.cli_version.as_deref())
                ),
            );
        }
        Ok(new)
    }

    /// Ends `app`'s hold and queues the slots it parked. Each goes to `backing_off` with its
    /// resume time at `now`, keeping its park reason so the next turn checks its claim.
    /// A slot whose last turn printed nothing gets that turn's prompt again. A slot with no
    /// prompt waiting is told its last turn failed. Returns how many slots were queued.
    pub fn end_hold(&self, app: &str, now: Timestamp) -> Result<u32> {
        self.probed().insert(app.to_owned());
        self.pool
            .with_database(|conn| -> ignite_store::Result<u32> {
                cli_slots::end_hold(conn, app)?;
                let mut resumed = 0;
                for mut slot in cli_slots::list(conn)? {
                    if slot.app != app
                        || slot.state != SlotState::Parked.as_str()
                        || !parked_by_hold(slot.park_reason.as_deref())
                    {
                        continue;
                    }
                    if slot.next_prompt.is_none() {
                        slot.next_prompt = Some(resume_prompt(conn, &slot)?);
                    }
                    SlotState::BackingOff.as_str().clone_into(&mut slot.state);
                    slot.resume_at = Some(now.to_string());
                    slot.since = Some(now.to_string());
                    cli_slots::put(conn, &slot)?;
                    resumed += 1;
                }
                Ok(resumed)
            })
            .map_err(|e| store_error(&e))
    }

    /// One round for the apps in CLI mode, `apps`. First each app that has passed no probe
    /// since the daemon started, and is on no hold, keeps the pass an earlier daemon stored if
    /// its CLI program is unchanged ([`Health::restore`]). Then it probes each app that still has
    /// no pass and each held app whose probe is due, the apps that may take work first
    /// ([`Health::probe_order`]), and sends each hold's justiciar report that the hub has not yet
    /// taken. A probe runs a whole turn, so a round can take a minute.
    pub fn tick(&self, ctx: &Context, apps: &[(&str, &dyn CliApp)]) {
        let now = ctx.clock.now();
        let rows = self
            .pool
            .with_database(|conn| cli_slots::holds(conn))
            .unwrap_or_default();
        let apps: Vec<(&str, &dyn CliApp)> = self
            .probe_order(apps, now)
            .into_iter()
            .filter(|&(name, _)| {
                let met = requirements_met(ctx, name);
                if !met {
                    self.probed().remove(name);
                }
                met
            })
            .collect();
        for &(name, _) in &apps {
            if !rows.iter().any(|row| row.app == name) && !self.probed().contains(name) {
                self.restore(ctx, name, now);
            }
        }
        for &(name, app) in &apps {
            let due = match rows.iter().find(|row| row.app == name) {
                None => !self.probed().contains(name),
                Some(row) => {
                    let last = row
                        .probed_at
                        .as_deref()
                        .and_then(|at| Timestamp::parse(at).ok());
                    probe_due(&hold_of(row, Timestamp::EPOCH), last, now)
                }
            };
            if due {
                self.probe_and_apply(ctx, name, app);
            }
        }
        let names: Vec<&str> = apps.iter().map(|&(name, _)| name).collect();
        self.report_holds(ctx, &names);
        self.send_cleared(ctx);
    }

    /// Queues the end of `app`'s hold for the hub if its justiciar report was sent, and sends
    /// it at once, before [`Health::end_hold`] lets the app's slots be offered again.
    ///
    /// A hold is often a machine's network outage or sleep rather than a CLI fault: the
    /// claude CLI meets ECONNREFUSED or prints nothing, and agy cannot refresh its login. The
    /// report reaches the hub while the outage lasts, and the ticket waits, pinned to this
    /// machine, until the machine is back. Then a probe passes and ends the hold, and the
    /// first slot it frees used to claim the ticket and find nothing to do. Telling the hub
    /// first lets it close the ticket before any slot is offered.
    fn clear_reported(&self, ctx: &Context, app: &str) -> Result<()> {
        let rows = self
            .pool
            .with_database(|conn| cli_slots::holds(conn))
            .map_err(|e| store_error(&e))?;
        if let Some(row) = rows.iter().find(|row| row.app == app && row.reported != 0) {
            let evidence = hold_of(row, Timestamp::EPOCH).since.to_string();
            self.cleared_queue().insert((app.to_owned(), evidence));
        }
        self.send_cleared(ctx);
        Ok(())
    }

    fn cleared_queue(&self) -> std::sync::MutexGuard<'_, BTreeSet<(String, String)>> {
        self.cleared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells the hub that each queued hold has ended, so it closes the hold's justiciar
    /// ticket. A queued end the hub does not take is tried again at the next
    /// [`Health::tick`]; one still queued when the daemon stops is lost, and the ticket's
    /// worker then finds the hold gone and closes it.
    fn send_cleared(&self, ctx: &Context) {
        let pending: Vec<(String, String)> = self.cleared_queue().iter().cloned().collect();
        for (app, evidence) in pending {
            let report = JusticiarCleared {
                subject: format!("{CLI_HOLD_SUBJECT}{app}"),
                recovery: JusticiarRecovery::Sighting {
                    evidence: evidence.clone(),
                },
            };
            match ctx.hub.justiciar_cleared(&report) {
                Ok(()) => {
                    self.cleared_queue().remove(&(app, evidence));
                }
                Err(error) => eprintln!("ignite: the end of the {app} CLI hold not sent: {error}"),
            }
        }
    }

    /// Sends the justiciar report of every hold not yet reported that a later probe confirmed,
    /// and marks each one the hub took.
    ///
    /// A provider's backend often fails for a few minutes and recovers, as when Antigravity
    /// returned an empty conversation ID. Reporting at the first failure filed a justiciar
    /// ticket each time, and the next probe had already ended the hold before anyone read it.
    /// So a hold is reported only once a probe that ran after it started has also failed.
    ///
    /// A hold is also not reported while the hub has a usage hold on the same app. When
    /// Antigravity's third-party quota ran out, its backend sometimes answered a probe with an
    /// empty conversation ID instead of the quota error, so the daemon filed a justiciar ticket
    /// about a provider fault when the cause was the quota that `ignite pool list` already
    /// showed. The hold stays unreported, so it is reported if it outlasts the usage hold.
    ///
    /// Only the holds of `apps`, the apps in CLI mode now, are reported. A hold an earlier
    /// daemon recorded for an app whose program has since gone from the PATH stays in the
    /// database, but no probe will confirm or end it, so it is not a fault to report.
    ///
    /// The report is still right while the hold lasts: no turn of the app can start on this
    /// machine. But most holds have ended by themselves, when a network outage or a sleep ended,
    /// before a worker could claim the ticket, and three tickets in a row closed with nothing
    /// done. So the end of a reported hold is sent too ([`Health::clear_reported`]).
    fn report_holds(&self, ctx: &Context, apps: &[&str]) {
        let rows = self
            .pool
            .with_database(|conn| cli_slots::holds(conn))
            .unwrap_or_default();
        let usage_holds = crate::dispatchd::usage_holds(&self.pool, ctx.clock.now());
        for row in rows.iter().filter(|row| {
            row.reported == 0
                && apps.contains(&row.app.as_str())
                && probe_confirmed(row)
                && !usage_holds.contains_key(&row.app)
        }) {
            let hold = hold_of(row, Timestamp::EPOCH);
            let report = if hold.reason == HoldReason::NotLoggedIn {
                self.sign_in_report(ctx, &hold)
            } else {
                self.hold_report(ctx, &hold)
            };
            match ctx.hub.justiciar(&report) {
                Ok(_) => {
                    let _ = self
                        .pool
                        .with_database(|conn| cli_slots::hold_reported(conn, &hold.app));
                }
                Err(error) => eprintln!("ignite: the {} CLI hold not reported: {error}", hold.app),
            }
        }
    }

    /// The report of a CLI hold that a justiciar session may be able to end, filed as a
    /// justiciar ticket that only this machine can work.
    fn hold_report(&self, ctx: &Context, hold: &Hold) -> JusticiarReport {
        JusticiarReport {
            subject: format!("{CLI_HOLD_SUBJECT}{}", hold.app),
            title: format!(
                "{} CLI turns fail on {}: {}",
                hold.app,
                self.host,
                hold.reason.as_str()
            ),
            details: format!(
                "Since {} no {app} turn starts on {host}, because a turn failed for a reason \
                 that is not its session's: {} ({}){}. The slots it stopped are parked with \
                 their tickets held. The daemon runs a one-word probe turn every 5 minutes \
                 and resumes them when one passes. `ignite pool list` shows the hold; run \
                 the CLI by hand on {host} to see the error.",
                hold.since,
                hold.message,
                hold.reason.as_str(),
                version_note(hold.cli_version.as_deref()),
                app = hold.app,
                host = self.host,
            ),
            evidence: hold.since.to_string(),
            machine: ctx.machine.clone(),
            host: self.host.clone(),
            on_machine: true,
            person: false,
        }
    }

    /// The report of a CLI hold because the app's login expired or was never made. Only a
    /// person at this machine can sign the CLI in, and no worker can take a ticket pinned to a
    /// machine whose only app is held, so the hub files it as a `needs:person` ticket. It keeps
    /// the subject of [`Self::hold_report`], so one ticket per machine and app is kept and the
    /// probe that passes after the sign-in closes it.
    fn sign_in_report(&self, ctx: &Context, hold: &Hold) -> JusticiarReport {
        let program = ctx
            .config
            .cli_program(&hold.app)
            .map_or(hold.app.as_str(), |program| program.program.as_str());
        let how = sign_in_steps(ctx.config.cli_dialect(&hold.app), program, &self.host);
        JusticiarReport {
            details: format!(
                "Since {} no {app} turn starts on {host}, because the CLI is not signed in: \
                 {}{}.\n\n{how}\n\nThe slots the hold stopped are parked with their tickets \
                 held. The daemon runs a one-word probe turn every 5 minutes, resumes them when \
                 one passes, and then closes this ticket.",
                hold.since,
                hold.message,
                version_note(hold.cli_version.as_deref()),
                app = hold.app,
                host = self.host,
            ),
            title: format!("Sign {}'s {} CLI in again", self.host, hold.app),
            person: true,
            ..self.hold_report(ctx, hold)
        }
    }

    /// Stores the usage samples of a turn as `plan_usage` rows and posts every row the hub has
    /// not acknowledged. The reader supplies each newly observed sample, even when its
    /// percentage matches an older local sample: another machine may have sent a higher one.
    pub fn record_usage(
        &self,
        ctx: &Context,
        provider: &str,
        samples: &[UsageSample],
        now: Timestamp,
    ) -> Result<()> {
        let rows = usage_rows(provider, samples, ctx.machine.as_str(), now);
        self.store_samples(ctx, rows, now)
    }

    /// Posts a 100% sample for the Claude window that reached its limit. If the turn names no
    /// window, use its most-used window or default to the five-hour window. Use the reset from
    /// the turn or the latest stored sample if still ahead, otherwise [`UNKNOWN_RESET_S`].
    fn plan_limit(
        &self,
        ctx: &Context,
        provider: &str,
        window: Option<&str>,
        samples: &[UsageSample],
        now: Timestamp,
    ) -> Result<()> {
        let window = window.map_or_else(
            || {
                samples
                    .iter()
                    .max_by(|a, b| a.utilization.total_cmp(&b.utilization))
                    .map_or_else(|| "five_hour".to_owned(), |s| s.window.clone())
            },
            str::to_owned,
        );
        let label = window_label(&window);
        let ahead = |text: &str| parse_resets_at(text).is_some_and(|at| at > now);
        let from_turn = samples
            .iter()
            .rev()
            .filter(|s| s.window == window)
            .find_map(|s| s.resets_at.clone())
            .filter(|text| ahead(text));
        let stored = || {
            self.pool
                .with_database(|conn| plan_usage::latest(conn))
                .unwrap_or_default()
                .into_iter()
                .find(|row| {
                    row.provider == provider && row.label.as_deref() == Some(label.as_str())
                })
                .and_then(|row| row.resets_at)
                .filter(|text| ahead(text))
        };
        let resets_at = from_turn
            .or_else(stored)
            .unwrap_or_else(|| now.plus_seconds(UNKNOWN_RESET_S).to_string());
        let row = PlanUsage {
            id: 0,
            at: now.to_string(),
            machine: ctx.machine.as_str().to_owned(),
            status: "limit".to_owned(),
            label: Some(label),
            percent_used: Some(100.0),
            resets_at: Some(resets_at),
            note: Some("a CLI turn reached the plan's limit".to_owned()),
            posted: 0,
            provider: provider.to_owned(),
        };
        self.store_samples(ctx, vec![row], now)
    }

    fn store_samples(&self, ctx: &Context, rows: Vec<PlanUsage>, now: Timestamp) -> Result<()> {
        // The reader may see several reports of the same window in one batch.
        let mut last: Vec<PlanUsage> = Vec::new();
        for row in rows {
            last.retain(|kept| kept.label != row.label);
            last.push(row);
        }
        if last.is_empty() {
            return Ok(());
        }
        self.pool
            .with_database(|conn| plan_usage::insert(conn, &last, now))
            .map_err(|e| store_error(&e))?;
        crate::dispatchd::post_usage(&self.pool, ctx.hub.as_ref(), &ctx.machine)
    }
}

/// The reason and message of the hold a failed probe starts.
fn hold_cause(end: &TurnEnd) -> (HoldReason, String) {
    match end {
        TurnEnd::Hold { reason, message } => (*reason, message.clone()),
        TurnEnd::Interrupted => (
            HoldReason::NoFirstLine,
            "the probe turn printed no result".to_owned(),
        ),
        TurnEnd::Unknown { why } => (HoldReason::ApiError, format!("probe turn: {why}")),
        TurnEnd::PlanLimit { .. } => (HoldReason::PlanLimit, PLAN_LIMIT_MESSAGE.to_owned()),
        TurnEnd::Clean => (
            HoldReason::ApiError,
            "the probe turn passed but was counted as failed".to_owned(),
        ),
    }
}

/// The start of the subject of a CLI hold's report; the app's name follows.
const CLI_HOLD_SUBJECT: &str = "cli-hold:";

/// What a person runs on `host` to sign the CLI of `dialect`, started as `program`, in again.
fn sign_in_steps(dialect: &str, program: &str, host: &str) -> String {
    match dialect {
        "claude" => format!(
            "On {host}, run `{program} auth login` and sign in. For a machine nobody signs in \
             at, run `{program} setup-token` instead and set the token it prints as \
             `CLAUDE_CODE_OAUTH_TOKEN` in the environment the daemon starts the CLI with."
        ),
        _ => format!("On {host}, run `{program}` by hand and sign in as it asks."),
    }
}

/// ", with CLI <version>" when the version is known.
fn version_note(version: Option<&str>) -> String {
    version.map_or_else(String::new, |v| format!(", with CLI {v}"))
}

/// The prompt a slot parked by a hold resumes with when none waits: its last turn's prompt
/// again if that turn printed nothing the transcript kept (the slot has no transcript), else a
/// note that its last turn failed.
fn resume_prompt(
    conn: &rusqlite::Connection,
    slot: &ignite_store::local::rows::CliSlot,
) -> ignite_store::Result<String> {
    if slot.transcript.is_none()
        && let Some(session) = &slot.session
        && let Some(last) = cli_slots::turns(conn, session)?.pop()
    {
        return Ok(last.prompt);
    }
    Ok(
        "Your last turn failed for a reason outside your session (the CLI could not reach its \
        service), and it works again now. Run `ignite status` and continue."
            .to_owned(),
    )
}

#[cfg(test)]
#[path = "clid_health_tests.rs"]
mod clid_health_tests;

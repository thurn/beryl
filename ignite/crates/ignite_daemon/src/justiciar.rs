//! The daemon's side of the justiciar (`ignite guide justiciar`): what it reports to the hub as
//! an emergency, and what it does when the hub cannot be reached to hear it.
//!
//! [`Reporter::tick`] runs in the sender loop after each heartbeat:
//!
//! - Each crash record in the Ignite home's `crash` folder is sent as a justiciar report and
//!   then marked reported. Startup crash loops are tracked on the machine that can observe
//!   a newer release start cleanly. Reports of other crashes can be worked on any machine.
//! - Each loop that [`LoopHealth`] calls unhealthy is reported once while it stays unhealthy,
//!   tied to this machine, whose state is what has to be looked at. A loop whose round is
//!   waiting in the scheduler's queue for cores is not reported: work of a higher class holds
//!   them, which `ignite status --admission` shows. On 2026-11-20 cygnus filed a P0 justiciar
//!   ticket because its idle loop waited 10 minutes for 12 cores while a tip round and an
//!   agent's build used all 18, which is how idle work is meant to behave. A scheduler that
//!   grants nothing at all would also stall landings and tip rounds, and the hub files a ticket
//!   when `master` stops moving. A loop whose only problem is consecutive `Error::Unreachable`
//!   failures (hub, DNS or git remote unreachable) is also not reported: network and hub outages
//!   recover on their own or are handled by the hub-down justiciar below, whereas reporting each
//!   affected loop filed P0 tickets whose workers found the loop already healthy again.
//! - A shared failure, one check failing the same way for several workers here, is reported
//!   once, unless an open regression ticket already names the check (see `dispatchd_shared.rs`).
//! - A request `ignite justiciar` made while the hub was down is sent once it answers again.
//! - When the hub is unreachable for [`HUB_DOWN_S`], the daemon starts a local CLI justiciar
//!   and posts one desktop notification for the outage. A hub outage is often something only
//!   the person can fix, and with the hub down no ticket can tell them. On 2026-12-04 the site
//!   that holds the hub lost its internet connection overnight. Multivac's local justiciar
//!   found that within minutes, but its conclusion stayed in its transcript, and `master` did
//!   not move for six more hours until someone happened to look at the hub's machine.
//!
//! The `justiciar` verb is how a session asks for a justiciar.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use ignite_core::protocol::client::{Exit, Reply, Request};
use ignite_core::protocol::hub::{JusticiarCleared, JusticiarRecovery, JusticiarReport};
use ignite_core::time::Timestamp;
use ignite_core::traits::Error;

use crate::crash;
use crate::dispatchd::HeadlessDispatch;
use crate::loop_health::LoopHealth;
use crate::server::{Context, Verb};

pub(crate) mod release_recovery;

/// How long the hub may fail to answer before this machine starts a justiciar of its own.
pub const HUB_DOWN_S: f64 = 15.0 * 60.0;

/// A request made while the hub could not be reached, kept in the Ignite home until it can.
const LOCAL_REQUEST: &str = "justiciar-request.json";

/// The most lines of a backtrace a report carries.
const BACKTRACE_LINES: usize = 40;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct LocalRequest {
    at: Timestamp,
    subject: String,
    reason: String,
    on_machine: bool,
}

/// Posts a desktop notification with a title and a text.
pub type Notify = Box<dyn Fn(&str, &str) + Send + Sync>;

#[derive(Debug, Default)]
struct ReporterState {
    hub_down_since: Option<Timestamp>,
    /// Whether this outage of the hub has been announced with a desktop notification.
    hub_down_notified: bool,
    /// When an unhealthy loop was first reported, and whether the hub acknowledged it.
    failed_loops: BTreeMap<String, (Timestamp, bool)>,
    /// Loops for which we sent a successful round since starting or last seeing a fault.
    healthy_loops: BTreeSet<String>,
    /// Whether the hub acknowledged the report of the current low state volume.
    state_volume_reported: bool,
}

/// Sends the daemon's emergencies to the hub; see the module's documentation.
pub struct Reporter {
    pub home: PathBuf,
    pub host: String,
    pub version: String,
    pub loops: LoopHealth,
    pub headless_dispatch: Arc<HeadlessDispatch>,
    notify: Notify,
    /// Measures the volume that holds a path.
    disk_space: DiskSpaceOf,
    state: Mutex<ReporterState>,
}

/// Measures the volume that holds a path, or `None` when it cannot be read.
pub type DiskSpaceOf = Box<dyn Fn(&Path) -> Option<ignite_os::system::DiskSpace> + Send + Sync>;

fn report(
    ctx: &Context,
    host: &str,
    subject: String,
    title: String,
    details: String,
) -> JusticiarReport {
    JusticiarReport {
        subject,
        title,
        details,
        evidence: String::new(),
        machine: ctx.machine.clone(),
        host: host.to_owned(),
        on_machine: false,
        person: false,
    }
}

fn crash_report(
    ctx: &Context,
    host: &str,
    path: &Path,
    record: &crash::CrashRecord,
) -> JusticiarReport {
    let backtrace: Vec<&str> = record.backtrace.lines().take(BACKTRACE_LINES).collect();
    let details = format!(
        "Ignite {} panicked on thread `{}` at {} at {}:\n\n{}\n\nBacktrace:\n\n{}\n\nThe record \
         is {} on {host}. Fix the cause with a regression test and deploy it through the \
         release branch.",
        record.commit,
        record.thread,
        record.at,
        record.location,
        record.message,
        backtrace.join("\n"),
        path.display()
    );
    let mut report = report(
        ctx,
        host,
        format!("crash:{}:{}", record.thread, record.location),
        format!(
            "Ignite panicked on {}: {}",
            record.thread,
            first_line(&record.message)
        ),
        details,
    );
    report.evidence = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    report
}

fn first_line(text: &str) -> &str {
    let line = text.lines().next().unwrap_or("");
    line.char_indices()
        .nth(80)
        .map_or(line, |(at, _)| &line[..at])
}

impl Reporter {
    pub fn new(
        home: PathBuf,
        host: String,
        version: String,
        loops: LoopHealth,
        headless_dispatch: Arc<HeadlessDispatch>,
    ) -> Self {
        Self {
            home,
            host,
            version,
            loops,
            headless_dispatch,
            notify: Box::new(ignite_os::notify::post),
            disk_space: Box::new(|path| ignite_os::system::disk_space(path).ok()),
            state: Mutex::new(ReporterState::default()),
        }
    }

    /// Posts notifications through `notify` instead of the system's.
    #[must_use]
    pub fn with_notify(mut self, notify: Notify) -> Reporter {
        self.notify = notify;
        self
    }

    /// Measures disk space through `disk_space` instead of the operating system.
    #[must_use]
    pub fn with_disk_space(mut self, disk_space: DiskSpaceOf) -> Reporter {
        self.disk_space = disk_space;
        self
    }

    fn state(&self) -> std::sync::MutexGuard<'_, ReporterState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One round, after a heartbeat that reached the hub (`hub_answered`) or not.
    pub fn tick(&self, ctx: &Context, hub_answered: bool) {
        let now = ctx.clock.now();
        if !hub_answered {
            let since = *self.state().hub_down_since.get_or_insert(now);
            if now.seconds_since(since) >= HUB_DOWN_S {
                self.notify_hub_down(ctx, since);
                let prompt = self.hub_down_prompt(ctx, since);
                if let Some(worker) = self.headless_dispatch.hand_off_justiciar(ctx, &prompt) {
                    eprintln!("ignite: the hub is down; gave {worker} a justiciar prompt");
                }
            }
            return;
        }
        {
            let mut state = self.state();
            state.hub_down_since = None;
            state.hub_down_notified = false;
        }
        self.send_crashes(ctx);
        self.send_loops(ctx, now);
        self.send_state_volume(ctx);
        release_recovery::send_cleared(
            &self.home,
            ctx.git.as_ref(),
            ctx.hub.as_ref(),
            now,
            std::process::id(),
        );
        self.headless_dispatch.report_shared(ctx, &self.host);
        self.send_local_request(ctx);
    }

    /// Posts one desktop notification per outage, so that a person at any machine of the fleet
    /// learns that the hub is down even though no ticket can be filed to tell them.
    fn notify_hub_down(&self, ctx: &Context, since: Timestamp) {
        {
            let mut state = self.state();
            if state.hub_down_notified {
                return;
            }
            state.hub_down_notified = true;
        }
        (self.notify)(
            "Ignite hub unreachable",
            &format!(
                "{} has not reached the hub at {} since {since}. Nothing lands and `master` does \
                 not move until it answers. Check the hub machine's power, network and sleep.",
                self.host, ctx.config.hub.url
            ),
        );
    }

    fn hub_down_prompt(&self, ctx: &Context, since: Timestamp) -> String {
        format!(
            "You are this machine's justiciar ({}). The Ignite hub at {} has not answered since \
             {since}, so no tickets can be claimed, landed or filed anywhere. Read `ignite guide \
             justiciar`, find out why (the hub runs inside the daemon on its machine; look at that \
             daemon's log, `ignite doctor`, the network) and repair it. This machine has posted a \
             desktop notification about the outage. Nobody answers a question in this turn, so \
             if only the person can fix the cause (power, the network of the hub's site, a \
             sleeping machine), state the exact need in your last message and end the turn. You \
             hold no ticket: once the hub answers, record what you did with `ignite ticket \
             create` and close it.",
            self.host, ctx.config.hub.url
        )
    }

    fn send_crashes(&self, ctx: &Context) {
        for (path, record) in crash::pending(&self.home) {
            let mut report = crash_report(ctx, &self.host, &path, &record);
            let startup = record.thread == "startup"
                && record.location.is_empty()
                && record.message.starts_with("crash loop:");
            let filed = if startup {
                report.on_machine = true;
                release_recovery::report_crash(&self.home, ctx.hub.as_ref(), report, &record)
            } else {
                ctx.hub.justiciar(&report).map(|_| ())
            };
            match filed {
                Ok(()) => {
                    if let Err(error) = crash::mark_reported(&path) {
                        eprintln!(
                            "ignite: crash record {} not marked: {error}",
                            path.display()
                        );
                    }
                }
                Err(error) => {
                    eprintln!(
                        "ignite: crash record {} not reported: {error}",
                        path.display()
                    );
                    return;
                }
            }
        }
    }

    fn send_loops(&self, ctx: &Context, now: Timestamp) {
        for loop_report in self.loops.reports() {
            let name = &loop_report.name;
            let subject = format!("loop:{name}");
            let Some(problem) = loop_report.problem() else {
                if let Some(finished_at) = loop_report.last_finished
                    && loop_report.consecutive_errors == 0
                {
                    self.clear_loop(ctx, name, subject, finished_at);
                }
                continue;
            };
            if loop_report.waiting_for_cores() || loop_report.unreachable_only() {
                continue;
            }
            let (observed_at, sent) = {
                let mut state = self.state();
                state.healthy_loops.remove(name);
                *state
                    .failed_loops
                    .entry(name.clone())
                    .or_insert((now, false))
            };
            if sent {
                continue;
            }
            let mut report = report(
                ctx,
                &self.host,
                subject,
                format!(
                    "Ignite's {} loop is stuck on {}",
                    loop_report.name, self.host
                ),
                format!(
                    "{problem}.\n\nIgnite {} on {}. `ignite status` shows every loop; the daemon \
                     log has each failed round.",
                    self.version, self.host
                ),
            );
            report.on_machine = true;
            report.evidence = format!(
                "{observed_at}|{}:{}",
                self.version, loop_report.registered_at
            );
            match ctx.hub.justiciar(&report) {
                Ok(_) => {
                    self.state()
                        .failed_loops
                        .insert(name.clone(), (observed_at, true));
                }
                Err(error) => eprintln!("ignite: stuck loop not reported: {error}"),
            }
        }
    }

    /// Files one fault while the volume that holds the Ignite home is low (see
    /// [`crate::state_volume::is_low`]). The hub's databases live there, so a full volume makes
    /// every hub write fail while the trees' volume still reports plenty of room.
    fn send_state_volume(&self, ctx: &Context) {
        let Some(space) = (self.disk_space)(&self.home) else {
            return;
        };
        if !crate::state_volume::is_low(space) {
            self.state().state_volume_reported = false;
            return;
        }
        if self.state().state_volume_reported {
            return;
        }
        let gib = ignite_core::capacity::BYTES_PER_GIB as f64;
        let largest: Vec<String> = crate::state_volume::largest_entries(&self.home, 8)
            .into_iter()
            .map(|(name, bytes)| format!("- `{name}`: {:.2} GiB", bytes as f64 / gib))
            .collect();
        let mut report = report(
            ctx,
            &self.host,
            "state-volume".to_owned(),
            format!("Ignite's state volume is nearly full on {}", self.host),
            format!(
                "The volume that holds the Ignite home {} has {:.2} GiB available of {:.1} GiB, \
                 under the larger of 10% and 5 GiB. The hub's database, the daemon's databases, \
                 `runs/` and `actions/` are there: once it is full, hub writes fail with \
                 `database or disk is full` and no landing can take the staging lease, even \
                 while `ignite status` shows the build trees' volume with room to spare.\n\n\
                 Largest entries under the Ignite home:\n{}\n\nIgnite {} on {}. Free space \
                 there (old `runs/` and `actions/` first), then record what filled it.",
                self.home.display(),
                space.available as f64 / gib,
                space.total as f64 / gib,
                largest.join("\n"),
                self.version,
                self.host
            ),
        );
        report.on_machine = true;
        match ctx.hub.justiciar(&report) {
            Ok(_) => self.state().state_volume_reported = true,
            Err(error) => eprintln!("ignite: low state volume not reported: {error}"),
        }
    }

    fn clear_loop(&self, ctx: &Context, name: &str, subject: String, finished_at: Timestamp) {
        {
            let state = self.state();
            if state.healthy_loops.contains(name)
                || state
                    .failed_loops
                    .get(name)
                    .is_some_and(|(at, _)| finished_at <= *at)
            {
                return;
            }
        }
        let recovery = JusticiarCleared {
            subject,
            recovery: JusticiarRecovery::LoopRound { finished_at },
        };
        match ctx.hub.justiciar_cleared(&recovery) {
            Ok(()) => {
                let mut state = self.state();
                state.failed_loops.remove(name);
                state.healthy_loops.insert(name.to_owned());
            }
            Err(error) => eprintln!("ignite: recovery of loop {name} not reported: {error}"),
        }
    }

    fn send_local_request(&self, ctx: &Context) {
        let path = self.home.join(LOCAL_REQUEST);
        let Some(request) = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<LocalRequest>(&bytes).ok())
        else {
            return;
        };
        let mut report = report(
            ctx,
            &self.host,
            request.subject,
            format!("Justiciar asked for: {}", first_line(&request.reason)),
            format!(
                "Asked at {} while the hub could not be reached:\n\n{}",
                request.at, request.reason
            ),
        );
        report.on_machine = request.on_machine;
        report.evidence = request.at.to_string();
        if ctx.hub.justiciar(&report).is_ok() {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// `ignite justiciar [--here] "<reason>"`: asks for a justiciar for an emergency that stops
/// work and that no ordinary ticket will fix.
pub struct JusticiarVerb {
    pub home: PathBuf,
    pub host: String,
    pub headless_dispatch: Arc<HeadlessDispatch>,
}

impl Verb for JusticiarVerb {
    fn name(&self) -> &'static str {
        "justiciar"
    }

    fn needs_the_tree_lease(&self) -> bool {
        false
    }

    fn run(&self, ctx: &Context, req: &Request) -> Reply {
        let on_machine = req.args.iter().any(|a| a == "--here");
        let reason = req
            .args
            .iter()
            .filter(|a| *a != "--here")
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        let reason = reason.trim();
        if reason.is_empty() {
            return Reply::text(
                Exit::Usage,
                "usage    ignite justiciar [--here] \"<what is broken, and the evidence>\"",
            );
        }
        let asker = ctx
            .session
            .as_ref()
            .or(req.session.as_ref())
            .map_or_else(|| self.host.clone(), ToString::to_string);
        let subject = format!("request:{asker}");
        let mut report = report(
            ctx,
            &self.host,
            subject.clone(),
            format!("Justiciar asked for: {}", first_line(reason)),
            format!("Asked by {asker}:\n\n{reason}"),
        );
        report.on_machine = on_machine;
        report.evidence = ctx.clock.now().to_string();
        match ctx.hub.justiciar(&report) {
            Ok(filed) => Reply::text(
                Exit::Success,
                format!(
                    "filed    {} (justiciar, P0), offered before every other ticket\nnext     do \
                     what you can without it, or release your ticket with a note; never wait",
                    filed.ticket
                ),
            ),
            Err(Error::Unreachable(error)) => {
                let request = LocalRequest {
                    at: ctx.clock.now(),
                    subject,
                    reason: reason.to_owned(),
                    on_machine,
                };
                let _ = std::fs::write(
                    self.home.join(LOCAL_REQUEST),
                    serde_json::to_vec(&request).unwrap_or_default(),
                );
                let prompt = format!(
                    "You are this machine's justiciar. The hub cannot be reached ({error}), and \
                     a session asked for a justiciar: {reason}\n\nRead `ignite guide justiciar` \
                     and end the emergency."
                );
                let given = self.headless_dispatch.hand_off_justiciar(ctx, &prompt);
                Reply::text(
                    Exit::Unreachable,
                    format!(
                        "failed   the hub cannot be reached: {error}\nkept     the request, sent \
                         when the hub answers{}\nnext     do what you can without it, or release \
                         your ticket with a note; never wait",
                        given.map_or_else(String::new, |w| format!("; {w} is the justiciar now"))
                    ),
                )
            }
            Err(error) => Reply::text(Exit::Usage, format!("failed   {error}")),
        }
    }
}

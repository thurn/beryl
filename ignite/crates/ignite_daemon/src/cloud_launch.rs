//! The cloud launcher: the loop the daemon on the machine `[pool.cloud] launcher` names runs to
//! ask the hub for cloud work on the cloud's behalf, start a cloud session for each ticket it is
//! given, deliver messages to open sessions and give back the tickets of sessions that went
//! silent (see [`ignite_core::protocol::cloud`] and [`ignite_core::cli::cloud`]).
//!
//! Each [`CloudLauncher::round`] does the following:
//!
//! 1. It follows every session it started, from what the hub knows of it (`GET /fleet`'s cloud
//!    part). A ticket the hub no longer counts as open (it landed, was released or closed, or
//!    its reservation lapsed) is forgotten. For the others, [`cloud::watch`] decides: a session
//!    that never traded its code, or posted nothing within 30 minutes of its prompt, has its
//!    ticket given back; one silent for 30 minutes is sent one wake message, and one silent
//!    for 30 more minutes after it has its ticket given back. A progress report from an
//!    attached `ignite` verb of a claimed session counts as a post, since its shell stays
//!    attached to a long check or landing and posts no transcript meanwhile. A Codex thread that
//!    claimed its ticket and whose turn the native client reports running also counts as active
//!    for two hours from that turn's start, or from when the launcher first saw it running when
//!    the client reports no start. A new `ignite tell` on a claimed ticket is sent to the
//!    session.
//! 2. It asks `POST /next` with `cloud: true`. A reservation becomes a launch:
//!    - `POST /cloud/launches` mints the ticket's one-time code and names its model tier;
//!    - the tier's routine is read from the hub, or created by a turn calling
//!      `RemoteTrigger create` and stored there;
//!    - the launch turn fires the routine, and its reply must be the new session's ID;
//!    - `POST /cloud/sessions` registers the session, which binds it to the code and claims
//!      the ticket for it, so the ticket is in progress from the launch;
//!    - the ticket prompt goes to the session with `claude -p --cloud <id>` on standard input.
//!
//!    A launch that fails at any step gives the ticket back (`POST /cloud/sessions/release`).
//!    A reservation made for Codex, which only the operator's manual launch makes, is launched
//!    by the native Codex Cloud driver instead (`cloud_launch_codex.rs`).
//!    A routine whose launches failed twice in a row is created again, and so is one whose
//!    stored model is not the tier's model in `ignite.toml` now, or is unknown, and one that
//!    does not clone `[repository] staging`.
//!
//! The launch and create turns are supervised commands, so each has an output log, a hang
//! limit and a cost recorded against the ticket. Their command lines hold no secret. The ticket
//! prompt and messages are never supervised: they go on standard input to a short process, so
//! the code and the text stay out of the supervisor's records and the dashboard.
//!
//! The sessions being followed are kept in `cloud-launches.json` in the Ignite home, so a
//! restarted daemon goes on following them. A session is followed from just before its
//! registration, which claims its ticket. A launch the daemon did not see reach that point is
//! not resumed: its reservation lapses at the hub after ten minutes, and its code with it.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde::{Deserialize, Serialize};

use ignite_core::cli::cloud::{self, Watch, Watched};
use ignite_core::cli::{CliApp, TurnEvents};
use ignite_core::config::{CloudPool, Config, Os};
use ignite_core::ids::{CloudSessionId, MachineId, TicketId};
use ignite_core::protocol::cloud::{
    CloudLaunch, CloudLaunchRequest, CloudProvider, CloudRoutine, CloudSessionRegister,
    CloudSessionRegistered, CloudSessionRelease, CloudSessionReleased, CloudStatus, DEFAULT_TIER,
    OpenCloudSession,
};
use ignite_core::protocol::hub::{MachineFree, NextReply, ProviderOffer, Reservation, Room};
use ignite_core::protocol::tell::told_text;
use ignite_core::protocol::tickets::TicketDetail;
use ignite_core::time::Timestamp;
use ignite_core::traits::{Clock, Error, Result};

#[path = "cloud_launch_codex.rs"]
mod codex;
#[cfg(test)]
#[path = "cloud_launch_codex_tests.rs"]
mod codex_tests;
#[cfg(test)]
#[path = "cloud_launch_codex_turn_tests.rs"]
mod codex_turn_tests;
#[path = "cloud_launch_program.rs"]
mod program;
#[cfg(test)]
#[path = "cloud_launch_tests.rs"]
mod tests;

pub use codex::{CodexCloud, CodexStatus, CodexTurn, PendingCodex, SubmitError};
pub use program::{ProgramCli, ProgramCodex};

/// The name the launcher's loop registers under.
pub const LOOP: &str = "ignite-cloud-launch";
/// The file in the Ignite home that holds the sessions being followed.
pub const STATE_FILE: &str = "cloud-launches.json";
/// Launches in a row from one routine that fail before it is created again.
const ROUTINE_FAILURES: u32 = 2;

/// The hub calls the launcher makes, all on the private listener with the machine's token.
pub trait CloudHub: Send + Sync {
    /// `POST /next` on the cloud's behalf.
    fn next(&self, free: &MachineFree) -> Result<NextReply>;
    /// `POST /cloud/launches`.
    fn launch(&self, request: &CloudLaunchRequest) -> Result<CloudLaunch>;
    /// `POST /cloud/sessions`.
    fn register(&self, register: &CloudSessionRegister) -> Result<CloudSessionRegistered>;
    /// `POST /cloud/sessions/release`.
    fn release(&self, release: &CloudSessionRelease) -> Result<CloudSessionReleased>;
    /// `GET /cloud/routines/<tier>`; `None` when the hub has none.
    fn routine(&self, tier: &str) -> Result<Option<CloudRoutine>>;
    /// `PUT /cloud/routines/<tier>`.
    fn set_routine(&self, tier: &str, routine: &CloudRoutine) -> Result<()>;
    /// The cloud's part of `GET /fleet`.
    fn status(&self) -> Result<CloudStatus>;
    /// The ticket with its comments and metadata, for its tells.
    fn ticket(&self, ticket: &TicketId) -> Result<TicketDetail>;
}

/// How the launcher runs `claude`.
pub trait CloudCli: Send + Sync {
    /// Runs a launch or create turn, `command`, as a supervised command for `ticket`, and
    /// returns its whole output.
    fn turn(&self, ticket: &TicketId, command: &[String]) -> Result<String>;
    /// Runs `command` with `text` on its standard input, and fails with what it printed when it
    /// exits with an error.
    fn send(&self, command: &[String], text: &str) -> Result<()>;
}

/// Records the cost of a launch or create turn against its ticket.
pub type Costs = dyn Fn(&TicketId, &TurnEvents) + Send + Sync;

/// A session the launcher started and still follows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Followed {
    pub ticket: TicketId,
    pub session: CloudSessionId,
    pub prompted_at: Timestamp,
    pub code_expires_at: Timestamp,
    /// When the wake message was sent, if it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub woken_at: Option<Timestamp>,
    /// The number of the last `ignite tell` comment looked at; a higher one is sent.
    #[serde(default)]
    pub tell: u64,
    /// When the launcher first saw the Codex thread's latest turn running, kept until it sees
    /// the turn not running. It stands in for the turn's start when the provider reports none,
    /// so a running turn's window has a fixed start rather than one that moves with each read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub running_seen_at: Option<Timestamp>,
}

/// What `cloud-launches.json` holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct State {
    sessions: Vec<Followed>,
    /// Launches in a row that failed, by routine.
    #[serde(default)]
    failures: BTreeMap<String, u32>,
    /// Codex launches whose prompt has not been seen admitted yet.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending: Vec<PendingCodex>,
}

/// The launcher of the machine it runs on.
pub struct CloudLauncher {
    cloud: CloudPool,
    config: Config,
    machine: MachineId,
    os: Os,
    hub: Arc<dyn CloudHub>,
    cli: Arc<dyn CloudCli>,
    codex: Option<Arc<dyn CodexCloud>>,
    clock: Arc<dyn Clock>,
    costs: Box<Costs>,
    state_file: PathBuf,
    state: Mutex<State>,
}

/// What [`CloudLauncher::new`] is built from, besides the configuration.
pub struct LauncherParts {
    /// The machine the launcher runs on, which asks the hub as itself.
    pub machine: MachineId,
    pub os: Os,
    pub hub: Arc<dyn CloudHub>,
    pub cli: Arc<dyn CloudCli>,
    /// The native Codex Cloud client, when `[pool.cloud.codex]` names one.
    pub codex: Option<Arc<dyn CodexCloud>>,
    pub clock: Arc<dyn Clock>,
    pub costs: Box<Costs>,
    /// The Ignite home, which holds [`STATE_FILE`].
    pub home: PathBuf,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The name of the provider whose tiers the cloud's sessions run.
const PROVIDER: &str = "claude";

impl CloudLauncher {
    /// Whether the machine named `hostname` launches cloud sessions: `ignite.toml` has a
    /// `[pool.cloud]` that names it as its launcher. Hostnames are compared without regard to
    /// case, as [`Config::machine`] compares them.
    pub fn launches(config: &Config, hostname: &str) -> bool {
        config
            .pool
            .cloud
            .as_ref()
            .is_some_and(|cloud| cloud.launcher.eq_ignore_ascii_case(hostname))
    }

    /// The launcher for the machine named `hostname`, or `None` when it launches no cloud
    /// session ([`CloudLauncher::launches`]). It goes on following the sessions its state file
    /// names.
    pub fn new(config: &Config, hostname: &str, parts: LauncherParts) -> Option<CloudLauncher> {
        if !Self::launches(config, hostname) {
            return None;
        }
        let state_file = parts.home.join(STATE_FILE);
        let state = fs::read(&state_file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Some(CloudLauncher {
            cloud: config.pool.cloud.clone()?,
            config: config.clone(),
            machine: parts.machine,
            os: parts.os,
            hub: parts.hub,
            cli: parts.cli,
            codex: parts.codex,
            clock: parts.clock,
            costs: parts.costs,
            state_file,
            state: Mutex::new(state),
        })
    }

    /// The cloud's settings this launcher runs with.
    pub fn cloud(&self) -> &CloudPool {
        &self.cloud
    }

    /// The sessions the launcher follows now.
    pub fn followed(&self) -> Vec<Followed> {
        lock(&self.state).sessions.clone()
    }

    /// Runs one round: follows the open sessions, then asks for one more ticket and launches a
    /// session for it. Returns the hub's reason when it gave no ticket, or the error that
    /// stopped the round.
    pub fn round(&self) -> Result<Option<String>> {
        self.follow()?;
        match self.hub.next(&self.ask())? {
            NextReply::Reserved(reservation) => {
                self.launch(&reservation);
                Ok(None)
            }
            NextReply::Nothing(reason) => Ok(Some(
                reason.unwrap_or_else(|| "the hub gave no reason".to_owned()),
            )),
        }
    }

    fn now(&self) -> Timestamp {
        self.clock.now()
    }

    fn program(&self) -> Vec<String> {
        vec![self.cloud.program.clone()]
    }

    fn save(&self, state: &State) {
        let saved = serde_json::to_vec_pretty(state)
            .map_err(|e| Error::Invalid(e.to_string()))
            .and_then(|bytes| {
                let partial = self.state_file.with_extension("json.partial");
                fs::write(&partial, bytes)
                    .and_then(|()| fs::rename(&partial, &self.state_file))
                    .map_err(|e| Error::Io(e.to_string()))
            });
        if let Err(error) = saved {
            eprintln!("ignite: the cloud launcher's state was not saved: {error}");
        }
    }

    /// Changes the state and saves it.
    fn update<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let mut state = lock(&self.state);
        let result = change(&mut state);
        self.save(&state);
        result
    }

    /// The cloud's ask: from this machine as itself (the hub checks its registration), for one
    /// ticket the provider's tiers can run. With a Codex client and a driver it can run, it
    /// offers Codex as well, which the hub gives only manual launches to.
    fn ask(&self) -> MachineFree {
        let pool = &self.config.pool;
        let tiers: Vec<String> = pool
            .models
            .get(PROVIDER)
            .map_or_else(Vec::new, |models| models.keys().cloned().collect());
        let offer = ProviderOffer {
            name: PROVIDER.to_owned(),
            model_ids: tiers
                .iter()
                .filter_map(|tier| Some((tier.clone(), pool.model_id(PROVIDER, tier)?)))
                .collect(),
            tiers,
            default_model: crate::clid::health::default_model(&self.config, PROVIDER),
        };
        let mut providers = vec![offer];
        if self.codex.is_some() && self.cloud.codex_driver().is_ok() {
            providers.push(ProviderOffer {
                name: CloudProvider::Codex.as_str().to_owned(),
                tiers: Vec::new(),
                model_ids: BTreeMap::new(),
                default_model: None,
            });
        }
        MachineFree {
            machine: self.machine.clone(),
            os: self.os,
            idle_workers: Vec::new(),
            free_ticket_trees: 1,
            free_cores: 0.0,
            admit_cores: None,
            pressure: None,
            families: Vec::new(),
            name: None,
            justiciar_only: false,
            master_only: false,
            explain: true,
            room: Some(Room {
                start: 1,
                providers,
                memory_pressed: false,
            }),
            offers: None,
            cloud: true,
            refuse_paths: Vec::new(),
        }
    }

    /// The model a session of `tier` runs: the tier's model, or the provider's default for a
    /// ticket with no tier.
    fn session_model(&self, tier: &str) -> Option<String> {
        self.config.pool.model_id(PROVIDER, tier).or_else(|| {
            (tier == DEFAULT_TIER)
                .then(|| crate::clid::health::default_model(&self.config, PROVIDER))
                .flatten()
        })
    }

    /// Gives `ticket` back at the hub, with the session started for it, if any. The release
    /// names the ticket's saved-work ref, which the hub records and puts in the note when the
    /// session sent its committed work there before it went silent.
    fn give_back(&self, ticket: &TicketId, session: Option<&CloudSessionId>, reason: &str) {
        self.release_cloud_hold(ticket, session, reason, false);
    }

    /// Returns the hub's decision, or no decision if it could not confirm the release.
    fn release_cloud_hold(
        &self,
        ticket: &TicketId,
        session: Option<&CloudSessionId>,
        reason: &str,
        reservation_only: bool,
    ) -> Option<bool> {
        let release = CloudSessionRelease {
            ticket: ticket.clone(),
            session: session.cloned(),
            reason: reason.to_owned(),
            reservation_only,
            saved: (session.is_some() && !reservation_only)
                .then(|| format!("{}{ticket}", self.config.repository.saved_prefix())),
        };
        match self.hub.release(&release) {
            Ok(result) => {
                if result.released {
                    eprintln!("ignite: {ticket} given back from the cloud: {reason}");
                }
                Some(result.released)
            }
            Err(error) => {
                eprintln!("ignite: the cloud's hold on {ticket} was not given back: {error}");
                None
            }
        }
    }

    /// Runs a launch or create turn and records its cost against the ticket.
    fn turn(&self, ticket: &TicketId, command: &[String]) -> String {
        let output = self.cli.turn(ticket, command).unwrap_or_else(|error| {
            eprintln!("ignite: a cloud launch turn for {ticket} did not run: {error}");
            String::new()
        });
        let events = ignite_core::cli::claude::Claude.read(&output);
        (self.costs)(ticket, &events);
        output
    }

    /// The routine `tier`'s sessions start from: the hub's, unless its launches failed twice in
    /// a row, it runs another model than `model` (the tier's model in `ignite.toml` now, or a
    /// model it never recorded), or it clones another branch than `[repository] staging`, or
    /// else a new one, which the hub then keeps. A routine fixes the model and the branch of
    /// every session it starts, so a stale one would go on running the old model, or starting
    /// sessions with the hooks and setup of an old branch, with no sign of it.
    fn routine(&self, ticket: &TicketId, tier: &str, model: &str) -> Result<CloudRoutine> {
        let revision = self.config.repository.staging.as_str();
        let stored = self.hub.routine(tier)?;
        if let Some(routine) = &stored {
            let failures = lock(&self.state).failures.get(&routine.id).copied();
            let current = routine.model.as_deref() == Some(model)
                && routine.revision.as_deref() == Some(revision);
            if current && failures.unwrap_or(0) < ROUTINE_FAILURES {
                return Ok(routine.clone());
            }
            self.update(|state| state.failures.remove(&routine.id));
        }
        let launch_model = self.launch_model()?;
        let body = cloud::routine_body(
            &self.cloud,
            tier,
            model,
            revision,
            &crate::clid::new_uuid()?,
        );
        let command = cloud::create_command(&self.program(), &launch_model, &body);
        let output = self.turn(ticket, &command);
        let id = cloud::routine_in(&cloud::reply(&output)).ok_or_else(|| {
            Error::Invalid("the turn that creates a routine named no routine".to_owned())
        })?;
        let routine = CloudRoutine {
            id,
            created_at: self.now(),
            model: Some(model.to_owned()),
            revision: Some(revision.to_owned()),
        };
        self.hub.set_routine(tier, &routine)?;
        Ok(routine)
    }

    fn launch_model(&self) -> Result<String> {
        let tier = &self.cloud.launch_tier;
        self.config.pool.model_id(PROVIDER, tier).ok_or_else(|| {
            Error::Invalid(format!("[pool.models.{PROVIDER}] has no model for {tier}"))
        })
    }

    /// Starts a session for the cloud's reservation of a ticket and sends it the ticket
    /// prompt, or gives the ticket back.
    fn launch(&self, reservation: &Reservation) {
        let ticket = &reservation.ticket;
        match CloudProvider::named(reservation.provider.as_deref()) {
            Some(CloudProvider::Claude) => {}
            Some(CloudProvider::Codex) => return self.launch_codex(reservation),
            None => {
                let reason = format!(
                    "the reservation is for the unknown provider {}",
                    reservation.provider.as_deref().unwrap_or_default()
                );
                return self.give_back(ticket, None, &reason);
            }
        }
        let request = CloudLaunchRequest {
            ticket: ticket.clone(),
            reservation: reservation.code.clone(),
            provider: CloudProvider::Claude,
            session: None,
        };
        let launch = match self.hub.launch(&request) {
            Ok(launch) => launch,
            Err(error) => return self.give_back(ticket, None, &format!("no code: {error}")),
        };
        let Some(model) = self.session_model(&launch.tier) else {
            let reason = format!("[pool.models.{PROVIDER}] has no model for {}", launch.tier);
            return self.give_back(ticket, None, &reason);
        };
        let routine = match self.routine(ticket, &launch.tier, &model) {
            Ok(routine) => routine,
            Err(error) => {
                let reason = format!("no routine for {}: {error}", launch.tier);
                return self.give_back(ticket, None, &reason);
            }
        };
        let session = match self.launch_model().and_then(|launch_model| {
            let command = cloud::launch_command(&self.program(), &launch_model, &routine.id);
            let output = self.turn(ticket, &command);
            cloud::session_in(&cloud::reply(&output)).map_err(Error::Invalid)
        }) {
            Ok(session) => session,
            Err(error) => {
                self.update(|state| *state.failures.entry(routine.id.clone()).or_default() += 1);
                return self.give_back(ticket, None, &error.to_string());
            }
        };
        self.update(|state| state.failures.remove(&routine.id));
        self.prompt(&launch, &session, &routine);
    }

    /// Registers the session started for `launch` and sends it the ticket prompt.
    ///
    /// The registration claims the ticket for the session at the hub, and no reservation lapses
    /// to give it back after that, so the session is followed from before it is registered: a
    /// daemon restarted in between still watches it and gives the ticket back if it never starts.
    fn prompt(&self, launch: &CloudLaunch, session: &CloudSessionId, routine: &CloudRoutine) {
        let ticket = &launch.ticket;
        let followed = Followed {
            ticket: ticket.clone(),
            session: session.clone(),
            prompted_at: self.now(),
            code_expires_at: launch.code_expires_at,
            woken_at: None,
            tell: 0,
            running_seen_at: None,
        };
        self.update(|state| state.sessions.push(followed));
        let forget = || self.update(|state| state.sessions.retain(|s| s.ticket != *ticket));
        let register = CloudSessionRegister {
            ticket: ticket.clone(),
            session: session.clone(),
            tier: launch.tier.clone(),
            routine: routine.id.clone(),
            started_at: self.now(),
        };
        match self.hub.register(&register) {
            Ok(registered) if registered.accepted => {}
            Ok(_) => {
                forget();
                return eprintln!(
                    "ignite: {session} is not sent {ticket}: its reservation ended first"
                );
            }
            Err(error) => {
                forget();
                let reason = format!("the session {session} was not registered: {error}");
                return self.give_back(ticket, Some(session), &reason);
            }
        }
        let prompt = cloud::ticket_prompt(launch, &cloud::guide_opening());
        let command = cloud::send_command(&self.program(), session);
        if let Err(error) = self.cli.send(&command, &prompt) {
            forget();
            let reason = format!("the ticket prompt did not reach {session}: {error}");
            return self.give_back(ticket, Some(session), &reason);
        }
        eprintln!("ignite: {ticket} launched in the cloud as {session}");
    }

    /// Follows every session the launcher started (see the module's documentation).
    fn follow(&self) -> Result<()> {
        self.reconcile_pending();
        let followed = self.followed();
        if followed.is_empty() {
            return Ok(());
        }
        let status = self.hub.status()?;
        for session in followed {
            let open = status.sessions.iter().find(|open| {
                open.ticket == session.ticket
                    && open
                        .session
                        .as_deref()
                        .is_none_or(|id| id == session.session.as_str())
            });
            let keep = match open {
                Some(open) => self.follow_one(&session, open),
                None => false,
            };
            if !keep {
                self.update(|state| {
                    state.sessions.retain(|s| s.ticket != session.ticket);
                });
            }
        }
        Ok(())
    }

    /// Acts on one open session. Returns whether to go on following it.
    fn follow_one(&self, session: &Followed, open: &OpenCloudSession) -> bool {
        let now = self.now();
        let claimed_at = open.session.is_some().then_some(open.since);
        let mut watched = Watched {
            prompted_at: session.prompted_at,
            code_expires_at: session.code_expires_at,
            claimed_at,
            last_post: open.last_post,
            last_progress: open.last_progress,
            woken_at: session.woken_at,
            running_since: None,
        };
        if session.session.is_codex_thread() {
            let turn = self.codex_turn(session);
            watched.running_since = self.turn_start(session, turn.as_ref(), now);
            match turn {
                Some(CodexTurn::Failed { reason }) => {
                    let reason = format!(
                        "the Codex thread {} for {} failed: {reason}",
                        session.session, session.ticket
                    );
                    self.give_back(&session.ticket, Some(&session.session), &reason);
                    return false;
                }
                Some(CodexTurn::Completed { summary }) if claimed_at.is_none() => {
                    let reason = completed_before_claim_reason(
                        &session.session,
                        &session.ticket,
                        summary.as_deref(),
                    );
                    return match self.release_cloud_hold(
                        &session.ticket,
                        Some(&session.session),
                        &reason,
                        true,
                    ) {
                        Some(true) => false,
                        // Keep following a worker that claimed between the status and the release.
                        Some(false) => self.hub.status().map_or(true, |fleet| {
                            fleet.sessions.iter().any(|open| {
                                open.session.as_deref() == Some(session.session.as_str())
                            })
                        }),
                        None => true,
                    };
                }
                _ => {}
            }
        }
        match cloud::watch(&watched, now) {
            Watch::Release(reason) => {
                self.give_back(&session.ticket, Some(&session.session), &reason);
                return false;
            }
            Watch::Wake => {
                let ticket = session.ticket.as_str();
                let text = if session.session.is_codex_thread() {
                    cloud::codex_wake_text(ticket)
                } else {
                    cloud::wake_text(ticket)
                };
                if self.message(&session.session, &text) {
                    self.change(session, |s| s.woken_at = Some(now));
                }
            }
            Watch::Wait => {}
        }
        if let Some(claimed_at) = claimed_at {
            self.deliver_tell(session, claimed_at);
        }
        true
    }

    /// When the running turn `turn` of `session` started: the provider's start, or else when the
    /// launcher first saw it running, which is saved the first time. A turn seen not running
    /// clears that, and a status that could not be read keeps it.
    fn turn_start(
        &self,
        session: &Followed,
        turn: Option<&CodexTurn>,
        now: Timestamp,
    ) -> Option<Timestamp> {
        let seen = match turn {
            Some(CodexTurn::Running { .. }) => Some(session.running_seen_at.unwrap_or(now)),
            Some(_) => None,
            None => session.running_seen_at,
        };
        if seen != session.running_seen_at {
            self.change(session, |s| s.running_seen_at = seen);
        }
        match turn {
            Some(CodexTurn::Running { started_at }) => started_at.or(seen),
            _ => None,
        }
    }

    /// Changes the followed session `session` names.
    fn change(&self, session: &Followed, change: impl FnOnce(&mut Followed)) {
        self.update(|state| {
            if let Some(found) = state
                .sessions
                .iter_mut()
                .find(|s| s.ticket == session.ticket)
            {
                change(found);
            }
        });
    }

    /// Sends `text` to `session`. Returns whether it was sent.
    fn message(&self, session: &CloudSessionId, text: &str) -> bool {
        if session.is_codex_thread() {
            return self.message_codex(session, text);
        }
        let command = cloud::send_command(&self.program(), session);
        match self.cli.send(&command, text) {
            Ok(()) => true,
            Err(error) => {
                eprintln!("ignite: a message to {session} was not sent: {error}");
                false
            }
        }
    }

    /// Sends the ticket's latest `ignite tell` to its session, once, when it was written after
    /// the session claimed the ticket, worded as a CLI worker receives it.
    fn deliver_tell(&self, session: &Followed, claimed_at: Timestamp) {
        let detail = match self.hub.ticket(&session.ticket) {
            Ok(detail) => detail,
            Err(error) => {
                return eprintln!("ignite: {} was not read for tells: {error}", session.ticket);
            }
        };
        let metadata = &detail.ticket.metadata;
        let Some(tell) = metadata.get("tell").and_then(serde_json::Value::as_u64) else {
            return;
        };
        if tell <= session.tell {
            return;
        }
        let comment = detail
            .comments
            .iter()
            .flatten()
            .find(|comment| u64::from(comment.n) == tell && comment.at >= claimed_at);
        if let Some(comment) = comment {
            let urgent = metadata
                .get(crate::dispatchd::TELL_NOW_KEY)
                .and_then(serde_json::Value::as_u64)
                == Some(tell);
            let text = told_text(&session.ticket, tell, &comment.text, urgent);
            if !self.message(&session.session, &cloud::message_text(&text)) {
                return;
            }
        }
        self.change(session, |s| s.tell = tell);
    }
}

const MAX_COMPLETED_SUMMARY_CHARS: usize = 500;

/// Formats the release reason when a Codex thread finishes its turn before claiming its ticket.
pub(super) fn completed_before_claim_reason(
    session: &CloudSessionId,
    ticket: &TicketId,
    summary: Option<&str>,
) -> String {
    let base = format!("the Codex thread {session} finished its turn before claiming {ticket}");
    let Some(trimmed) = summary.map(str::trim).filter(|s| !s.is_empty()) else {
        return base;
    };
    let mut chars = trimmed.chars();
    let excerpt: String = chars.by_ref().take(MAX_COMPLETED_SUMMARY_CHARS).collect();
    if chars.next().is_some() {
        format!("{base}: {excerpt}...")
    } else {
        format!("{base}: {excerpt}")
    }
}

//! The delegated commands in flight (see [`ignite_core::protocol::delegation`]): what cloud
//! sessions asked fleet machines to run, which machine runs each, and the results not yet read.
//!
//! They are kept in memory, shared by every listener of one hub database in this process
//! ([`Delegations::for_database`]), because the cloud listener takes requests and the private
//! listener hands them to fleet machines. A request lives for minutes, so a hub that restarts
//! loses only the commands in flight, and their sessions see an unknown id and ask again.
//!
//! Limits keep a session from filling the hub's memory or a fleet machine's queue: each session
//! may have [`MAX_PENDING_PER_SESSION`] commands not yet read, the hub holds [`MAX_JOBS`] in all,
//! and the results held at once take at most [`MAX_STORED_BYTES`].

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use ignite_core::config::delegate::{MAX_DELEGATE_ARG_BYTES, MAX_DELEGATE_ARGS, is_name};
use ignite_core::ids::{CloudSessionId, TicketId};
use ignite_core::protocol::delegation::{
    DelegationJob, DelegationPending, DelegationRequest, DelegationResult, DelegationState,
    MAX_RESULT_BYTES, encode,
};
use ignite_core::time::Timestamp;

/// The most commands one session may have that it has not read the result of.
pub const MAX_PENDING_PER_SESSION: usize = 2;

/// The most commands the hub holds, in every state.
pub const MAX_JOBS: usize = 64;

/// The most bytes of results the hub holds at once.
pub const MAX_STORED_BYTES: u64 = 4 * MAX_RESULT_BYTES;

/// How long a command waits for a machine to take it before it fails. Machines that run
/// delegates ask every few seconds, so a command still waiting after this has none to run it.
pub const QUEUED_FOR_S: f64 = 90.0;

/// How long a machine may run a command before the hub stops waiting for its result.
pub const RUNNING_FOR_S: f64 = 300.0;

/// How long a result is kept for its session to read.
pub const KEPT_FOR_S: f64 = 600.0;

/// How long a machine counts as serving a delegate after it last asked for one. A machine that
/// runs a command asks again only when the command ends, so this is longer than
/// [`RUNNING_FOR_S`].
pub const SERVED_FOR_S: f64 = RUNNING_FOR_S + 30.0;

/// How long the hub must have been in contact with machines before it concludes that none
/// serves a delegate. A hub that just started has heard no machine ask yet, and they ask every
/// few seconds.
pub const LISTEN_FOR_S: f64 = 15.0;

/// The commands of every hub database open in this process, by the database's path.
static BY_DATABASE: LazyLock<Mutex<HashMap<PathBuf, Arc<Delegations>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The commands in flight for one hub.
#[derive(Default)]
pub struct Delegations {
    state: Mutex<State>,
    /// Signalled when a result arrives, so a session's read waiting for it returns.
    finished: Condvar,
}

#[derive(Default)]
struct State {
    jobs: BTreeMap<String, Job>,
    next: u64,
    /// The delegates each machine last said it serves, by machine name.
    served: BTreeMap<String, Served>,
    /// When the hub first handled a delegated command or a machine's ask.
    listening_since: Option<Timestamp>,
}

struct Served {
    names: Vec<String>,
    at: Timestamp,
}

/// A fleet machine's daemon, as the hub's last heartbeat from it reported.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Daemon {
    pub name: String,
    /// The Ignite commit it runs.
    pub version: String,
}

struct Job {
    name: String,
    args: Vec<String>,
    ticket: TicketId,
    session: CloudSessionId,
    since: Timestamp,
    stage: Stage,
}

enum Stage {
    Queued,
    Running { machine: String },
    Done { body: Vec<u8> },
}

/// Why the hub would not take a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The request is malformed (400).
    Invalid(String),
    /// The session or the hub has too many commands in flight (429).
    Busy(String),
    /// No running daemon serves the delegate (409).
    Unserved(String),
}

/// Why the hub would not take a result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotTaken {
    /// No command has this id, or another machine runs it (404).
    Unknown,
    /// The hub holds too many bytes of results now (507).
    Full,
}

/// What a session's read finds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read {
    /// No command of the session's has this id, or its result was read already.
    Unknown,
    Pending(DelegationPending),
    /// The result as the machine sent it ([`encode`]).
    Done(Vec<u8>),
}

impl Delegations {
    /// The commands of the hub whose database is `database`, shared by its listeners.
    pub fn for_database(database: &Path) -> Arc<Delegations> {
        lock(&BY_DATABASE)
            .entry(database.to_path_buf())
            .or_default()
            .clone()
    }

    /// Records that `machine` serves the delegates `names`. The
    /// machines ask every few seconds, so this is what the hub knows of who serves what.
    pub fn note_ask(&self, names: &[String], machine: &str, now: Timestamp) {
        let mut state = lock(&self.state);
        state.listening_since.get_or_insert(now);
        state.served.insert(
            machine.to_owned(),
            Served {
                names: names.to_vec(),
                at: now,
            },
        );
    }

    /// Queues `request` from `session`, which works `ticket`, and returns its id. `daemons` are
    /// the machines whose daemons the hub has heard from lately: when none serves the delegate,
    /// the request is refused at once and the refusal names the versions they run.
    pub fn submit(
        &self,
        ticket: &TicketId,
        session: &CloudSessionId,
        request: &DelegationRequest,
        daemons: &[Daemon],
        now: Timestamp,
    ) -> Result<String, Refused> {
        if !is_name(&request.name) {
            return Err(Refused::Invalid(format!(
                "`{}` is not a delegate's name",
                request.name
            )));
        }
        if request.args.len() > MAX_DELEGATE_ARGS
            || request
                .args
                .iter()
                .any(|a| a.len() > MAX_DELEGATE_ARG_BYTES)
        {
            return Err(Refused::Invalid(format!(
                "give at most {MAX_DELEGATE_ARGS} arguments of at most \
                 {MAX_DELEGATE_ARG_BYTES} bytes each"
            )));
        }
        let mut state = lock(&self.state);
        state.expire(now);
        let listening_since = *state.listening_since.get_or_insert(now);
        if now.seconds_since(listening_since) >= LISTEN_FOR_S && !state.serves(&request.name, now) {
            return Err(Refused::Unserved(unserved(&request.name, daemons)));
        }
        let pending = state
            .jobs
            .values()
            .filter(|j| &j.session == session)
            .count();
        if pending >= MAX_PENDING_PER_SESSION {
            return Err(Refused::Busy(format!(
                "this session already has {pending} delegated commands whose results it has \
                 not read; read them first"
            )));
        }
        if state.jobs.len() >= MAX_JOBS {
            return Err(Refused::Busy(
                "the hub holds too many delegated commands now; try again in a minute".to_owned(),
            ));
        }
        state.next += 1;
        let id = format!("d{}-{}", now.millis(), state.next);
        state.jobs.insert(
            id.clone(),
            Job {
                name: request.name.clone(),
                args: request.args.clone(),
                ticket: ticket.clone(),
                session: session.clone(),
                since: now,
                stage: Stage::Queued,
            },
        );
        Ok(id)
    }

    /// The oldest queued command of a delegate in `names`, now marked as run by `machine`.
    pub fn take(&self, names: &[String], machine: &str, now: Timestamp) -> Option<DelegationJob> {
        let mut state = lock(&self.state);
        state.expire(now);
        let (id, job) = state
            .jobs
            .iter_mut()
            .filter(|(_, job)| matches!(job.stage, Stage::Queued))
            .filter(|(_, job)| names.contains(&job.name))
            .min_by_key(|(_, job)| job.since)?;
        job.stage = Stage::Running {
            machine: machine.to_owned(),
        };
        job.since = now;
        Some(DelegationJob {
            id: id.clone(),
            name: job.name.clone(),
            args: job.args.clone(),
            ticket: job.ticket.clone(),
            session: job.session.clone(),
        })
    }

    /// Keeps `body`, the result of command `id` that `machine` runs, for its session to read.
    pub fn finish(
        &self,
        id: &str,
        machine: &str,
        body: Vec<u8>,
        now: Timestamp,
    ) -> Result<(), NotTaken> {
        let mut state = lock(&self.state);
        state.expire(now);
        let stored = state.stored_bytes();
        let job = state.jobs.get_mut(id).ok_or(NotTaken::Unknown)?;
        if !matches!(&job.stage, Stage::Running { machine: m } if m == machine) {
            return Err(NotTaken::Unknown);
        }
        if stored + body.len() as u64 > MAX_STORED_BYTES {
            let failed = DelegationResult {
                machine: machine.to_owned(),
                ..DelegationResult::failed(
                    "the hub holds too many results now; run the command again in a minute",
                )
            };
            job.stage = Stage::Done {
                body: encode(&failed, &[]),
            };
            job.since = now;
            self.finished.notify_all();
            return Err(NotTaken::Full);
        }
        job.stage = Stage::Done { body };
        job.since = now;
        self.finished.notify_all();
        Ok(())
    }

    /// The result of `session`'s command `id`, waiting up to `wait` for it. A result is given
    /// once and then forgotten.
    pub fn read(&self, id: &str, session: &CloudSessionId, wait: Duration, now: Timestamp) -> Read {
        let deadline = Instant::now() + wait;
        let mut state = lock(&self.state);
        loop {
            state.expire(now);
            let Some(job) = state.jobs.get(id).filter(|job| &job.session == session) else {
                return Read::Unknown;
            };
            let pending = match &job.stage {
                Stage::Done { .. } => break,
                Stage::Queued => DelegationPending {
                    state: DelegationState::Queued,
                    machine: None,
                },
                Stage::Running { machine } => DelegationPending {
                    state: DelegationState::Running,
                    machine: Some(machine.clone()),
                },
            };
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Read::Pending(pending);
            }
            state = self
                .finished
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        match state.jobs.remove(id).map(|job| job.stage) {
            Some(Stage::Done { body }) => Read::Done(body),
            _ => Read::Unknown,
        }
    }
}

/// What a session is told when no daemon serves delegate `name`.
fn unserved(name: &str, daemons: &[Daemon]) -> String {
    let mut running: Vec<String> = Vec::new();
    for daemon in daemons {
        let version = if daemon.version.is_empty() {
            "an unknown version"
        } else {
            &daemon.version
        };
        let entry = format!("{version} ({})", daemon.name);
        if !running.contains(&entry) {
            running.push(entry);
        }
    }
    let running = if running.is_empty() {
        "no daemon has reported to the hub lately".to_owned()
    } else {
        format!("the daemons run {}", running.join(", "))
    };
    format!(
        "no fleet machine's Ignite has the `{name}` delegate yet: {running}, and the delegate \
         arrives with the daemon update after the release branch moves. This is not a fleet \
         outage and waiting here will not help. Keep the ticket and work on the parts that do \
         not need the delegate, or release it without adding `needs:fleet`, saying the \
         delegate is pending."
    )
}

impl State {
    /// Whether a machine asked for `name` recently enough to still be serving it. A machine busy
    /// with a command asks again when it ends, at most [`RUNNING_FOR_S`] later, which
    /// [`SERVED_FOR_S`] covers.
    fn serves(&self, name: &str, now: Timestamp) -> bool {
        self.served
            .values()
            .any(|s| now.seconds_since(s.at) < SERVED_FOR_S && s.names.iter().any(|n| n == name))
    }

    fn stored_bytes(&self) -> u64 {
        self.jobs
            .values()
            .map(|job| match &job.stage {
                Stage::Done { body } => body.len() as u64,
                _ => 0,
            })
            .sum()
    }

    /// Fails the commands no machine took or finished in time, and forgets results kept past
    /// [`KEPT_FOR_S`].
    fn expire(&mut self, now: Timestamp) {
        self.jobs.retain(|_, job| {
            let age = now.seconds_since(job.since);
            let error = match &job.stage {
                Stage::Done { .. } => return age < KEPT_FOR_S,
                Stage::Queued if age >= QUEUED_FOR_S => format!(
                    "no fleet machine that runs `{}` took the command within {QUEUED_FOR_S} \
                     seconds: none that offers its capability is running now",
                    job.name
                ),
                Stage::Running { machine } if age >= RUNNING_FOR_S => format!(
                    "{machine} took the command but sent no result within {RUNNING_FOR_S} \
                     seconds"
                ),
                _ => return true,
            };
            job.stage = Stage::Done {
                body: encode(&DelegationResult::failed(error), &[]),
            };
            job.since = now;
            true
        });
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "delegations_tests.rs"]
mod tests;

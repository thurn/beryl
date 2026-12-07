//! The cloud launcher's native Codex Cloud driver, which starts the session for a Codex
//! reservation, whether from a manual launch (`ignite fleet cloud launch <ticket> --provider
//! codex`) or from automatic Codex dispatch (`codex_sessions`).
//!
//! A Codex launch differs from a Claude one in its order. The native client names a thread only
//! once it has prewarmed it, and the hub binds the ticket's code to that thread when it mints
//! the code, so the steps are:
//!
//! 1. prewarm a thread in the saved environment `[pool.cloud.codex] environment` names, which
//!    returns the thread's UUID. A failed prewarm gives the ticket back, and no code is minted;
//! 2. `POST /cloud/launches` for Codex with the thread, which mints the code;
//! 3. `POST /cloud/sessions` registers the thread;
//! 4. the ticket prompt is submitted to the thread once, under a logical message ID that is
//!    saved in `cloud-launches.json` before the first try.
//!
//! The native client's submission may fail after the service admitted the message, as when its
//! reply is lost. Such a failure is reconciled through the message ID: the thread's status says
//! whether the message was admitted, and only a message it says was not admitted is submitted
//! again, under the same ID, which the service also deduplicates. When the status cannot be
//! read either, the launch stays pending in the state file and the next round reconciles it.
//!
//! A launch the daemon did not see finish is recovered from the state file in the next round.
//! The code is never saved, so a prompt that was never admitted cannot be sent again: such a
//! ticket is given back at once, rather than held until its code expires.
//!
//! The prompt, which holds the code, goes only to the adapter's standard input (see
//! `cloud_launch_program.rs`), never into a command line, a supervised run or a log line.

use serde::{Deserialize, Serialize};

use ignite_core::cli::cloud;
use ignite_core::config::CodexDriver;
use ignite_core::ids::{CloudSessionId, TicketId};
use ignite_core::protocol::cloud::{
    CloudLaunch, CloudLaunchRequest, CloudProvider, CloudSessionRegister,
};
use ignite_core::protocol::hub::Reservation;
use ignite_core::time::Timestamp;
use ignite_core::traits::Result;

use super::{CloudLauncher, Followed};

/// The native Codex Cloud client, as the launcher uses it.
pub trait CodexCloud: Send + Sync {
    /// Prewarms a thread in the saved environment `environment` and returns its UUID. The
    /// native client never retries this, so a failure means no thread to use.
    fn prewarm(&self, environment: &str, model: &str) -> Result<CloudSessionId>;
    /// Submits `text` to `thread` as one user message under the logical message ID `message`.
    /// `Ok` means the service admitted it; it does not mean the turn finished.
    fn submit(
        &self,
        thread: &CloudSessionId,
        message: &str,
        text: &str,
    ) -> std::result::Result<(), SubmitError>;
    /// The state of `thread`'s latest turn, and whether `message`, when given, was admitted.
    fn status(&self, thread: &CloudSessionId, message: Option<&str>) -> Result<CodexStatus>;
}

/// Why a submission failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SubmitError {
    /// Nothing was sent, as for a request the client refused before sending it.
    Rejected(String),
    /// The message may or may not have been admitted, as after a timeout or a lost reply.
    Unknown(String),
}

/// What [`CodexCloud::status`] answers.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct CodexStatus {
    /// Whether the asked message is in the thread's history; `None` when none was asked.
    #[serde(default)]
    pub admitted: Option<bool>,
    pub turn: CodexTurn,
}

/// The state of a thread's latest turn, as the adapter reports it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum CodexTurn {
    /// No turn has started.
    Idle,
    Queued,
    Running {
        /// When the provider says the turn started, from the adapter's `started_at_s` (Unix
        /// seconds); `None` from an adapter that does not report it.
        #[serde(default, rename = "started_at_s", deserialize_with = "unix_seconds")]
        started_at: Option<Timestamp>,
    },
    Completed {
        /// A bounded excerpt of the completed turn's final output, when reported by the
        /// adapter.
        #[serde(default)]
        summary: Option<String>,
    },
    /// The turn ended in failure, was interrupted or was refused; the thread does no more work
    /// on its own.
    Failed {
        reason: String,
    },
}

/// Reads an optional [`Timestamp`] from whole Unix seconds, the unit the native client reports
/// turn times in.
fn unix_seconds<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<Option<Timestamp>, D::Error> {
    let seconds = Option::<i64>::deserialize(input)?;
    Ok(seconds
        .and_then(|seconds| seconds.checked_mul(1000))
        .map(Timestamp::from_millis))
}

/// A Codex launch that minted its code but has not yet seen its prompt admitted, kept in the
/// state file so that a restarted daemon finishes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PendingCodex {
    pub ticket: TicketId,
    pub thread: CloudSessionId,
    pub code_expires_at: Timestamp,
    /// The logical message ID of the ticket prompt, saved before its first submission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// How a submission ended after reconciliation.
enum Delivery {
    Admitted,
    /// Not admitted, and not to be retried.
    Refused(String),
    /// Still unknown: the status could not be read.
    Unknown(String),
}

impl CloudLauncher {
    /// The Codex client and driver, or why a Codex session cannot start here.
    fn codex(&self) -> std::result::Result<(&dyn CodexCloud, &CodexDriver), String> {
        let client = self
            .codex
            .as_deref()
            .ok_or_else(|| "this launcher has no Codex client".to_owned())?;
        Ok((client, self.cloud.codex_driver()?))
    }

    /// Starts a native Codex Cloud thread for the cloud's Codex reservation of a ticket and sends
    /// it the ticket prompt, or gives the ticket back (see the module's documentation).
    pub(super) fn launch_codex(&self, reservation: &Reservation) {
        let ticket = &reservation.ticket;
        let (codex, driver) = match self.codex() {
            Ok(found) => found,
            Err(reason) => return self.give_back(ticket, None, &reason),
        };
        let provider = CloudProvider::Codex.as_str();
        let detail = match self.hub.ticket(ticket) {
            Ok(detail) => detail,
            Err(error) => {
                return self.give_back(ticket, None, &format!("reading model tier: {error}"));
            }
        };
        let tier = detail.model_labels.tier;
        let model = match tier.as_deref() {
            Some(tier) => self.config.pool.model_id(provider, tier),
            None => crate::clid::health::default_model(&self.config, provider),
        };
        let Some(model) = model else {
            let tier = tier.as_deref().unwrap_or("default");
            return self.give_back(
                ticket,
                None,
                &format!("Codex has no model configured for {tier}"),
            );
        };
        let thread = match codex.prewarm(&driver.environment, &model) {
            Ok(thread) if thread.is_codex_thread() => thread,
            Ok(other) => {
                let reason = format!("the prewarm named {other}, which is not a Codex thread");
                return self.give_back(ticket, None, &reason);
            }
            Err(error) => {
                let reason = format!("no Codex thread was prewarmed: {error}");
                return self.give_back(ticket, None, &reason);
            }
        };
        let request = CloudLaunchRequest {
            ticket: ticket.clone(),
            reservation: reservation.code.clone(),
            provider: CloudProvider::Codex,
            session: Some(thread.clone()),
        };
        let launch = match self.hub.launch(&request) {
            Ok(launch) => launch,
            Err(error) => {
                return self.give_back(ticket, Some(&thread), &format!("no code: {error}"));
            }
        };
        self.update(|state| {
            state.pending.push(PendingCodex {
                ticket: ticket.clone(),
                thread: thread.clone(),
                code_expires_at: launch.code_expires_at,
                message: None,
            });
        });
        let outcome = self.register_and_prompt(codex, driver, &launch, &thread);
        let scrub = |reason: String| reason.replace(&launch.code, "[redacted]");
        match outcome {
            Ok(Some(reason)) => {
                self.forget_pending(ticket);
                self.give_back(ticket, Some(&thread), &scrub(reason));
            }
            Ok(None) => {}
            Err(reason) => eprintln!("ignite: {ticket} on {thread}: {}", scrub(reason)),
        }
    }

    /// Registers `thread` and submits the ticket prompt. Returns `Ok(None)` when the prompt was
    /// admitted or the hub refused the registration (which ends the launch with nothing to give
    /// back), `Ok(Some(reason))` when the ticket is to be given back, and `Err` when the outcome
    /// is unknown and the launch stays pending.
    fn register_and_prompt(
        &self,
        codex: &dyn CodexCloud,
        driver: &CodexDriver,
        launch: &CloudLaunch,
        thread: &CloudSessionId,
    ) -> std::result::Result<Option<String>, String> {
        let ticket = &launch.ticket;
        let register = CloudSessionRegister {
            ticket: ticket.clone(),
            session: thread.clone(),
            tier: launch.tier.clone(),
            routine: driver.environment.clone(),
            started_at: self.now(),
        };
        match self.hub.register(&register) {
            Ok(registered) if registered.accepted && registered.session == *thread => {}
            Ok(registered) if registered.accepted => {
                return Ok(Some(format!(
                    "the hub registered {} for {thread}",
                    registered.session
                )));
            }
            Ok(_) => {
                self.forget_pending(ticket);
                eprintln!("ignite: {thread} is not sent {ticket}: its reservation ended first");
                return Ok(None);
            }
            Err(error) => {
                return Ok(Some(format!(
                    "the thread {thread} was not registered: {error}"
                )));
            }
        }
        let message = crate::clid::new_uuid().map_err(|error| error.to_string())?;
        self.update(|state| {
            if let Some(pending) = state.pending.iter_mut().find(|p| p.ticket == *ticket) {
                pending.message = Some(message.clone());
            }
        });
        let prompt = cloud::codex_ticket_prompt(
            launch,
            driver.worker_env.as_deref(),
            driver.worker_setup.as_deref(),
        );
        match deliver(codex, thread, &message, &prompt) {
            Delivery::Admitted => {
                self.follow_codex(ticket, thread, launch.code_expires_at);
                Ok(None)
            }
            Delivery::Refused(reason) => Ok(Some(reason)),
            Delivery::Unknown(reason) => Err(format!(
                "whether the ticket prompt reached the thread is unknown, so the next round \
                 reconciles it: {reason}"
            )),
        }
    }

    /// Moves the pending launch of `ticket` to the sessions being followed.
    fn follow_codex(&self, ticket: &TicketId, thread: &CloudSessionId, expires: Timestamp) {
        eprintln!("ignite: {ticket} launched in Codex Cloud as {thread}");
        let followed = Followed {
            ticket: ticket.clone(),
            session: thread.clone(),
            prompted_at: self.now(),
            code_expires_at: expires,
            woken_at: None,
            tell: 0,
            running_seen_at: None,
        };
        self.update(|state| {
            state.pending.retain(|p| p.ticket != *ticket);
            state.sessions.push(followed);
        });
    }

    fn forget_pending(&self, ticket: &TicketId) {
        self.update(|state| state.pending.retain(|p| p.ticket != *ticket));
    }

    /// Finishes every Codex launch the state file holds as pending: one from a daemon that
    /// stopped mid-launch, or one whose submission could not be reconciled when it was made.
    pub(super) fn reconcile_pending(&self) {
        let pending = super::lock(&self.state).pending.clone();
        for launch in pending {
            let (ticket, thread) = (&launch.ticket, &launch.thread);
            let client = self.codex().map(|(client, _)| client);
            let reason = match (&launch.message, client) {
                (_, Err(reason)) => Some(reason),
                (None, _) => Some(format!(
                    "the launch stopped before the ticket prompt was sent to {thread}, and the \
                     code is not kept to send it"
                )),
                (Some(message), Ok(codex)) => match codex.status(thread, Some(message)) {
                    Ok(status) if status.admitted == Some(true) => {
                        self.follow_codex(ticket, thread, launch.code_expires_at);
                        None
                    }
                    Ok(_) => Some(format!(
                        "the ticket prompt never reached {thread}, and the code is not kept to \
                         send it again"
                    )),
                    Err(error) if self.now() >= launch.code_expires_at => Some(format!(
                        "whether the ticket prompt reached {thread} was still unknown when its \
                         code expired: {error}"
                    )),
                    Err(error) => {
                        eprintln!("ignite: {ticket} on {thread} is not reconciled yet: {error}");
                        None
                    }
                },
            };
            if let Some(reason) = reason {
                self.forget_pending(ticket);
                self.give_back(ticket, Some(thread), &reason);
            }
        }
    }

    /// What the native provider reports about its latest turn, even when a worker stopped
    /// before exchanging its code and could send nothing to Ignite.
    pub(super) fn codex_turn(&self, session: &Followed) -> Option<CodexTurn> {
        let (codex, _) = self.codex().ok()?;
        match codex.status(&session.session, None) {
            Ok(status) => Some(status.turn),
            Err(error) => {
                eprintln!("ignite: {}'s status was not read: {error}", session.session);
                None
            }
        }
    }

    /// Sends `text` to the Codex thread `thread` as a new message. Returns whether the launcher
    /// counts it as sent, so that the caller does not send it again.
    ///
    /// A wake message or a tell is sent at most once. Its message ID is not saved, so a message
    /// whose outcome stays unknown after reconciliation counts as sent: sending it again under a
    /// new ID could give the thread a second turn, which the service's deduplication by message
    /// ID cannot catch. Only a message known not to have been admitted is sent again in a later
    /// round.
    pub(super) fn message_codex(&self, thread: &CloudSessionId, text: &str) -> bool {
        let delivery = self.codex().and_then(|(codex, _)| {
            let message = crate::clid::new_uuid().map_err(|error| error.to_string())?;
            Ok(deliver(codex, thread, &message, text))
        });
        match delivery {
            Ok(Delivery::Admitted) => true,
            Ok(Delivery::Unknown(reason)) => {
                eprintln!(
                    "ignite: a message to {thread} may not have arrived, and is not sent again: \
                     {reason}"
                );
                true
            }
            Ok(Delivery::Refused(reason)) | Err(reason) => {
                eprintln!("ignite: a message to {thread} was not sent: {reason}");
                false
            }
        }
    }
}

/// Submits `text` to `thread` under `message`. A failure whose outcome is unknown is reconciled
/// through the thread's status before the one retry, under the same message ID.
fn deliver(codex: &dyn CodexCloud, thread: &CloudSessionId, message: &str, text: &str) -> Delivery {
    let mut retried = false;
    loop {
        let unknown = match codex.submit(thread, message, text) {
            Ok(()) => return Delivery::Admitted,
            Err(SubmitError::Rejected(reason)) => {
                return Delivery::Refused(format!(
                    "Codex refused the message to {thread}: {reason}"
                ));
            }
            Err(SubmitError::Unknown(reason)) => reason,
        };
        match codex.status(thread, Some(message)) {
            Ok(status) if status.admitted == Some(true) => return Delivery::Admitted,
            Ok(_) if !retried => retried = true,
            Ok(_) => {
                return Delivery::Refused(format!(
                    "the message did not reach {thread} after a retry: {unknown}"
                ));
            }
            Err(error) => {
                return Delivery::Unknown(format!(
                    "{unknown}; the thread's status was not read either: {error}"
                ));
            }
        }
    }
}

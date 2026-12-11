//! The daemon's hub in a cloud session: every call goes to the hub's cloud listener with the
//! session's work token, and only to the routes under `/cloud/v1/` (see
//! [`ignite_core::protocol::cloud`]).
//!
//! A cloud session works one ticket on one tree, the container's checkout, and lives only as
//! long as its container. So it claims, lands and releases its own ticket through the cloud
//! routes. It reads the fleet's result cache and check history there, so a check the fleet has
//! already run on the same inputs is not run again and the gate scores checks by their record.
//! It sends the records of its own commands, which the hub stores under the session's machine.
//! It keeps everything else to itself: its own results, metrics, flaky reports, transcripts and
//! verdicts stay in the container's local database (a store sends nothing).
//! The daemon reports an interrupted gate on its own ticket. It is offered no
//! other work and takes no part in tip verification. The landing
//! lease is always granted, since the session has one landing tree, and a push that loses a
//! race for `staging` is refused by the remote as it would be anyway.

use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;

use ignite_core::admission::Worked;
use ignite_core::ids::{MachineId, RecordId, SessionId, TicketId};
use ignite_core::protocol::client::{Exit, Reply, Request};
use ignite_core::protocol::cloud::{
    BundleStored, CloudClaim, CloudClose, CloudFailure, CloudGateFailure, CloudProgress,
    CloudRelease, CloudSessionFile, RETRYABLE_STATUS,
};
use ignite_core::protocol::hub::{
    AuditReport, BaselineFailure, BaselineResolution, CachedResult, CheckFix, CheckStatsReply,
    Claim, ExplorationFind, FlakyReport, Landed, LandedReply, LookupReply, LookupRequest,
    MachineFree, MetricsImport, NewResult, Record, RecordBatch, RegressionFiled, RegressionReport,
    ReportFiled, Reservation, ResultKey, TicketBrief, TipClaim, TipClaimReply, TipVerified,
};
use ignite_core::protocol::tell::{CloudTell, CloudTold};
use ignite_core::protocol::tickets::{FeedBatch, Lease, LeaseOp, LeaseReply, TicketDetail};
use ignite_core::tipround::{TipCandidate, TipCandidateUpdate};
use ignite_core::traits::{Clock, Error, Hub, Result};

use crate::claim::{ClaimRequest, ReleaseRequest, Target, TicketDesk};
use crate::server::{Context, Verb};

/// How long one request to the cloud listener may take. A bundle of saved work is the largest
/// body, at most a few hundred megabytes.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);

/// How many times a claim is sent before its failure is the answer. A claim by the session that
/// already holds the ticket answers its brief again, so sending it again is safe whatever
/// happened to the last one.
const CLAIM_TRIES: u32 = 5;

/// How many times a bundle is sent while the hub answers that its database was busy before it
/// counted or pushed anything ([`CloudFailure::retryable`]). No other failure sends it again.
const BUNDLE_TRIES: u32 = 3;

/// The hub of a cloud session.
pub struct CloudHub {
    session: CloudSessionFile,
    agent: ureq::Agent,
    clock: std::sync::Arc<dyn Clock>,
    /// The pause before the first retry of a claim or a bundle; each later retry waits one
    /// pause longer.
    pub retry_pause: Duration,
}

/// What one request to the cloud listener came back with.
enum Sent {
    /// The listener answered `status` with the body `text`.
    Answered { status: u16, text: String },
    /// No whole answer arrived: the connection failed or timed out, before or after the hub
    /// acted on the request.
    Lost(String),
}

impl Sent {
    /// The answer as the result of a call: the reply of a 200, or the error its status means.
    fn decode<T: DeserializeOwned>(self, method: &str, path: &str) -> Result<T> {
        let (status, text) = match self {
            Sent::Answered { status, text } => (status, text),
            Sent::Lost(error) => return Err(Error::Unreachable(error)),
        };
        let message = || Self::message(&text);
        match status {
            200 => serde_json::from_str(&text)
                .map_err(|error| Error::Invalid(format!("{method} {path}: {error}"))),
            401 => Err(Error::Invalid(format!(
                "the hub refused the session's token for {method} {path}: the ticket may have \
                 landed, been released or closed, or the token expired"
            ))),
            404 => Err(Error::NotFound(format!("{method} {path}: {}", message()))),
            409 => Err(Error::Conflict(message())),
            _ if status >= 500 && status != 507 => Err(Error::Unreachable(format!(
                "{method} {path} answered {status}: {}",
                message()
            ))),
            _ => Err(Error::Invalid(format!(
                "{method} {path} answered {status}: {}",
                message()
            ))),
        }
    }

    /// Whether the hub said that its database was busy before it changed anything.
    fn retryable(&self) -> bool {
        match self {
            Sent::Answered { status, text } => {
                *status == RETRYABLE_STATUS
                    && serde_json::from_str::<CloudFailure>(text).is_ok_and(|f| f.retryable)
            }
            Sent::Lost(_) => false,
        }
    }

    /// The `error` of the hub's JSON answer, or the whole body when it has none.
    fn message(text: &str) -> String {
        serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .and_then(|value| value.get("error")?.as_str().map(str::to_owned))
            .unwrap_or_else(|| text.to_owned())
    }
}

/// Why the hub did not confirm a bundle of saved work ([`CloudHub::send_bundle`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BundleFailure {
    /// The hub said it saved nothing: it refused the token, the session's quota or the bundle,
    /// or its database stayed busy before it counted the bundle.
    NotSaved(String),
    /// No answer says whether the hub pushed the work: the connection failed or timed out, or
    /// the hub answered with a server error, which may come after its push.
    Unconfirmed(String),
}

impl CloudHub {
    pub fn new(session: CloudSessionFile, clock: std::sync::Arc<dyn Clock>) -> CloudHub {
        CloudHub {
            agent: crate::cloud::agent(&session.listener, Some(REQUEST_TIMEOUT)),
            session,
            clock,
            retry_pause: Duration::from_millis(500),
        }
    }

    /// The ticket the session's token was minted for.
    pub fn ticket_id(&self) -> &TicketId {
        &self.session.tokens.ticket
    }

    /// The machine the session works as, `cloud-<session>`.
    pub fn machine(&self) -> Result<MachineId> {
        MachineId::new(self.session.tokens.machine.as_str())
            .map_err(|error| Error::Invalid(error.to_string()))
    }

    /// The session as the hub names the holder of its ticket.
    pub fn session(&self) -> Result<SessionId> {
        SessionId::new(self.session.tokens.session.as_str())
            .map_err(|error| Error::Invalid(error.to_string()))
    }

    /// Sends the ticket's saved work as a git bundle, which the hub pushes to the ticket's
    /// saved-work ref (`PUT /cloud/v1/bundle`). It is sent again only while the hub answers that
    /// its database was busy before it counted the bundle; after any other failure the hub may
    /// have pushed it, so the caller learns which of the two it was.
    pub fn send_bundle(&self, bundle: &[u8]) -> std::result::Result<BundleStored, BundleFailure> {
        let body = Some(("application/octet-stream", bundle));
        let sent = self.send_retrying("PUT", "/bundle", body, BUNDLE_TRIES, Sent::retryable);
        let (status, text) = match sent {
            Sent::Lost(error) => return Err(BundleFailure::Unconfirmed(error)),
            Sent::Answered { status, text } => (status, text),
        };
        let message = Sent::message(&text);
        match status {
            200 => serde_json::from_str(&text).map_err(|error| {
                BundleFailure::Unconfirmed(format!("the hub's answer was not understood: {error}"))
            }),
            RETRYABLE_STATUS
                if serde_json::from_str::<CloudFailure>(&text).is_ok_and(|f| f.retryable) =>
            {
                Err(BundleFailure::NotSaved(format!(
                    "{message} (tried {BUNDLE_TRIES} times); release the ticket again later"
                )))
            }
            401 => Err(BundleFailure::NotSaved(
                "the hub refused the session's token: the ticket may have landed, been released \
                 or closed, or the token expired"
                    .to_owned(),
            )),
            507 => Err(BundleFailure::NotSaved(format!(
                "{message}; land the work, or release the ticket with a note that says where \
                 the work is"
            ))),
            _ if status >= 500 => Err(BundleFailure::Unconfirmed(format!(
                "the hub answered {status}: {message}"
            ))),
            _ => Err(BundleFailure::NotSaved(format!(
                "the hub answered {status}: {message}"
            ))),
        }
    }

    /// Makes an `ignite tell` from the session on the hub (`POST /cloud/v1/tells`).
    pub fn tell(&self, tell: &CloudTell) -> Result<CloudTold> {
        self.post("/tells", tell)
    }

    /// Reports that the attached verb `verb` still runs (`POST /cloud/v1/progress`), once, with
    /// no retry: the next report follows within minutes.
    pub fn report_progress(&self, verb: &str) -> Result<()> {
        let progress = CloudProgress {
            verb: verb.to_owned(),
        };
        let _: serde::de::IgnoredAny = self.post("/progress", &progress)?;
        Ok(())
    }

    /// Reports a gate's exit even if the session's work token has already been revoked.
    pub fn report_gate_failure(&self, report: &CloudGateFailure) -> Result<()> {
        let agent = crate::cloud::agent(&self.session.listener, Some(Duration::from_secs(5)));
        let path = "/gate-failure";
        let body = serde_json::to_vec(report).map_err(|error| Error::Invalid(error.to_string()))?;
        let mut attempt = 1;
        loop {
            let sent = self.send_with(
                &agent,
                &self.session.tokens.report_token,
                "POST",
                path,
                Some(("application/json", &body)),
            );
            let retry = match &sent {
                Sent::Lost(_) => true,
                Sent::Answered { status, .. } => *status >= 500 && *status != 507,
            };
            if !retry || attempt == 3 {
                let _: serde::de::IgnoredAny = sent.decode("POST", path)?;
                return Ok(());
            }
            std::thread::sleep(self.retry_pause * attempt);
            attempt += 1;
        }
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.request("GET", path, None)
    }

    fn post<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T> {
        let body = serde_json::to_vec(body).map_err(|error| Error::Invalid(error.to_string()))?;
        self.request("POST", path, Some(("application/json", &body)))
    }

    /// Sends a claim, again after a busy database, a server error or a lost answer, at most
    /// [`CLAIM_TRIES`] times. The session and token stay the same, so a claim that the hub
    /// made before its answer was lost answers the same brief.
    fn claim_ticket(&self, claim: &CloudClaim) -> Result<TicketBrief> {
        let body = serde_json::to_vec(claim).map_err(|error| Error::Invalid(error.to_string()))?;
        let body = Some(("application/json", &body[..]));
        let transient = |sent: &Sent| match sent {
            Sent::Lost(_) => true,
            Sent::Answered { status, .. } => *status >= 500 && *status != 507,
        };
        let sent = self.send_retrying("POST", "/claim", body, CLAIM_TRIES, transient);
        sent.decode("POST", "/claim")
    }

    fn request<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: Option<(&str, &[u8])>,
    ) -> Result<T> {
        self.send(method, path, body).decode(method, path)
    }

    /// Sends a request up to `tries` times while its answer is one that `again` accepts, and
    /// returns the last answer.
    fn send_retrying(
        &self,
        method: &str,
        path: &str,
        body: Option<(&str, &[u8])>,
        tries: u32,
        again: impl Fn(&Sent) -> bool,
    ) -> Sent {
        let mut attempt = 1;
        loop {
            let sent = self.send(method, path, body);
            if attempt >= tries || !again(&sent) {
                return sent;
            }
            std::thread::sleep(self.retry_pause * attempt);
            attempt += 1;
        }
    }

    fn send(&self, method: &str, path: &str, body: Option<(&str, &[u8])>) -> Sent {
        self.send_with(
            &self.agent,
            &self.session.tokens.work_token,
            method,
            path,
            body,
        )
    }

    fn send_with(
        &self,
        agent: &ureq::Agent,
        token: &str,
        method: &str,
        path: &str,
        body: Option<(&str, &[u8])>,
    ) -> Sent {
        let url = self.session.url(path);
        let bearer = format!("Bearer {token}");
        let sent = match (method, body) {
            ("GET", _) => agent.get(&url).header("Authorization", &bearer).call(),
            (_, body) => {
                let (kind, bytes) = body.unwrap_or(("application/json", b"{}"));
                let request = if method == "PUT" {
                    agent.put(&url)
                } else {
                    agent.post(&url)
                };
                request
                    .header("Authorization", &bearer)
                    .header("Content-Type", kind)
                    .send(bytes)
            }
        };
        let answered = sent.and_then(|mut response| {
            let status = response.status().as_u16();
            let text = response.body_mut().read_to_string()?;
            Ok(Sent::Answered { status, text })
        });
        answered.unwrap_or_else(|error| Sent::Lost(format!("{url}: {error}")))
    }

    /// An error unless `ticket` is the session's own.
    fn own(&self, ticket: &TicketId) -> Result<()> {
        if ticket
            .as_str()
            .eq_ignore_ascii_case(self.ticket_id().as_str())
        {
            Ok(())
        } else {
            Err(Error::Invalid(format!(
                "this cloud session works {} only, not {ticket}",
                self.ticket_id()
            )))
        }
    }
}

/// The error of a call a cloud session never makes to the hub.
fn local_only(what: &str) -> Error {
    Error::Invalid(format!("a cloud session does not {what}"))
}

impl Hub for CloudHub {
    /// The fleet's entries for `keys` (`POST /cloud/v1/results/lookup`). A failure to ask is an
    /// error, which the result cache counts as a miss for every key.
    fn lookup(&self, keys: &[ResultKey]) -> Result<Vec<Option<CachedResult>>> {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let request = LookupRequest {
            keys: keys.to_vec(),
        };
        let reply: LookupReply = self.post("/results/lookup", &request)?;
        if reply.results.len() != keys.len() {
            return Err(Error::Invalid(format!(
                "the hub answered {} of {} result keys",
                reply.results.len(),
                keys.len()
            )));
        }
        Ok(reply.results)
    }

    fn store(&self, _results: &[NewResult]) -> Result<()> {
        Ok(())
    }

    fn next(&self, _free: &MachineFree) -> Result<Option<Reservation>> {
        Ok(None)
    }

    fn claim(&self, claim: &Claim) -> Result<TicketBrief> {
        self.own(&claim.ticket)?;
        self.claim_ticket(&CloudClaim {
            tree: claim.tree.clone(),
        })
    }

    fn landed(&self, landed: &Landed) -> Result<LandedReply> {
        self.own(&landed.ticket)?;
        self.post("/landed", landed)
    }

    /// The emergency in force (`GET /cloud/v1/emergency`). A cloud session sends no heartbeat,
    /// so this is the only way its landings learn of an emergency.
    fn emergency_in_force(&self) -> Result<Option<ignite_core::protocol::emergency::Emergency>> {
        let reply: ignite_core::protocol::emergency::EmergencyReply = self.get("/emergency")?;
        Ok(reply.emergency)
    }

    fn lease(&self, name: &str, op: LeaseOp) -> Result<LeaseReply> {
        let (holder, ttl_s, payload) = match op {
            LeaseOp::Acquire {
                holder,
                ttl_s,
                payload,
                ..
            }
            | LeaseOp::Renew {
                holder,
                ttl_s,
                payload,
                ..
            } => (holder, ttl_s, payload),
            other @ LeaseOp::Release { .. } => {
                return Ok(LeaseReply::Held(Lease {
                    name: name.to_owned(),
                    holder: format!("{other:?}"),
                    machine: self.session.tokens.machine.clone(),
                    expires_at: self.clock.now(),
                    payload: serde_json::Value::Null,
                    waiters: Vec::new(),
                }));
            }
        };
        let ttl = f64::from(u32::try_from(ttl_s).unwrap_or(u32::MAX));
        Ok(LeaseReply::Held(Lease {
            name: name.to_owned(),
            holder,
            machine: self.session.tokens.machine.clone(),
            expires_at: self.clock.now().plus_seconds(ttl),
            payload: payload.unwrap_or(serde_json::Value::Null),
            waiters: Vec::new(),
        }))
    }

    fn feed(&self, since: ignite_core::ids::Seq, _wait_s: u32) -> Result<FeedBatch> {
        Ok(FeedBatch {
            seq: since,
            changes: Vec::new(),
        })
    }

    fn records(&self, batch: &[Record]) -> Result<()> {
        self.numbered_records(batch).map(|_| ())
    }

    /// Sends the records of the session's commands (`POST /cloud/v1/records`), so the hub sees
    /// what each build and check of a cloud landing cost as it ends. The hub stores them under
    /// the session's own machine, session and ticket.
    fn numbered_records(&self, batch: &[Record]) -> Result<Vec<RecordId>> {
        #[derive(serde::Deserialize)]
        struct Numbered {
            #[serde(default)]
            ids: Vec<RecordId>,
        }
        if batch.is_empty() {
            return Ok(Vec::new());
        }
        let request = RecordBatch {
            records: batch.to_vec(),
        };
        let numbered: Numbered = self.post("/records", &request)?;
        Ok(numbered.ids)
    }

    fn metrics(&self, _import: &MetricsImport) -> Result<()> {
        Ok(())
    }

    fn flaky(&self, _report: &FlakyReport) -> Result<()> {
        Ok(())
    }

    fn tip_claim(&self, _claim: &TipClaim) -> Result<TipClaimReply> {
        Err(local_only("verify tips"))
    }

    fn tip_verified(&self, _verified: &TipVerified) -> Result<()> {
        Err(local_only("verify tips"))
    }

    fn tip_candidate(&self) -> Result<Option<TipCandidate>> {
        Err(local_only("verify tips"))
    }

    fn update_tip_candidate(&self, _update: &TipCandidateUpdate) -> Result<bool> {
        Err(local_only("verify tips"))
    }

    fn regression(&self, _report: &RegressionReport) -> Result<RegressionFiled> {
        Err(local_only("file regressions"))
    }

    fn resolve_cloud_baseline(
        &self,
        evidence: Option<&BaselineFailure>,
    ) -> Result<Option<BaselineResolution>> {
        let evidence = evidence.ok_or_else(|| {
            Error::Invalid("the staging and candidate failures have no matching result keys".into())
        })?;
        self.post("/baseline-failure", evidence).map(Some)
    }

    fn audit(&self, _report: &AuditReport) -> Result<ReportFiled> {
        Err(local_only("audit the result cache"))
    }

    fn find(&self, _find: &ExplorationFind) -> Result<ReportFiled> {
        Err(local_only("explore"))
    }

    fn ticket(&self, id: &TicketId) -> Result<TicketDetail> {
        self.get(&format!("/tickets/{id}?history=1"))
    }

    fn verdict(
        &self,
        _key: &ignite_core::protocol::hub::VerdictKey,
    ) -> Result<Option<ignite_core::protocol::hub::Verdict>> {
        Ok(None)
    }

    fn store_verdict(&self, _verdict: &ignite_core::protocol::hub::Verdict) -> Result<()> {
        Ok(())
    }
}

impl TicketDesk for CloudHub {
    fn detail(&self, ticket: &TicketId) -> Result<TicketDetail> {
        Hub::ticket(self, ticket)
    }

    fn history(&self, _machine: &MachineId) -> Result<Vec<Worked>> {
        Ok(Vec::new())
    }

    fn claim(&self, claim: &ClaimRequest) -> Result<TicketBrief> {
        match &claim.target {
            Target::Ticket { id, .. } => {
                self.own(id)?;
                self.claim_ticket(&CloudClaim {
                    tree: claim.tree.clone(),
                })
            }
            Target::Adhoc(_) => Err(local_only("file tickets")),
        }
    }

    /// The hub answers a claim the session already holds with its brief again.
    fn brief(&self, ticket: &TicketId, _session: &SessionId) -> Result<TicketBrief> {
        self.own(ticket)?;
        let detail = Hub::ticket(self, ticket)?;
        let tree = detail
            .ticket
            .tree
            .ok_or_else(|| Error::NotFound(format!("{ticket} is held in no tree")))?;
        self.claim_ticket(&CloudClaim { tree })
    }

    /// The hub records the ref its own machine pushed the session's last bundle to as the saved
    /// branch, whatever `release.saved` names.
    fn release(&self, release: &ReleaseRequest) -> Result<()> {
        self.own(&release.ticket)?;
        let _: serde_json::Value = self.post(
            "/release",
            &CloudRelease {
                reason: release.note.clone(),
                needs: release.needs.clone(),
                files: release.saved.files.clone(),
                cause: release.cause,
                hold: release.hold,
            },
        )?;
        Ok(())
    }

    /// Closes the session's own ticket, which needs no landing. The hub takes the machine and
    /// session from the work token, so `_machine` and `_session` are not sent.
    fn close(
        &self,
        ticket: &TicketId,
        _machine: &MachineId,
        _session: &SessionId,
        reason: &str,
    ) -> Result<()> {
        self.own(ticket)?;
        let _: serde_json::Value = self.post(
            "/close",
            &CloudClose {
                ticket: ticket.clone(),
                reason: reason.to_owned(),
            },
        )?;
        Ok(())
    }
}

/// `ignite tell` in a cloud session: the hub makes the tell, as a fleet machine's daemon makes
/// it (see `ignite_core::protocol::tell`), with the session as the sender.
pub struct CloudTellVerb(pub std::sync::Arc<CloudHub>);

impl Verb for CloudTellVerb {
    fn name(&self) -> &'static str {
        "tell"
    }

    fn run(&self, _ctx: &Context, req: &Request) -> Reply {
        let tell = CloudTell {
            args: req.args.clone(),
        };
        match self.0.tell(&tell) {
            Ok(CloudTold {
                refused: true,
                text,
            }) => Reply::text(Exit::Usage, text),
            Ok(CloudTold { text, .. }) => Reply::text(Exit::Success, text),
            Err(error) => Reply::text(crate::dispatchd::hub_exit(&error), error.to_string()),
        }
    }
}

/// The check history of a cloud session: the fleet's, read through the cloud listener as a
/// fleet machine reads it on the private API (see `crate::checks::sources::HubHistory`).
pub struct CloudHistory(pub std::sync::Arc<CloudHub>);

impl crate::checks::sources::CheckHistory for CloudHistory {
    fn stats(&self, family: &str) -> Result<CheckStatsReply> {
        self.stats_in(family, &[])
    }

    fn stats_in(&self, family: &str, areas: &[String]) -> Result<CheckStatsReply> {
        crate::checks::sources::read_stats(family, areas, None, |path| self.0.get(path))
    }

    fn stats_in_day(
        &self,
        family: &str,
        areas: &[String],
        day: i64,
        platform: Option<ignite_core::config::Os>,
    ) -> Result<CheckStatsReply> {
        let tip = Some((day, platform));
        crate::checks::sources::read_stats(family, areas, tip, |path| self.0.get(path))
    }

    fn fix_outcomes(&self, check: &str) -> Result<Vec<CheckFix>> {
        let check = crate::checks::sources::encoded(check);
        self.0.get(&format!("/checks/fix-outcomes?check={check}"))
    }

    fn product_fixes(&self) -> Result<Vec<CheckFix>> {
        self.0.get("/checks/fix-outcomes?outcome=product")
    }
}

impl crate::cloud_progress::ProgressSink for CloudHub {
    fn progress(&self, verb: &str) -> Result<()> {
        self.report_progress(verb)
    }
}

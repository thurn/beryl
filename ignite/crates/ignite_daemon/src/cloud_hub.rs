//! The daemon's hub in a cloud session: every call goes to the hub's cloud listener with the
//! session's work token, and only to the routes under `/cloud/v1/` (see
//! [`ignite_core::protocol::cloud`]).
//!
//! A cloud session works one ticket on one tree, the container's checkout, and lives only as
//! long as its container. So it claims, lands and releases its own ticket through the cloud
//! routes, and keeps everything else to itself: the result cache, records, metrics, flaky
//! reports, transcripts and verdicts stay local (a lookup finds nothing and a store keeps
//! nothing), it is offered no other work, and it takes no part in tip verification. The landing
//! lease is always granted, since the session has one landing tree, and a push that loses a
//! race for `staging` is refused by the remote as it would be anyway.

use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;

use ignite_core::admission::Worked;
use ignite_core::ids::{MachineId, SessionId, TicketId};
use ignite_core::protocol::client::{Exit, Reply, Request};
use ignite_core::protocol::cloud::{BundleStored, CloudClaim, CloudRelease, CloudSessionFile};
use ignite_core::protocol::hub::{
    AuditReport, CachedResult, Claim, ExplorationFind, FlakyReport, Landed, LandedReply,
    MachineFree, MetricsImport, NewResult, Record, RegressionFiled, RegressionReport, ReportFiled,
    Reservation, ResultKey, TicketBrief, TipClaim, TipClaimReply, TipVerified,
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

/// The hub of a cloud session.
pub struct CloudHub {
    session: CloudSessionFile,
    agent: ureq::Agent,
    clock: std::sync::Arc<dyn Clock>,
}

impl CloudHub {
    pub fn new(session: CloudSessionFile, clock: std::sync::Arc<dyn Clock>) -> CloudHub {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(REQUEST_TIMEOUT))
            .build();
        CloudHub {
            session,
            agent: ureq::Agent::new_with_config(config),
            clock,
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
    /// saved-work ref (`PUT /cloud/v1/bundle`).
    pub fn send_bundle(&self, bundle: &[u8]) -> Result<BundleStored> {
        self.request("PUT", "/bundle", Some(("application/octet-stream", bundle)))
    }

    /// Makes an `ignite tell` from the session on the hub (`POST /cloud/v1/tells`).
    pub fn tell(&self, tell: &CloudTell) -> Result<CloudTold> {
        self.post("/tells", tell)
    }

    fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.request("GET", path, None)
    }

    fn post<B: Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T> {
        let body = serde_json::to_vec(body).map_err(|error| Error::Invalid(error.to_string()))?;
        self.request("POST", path, Some(("application/json", &body)))
    }

    fn request<T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: Option<(&str, &[u8])>,
    ) -> Result<T> {
        let url = self.session.url(path);
        let bearer = format!("Bearer {}", self.session.tokens.work_token);
        let sent = match (method, body) {
            ("GET", _) => self.agent.get(&url).header("Authorization", &bearer).call(),
            (_, body) => {
                let (kind, bytes) = body.unwrap_or(("application/json", b"{}"));
                let request = if method == "PUT" {
                    self.agent.put(&url)
                } else {
                    self.agent.post(&url)
                };
                request
                    .header("Authorization", &bearer)
                    .header("Content-Type", kind)
                    .send(bytes)
            }
        };
        let mut response = sent.map_err(|error| Error::Unreachable(format!("{url}: {error}")))?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|error| Error::Unreachable(format!("{url}: {error}")))?;
        let message = || {
            serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|value| {
                    value
                        .get("error")
                        .and_then(|e| e.as_str())
                        .map(str::to_owned)
                })
                .unwrap_or_else(|| text.clone())
        };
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
    fn lookup(&self, keys: &[ResultKey]) -> Result<Vec<Option<CachedResult>>> {
        Ok(vec![None; keys.len()])
    }

    fn store(&self, _results: &[NewResult]) -> Result<()> {
        Ok(())
    }

    fn next(&self, _free: &MachineFree) -> Result<Option<Reservation>> {
        Ok(None)
    }

    fn claim(&self, claim: &Claim) -> Result<TicketBrief> {
        self.own(&claim.ticket)?;
        self.post(
            "/claim",
            &CloudClaim {
                tree: claim.tree.clone(),
            },
        )
    }

    fn landed(&self, landed: &Landed) -> Result<LandedReply> {
        self.own(&landed.ticket)?;
        self.post("/landed", landed)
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

    fn records(&self, _batch: &[Record]) -> Result<()> {
        Ok(())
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
                self.post(
                    "/claim",
                    &CloudClaim {
                        tree: claim.tree.clone(),
                    },
                )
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
        self.post("/claim", &CloudClaim { tree })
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
            },
        )?;
        Ok(())
    }

    fn close(
        &self,
        _ticket: &TicketId,
        _machine: &MachineId,
        _session: &SessionId,
        _reason: &str,
    ) -> Result<()> {
        Err(local_only(
            "close tickets; land the work, or release the ticket with a note",
        ))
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

/// The check history of a cloud session, which reads none: the hub serves it only on its
/// private API. The gate then scores checks as it does when the hub cannot be reached.
pub struct NoHistory;

impl NoHistory {
    fn none<T>() -> Result<T> {
        Err(Error::NotFound(
            "a cloud session reads no check history from the hub".to_owned(),
        ))
    }
}

impl crate::checks::sources::CheckHistory for NoHistory {
    fn stats(&self, _family: &str) -> Result<ignite_core::protocol::hub::CheckStatsReply> {
        Self::none()
    }

    fn fix_outcomes(&self, _check: &str) -> Result<Vec<ignite_core::protocol::hub::CheckFix>> {
        Self::none()
    }

    fn product_fixes(&self) -> Result<Vec<ignite_core::protocol::hub::CheckFix>> {
        Self::none()
    }
}

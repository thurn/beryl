//! The daemon's HTTP client for the hub, on `ureq`.
//!
//! Every request carries the machine's token as `Authorization: Bearer <token>` and the writer as
//! `X-Actor`. A request that cannot reach the hub, or that the hub answers with a server error,
//! is tried again a few times; after that it fails with [`Error::Unreachable`], which verbs
//! report with exit code 4.
//!
//! A request the hub answers with 401 is sent once more after the client reads the token again
//! from the machine's identity file, when it was given one ([`HubClient::reading_token_from`]):
//! an `ignite install` that registered the machine again while the daemon or a verb process ran
//! may have saved a token other than the one they read at their start.
//!
//! [`too_large`] identifies a body the caller can split and send again.

use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;

use ignite_core::config::HubConfig;
use ignite_core::ids::{CheckName, Commit, RecordId, Seq, TicketId};
use ignite_core::protocol::cli::{TranscriptAppend, TranscriptPage};
use ignite_core::protocol::hub::{
    AuditReport, CachedResult, Claim, CulpritSearcher, ExplorationFind, FlakyReport,
    IncompleteReport, JusticiarCleared, JusticiarReport, Landed, LandedCommit, LandedReply,
    LandingAttribution, LandingRegression, LandingsReply, LandingsRequest, ListingKey,
    ListingLookup, ListingReply, LookupReply, LookupRequest, MAX_BODY_BYTES, MachineFree,
    MetricsImport, NewResult, OpenRegression, OpenRegressions, Pause, Record, RecordBatch,
    RegressionAttribution, RegressionFiled, RegressionReport, ReportFiled, Reservation, ResultKey,
    RevertFiled, Reverted, SessionTitle, StoreRequest, StoredListing, TicketBrief,
    TipCheckFailures, TipClaim, TipClaimReply, TipUnclaimed, TipUnclaimedReply, TipVerified,
    TipWaiting, TipWaitingFiled, Verdict, VerdictKey,
    landing_move::{LandingMove, LandingMoveReply},
};
use ignite_core::protocol::tickets::{
    BatchReply, BatchRequest, FeedBatch, ImportReply, ImportRequest, Lease, LeaseBusy, LeaseOp,
    LeaseReply, Ticket, TicketDetail, TicketQuery, WholeTicket,
};
use ignite_core::tipround::{
    LastTipRound, TipBudgetPlan, TipCandidate, TipCandidateUpdate, TipCosts, TipCostsRequest,
    TipCoverage, TipCoverageUpdate, TipRound, TipRoundFiled, TipSelection, TipSelectionUpdate,
};
use ignite_core::traits::{Error, Hub, Result};

use crate::update::IdentityFile;

mod cloud;
mod delegate;
mod dispatch;
mod failure_log;
mod listing_parts;
mod response;
mod retry;
mod ticket_query;
mod tip_costs;
mod tip_selection;
pub use failure_log::{FailureLog, HUB_WRITES};
use response::decode;
pub use response::{READ_ONLY, TOO_LARGE, read_only, too_large};

/// How long an ordinary request may take before it counts as unreachable.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// The most keys one `POST /results/lookup` asks for. The hub answers this many in a few
/// seconds even when busy, well inside [`REQUEST_TIMEOUT`].
const LOOKUP_CHUNK: usize = 10_000;

/// How long a request goes on trying a hub that is restarting: one whose port refuses
/// connections, or whose proxy (`tailscale serve`) answers 502, 503 or 504 because nothing
/// listens behind it. The hub's own service restarts it in well under a second, and a daemon
/// that served the hub took longer, so a restart within this window is invisible to callers.
pub const RESTART_WINDOW: Duration = Duration::from_secs(15);

/// The longest pause between two tries.
const MAX_RETRY_PAUSE: Duration = Duration::from_secs(2);

/// The largest `GET /export` reply the ticket mirror reads. A page holds about 4 MiB of
/// tickets plus the whole of its last one, and one ticket can be over 10 MiB: history rows
/// written before metadata changes recorded only the keys that differ copied a fault ticket's
/// whole metadata, which could name thousands of checks, twice per row. The mirror must copy
/// every ticket, so this is a bound on memory, not on ticket size.
const MAX_EXPORT_BYTES: u64 = 256 * 1024 * 1024;

/// The hub at `base` (`<url>/<project>/api`), writing as `actor` with the machine's token.
#[derive(Clone, Debug)]
pub struct HubClient {
    pub base: String,
    /// The token sent as the bearer, shared by the client's clones so that a token read again
    /// serves all of them.
    token: Arc<RwLock<String>>,
    /// The file the token is read from again after a 401 (see the module documentation).
    token_file: Option<IdentityFile>,
    pub actor: String,
    /// How many times a failed request is tried again.
    pub retries: u32,
    /// The pause before the first retry; each later retry waits one pause longer, up to two
    /// seconds.
    pub retry_pause: Duration,
    /// How long a hub that looks restarting is tried, beyond `retries` (see [`RESTART_WINDOW`]).
    pub restart_window: Duration,
    agent: ureq::Agent,
}

/// A response the hub sent, with its status.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl HubClient {
    /// The client for the hub that `ignite.toml` names.
    pub fn new(hub: &HubConfig, token: &str, actor: &str) -> HubClient {
        let base = format!("{}/{}/api", hub.url.trim_end_matches('/'), hub.project);
        HubClient::with_base(base, token, actor)
    }

    /// The client for the API at `base`.
    pub fn with_base(base: impl Into<String>, token: &str, actor: &str) -> HubClient {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(REQUEST_TIMEOUT))
            .build();
        HubClient {
            base: base.into(),
            token: Arc::new(RwLock::new(token.to_owned())),
            token_file: None,
            actor: actor.to_owned(),
            retries: 3,
            retry_pause: Duration::from_millis(500),
            restart_window: RESTART_WINDOW,
            agent: ureq::Agent::new_with_config(config),
        }
    }

    /// The client, reading the token again from `file` when the hub answers 401.
    #[must_use]
    pub fn reading_token_from(mut self, file: IdentityFile) -> HubClient {
        self.token_file = Some(file);
        self
    }

    /// The token the client sends.
    pub fn token(&self) -> String {
        self.token
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Reads the token again from the identity file, and says whether a request refused with
    /// 401 is worth sending again: there is a file and it holds a token. The token in the file
    /// replaces the one held even when they are the same, since the file is what
    /// `ignite install` writes.
    fn reread_token(&self) -> bool {
        let Some(file) = &self.token_file else {
            return false;
        };
        let token = match file.load() {
            Ok(Some(identity)) => identity.token,
            Ok(None) => None,
            Err(error) => {
                eprintln!("ignite: cannot read the machine's token again: {error}");
                None
            }
        };
        let Some(token) = token else {
            return false;
        };
        *self.token.write().unwrap_or_else(PoisonError::into_inner) = token;
        true
    }

    /// `GET <path>` with the query's pairs.
    fn get<R: DeserializeOwned>(&self, path: &str, query: &[(&str, String)]) -> Result<R> {
        self.get_with_limit(path, query, None)
    }

    fn get_with_limit<R: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        limit: Option<u64>,
    ) -> Result<R> {
        let url = format!("{}{path}", self.base);
        let answer = self.with_retries(path, limit, || {
            let mut request = self.authorized(self.agent.get(&url));
            for (key, value) in query {
                request = request.query(*key, value);
            }
            request.call()
        })?;
        decode(path, &self.ok(path, answer)?.body)
    }

    pub(crate) fn post<B: Serialize, R: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<R> {
        let answer = self.post_raw(path, body, None)?;
        decode(path, &self.ok(path, answer)?.body)
    }

    /// Like `post`, for a reply that grows with the number of checks. It gets as much room as
    /// the hub allows for an upload, because the HTTP client's default 10 MiB cap otherwise
    /// fails the call once thousands of checks are involved.
    fn post_large<B: Serialize, R: DeserializeOwned>(&self, path: &str, body: &B) -> Result<R> {
        let answer = self.post_raw(path, body, Some(MAX_BODY_BYTES))?;
        decode(path, &self.ok(path, answer)?.body)
    }

    /// The listings the hub holds for `keys`, with a listing stored in parts still a head.
    pub(crate) fn listings_raw(&self, keys: &[ListingKey]) -> Result<Vec<Option<String>>> {
        let request = ListingLookup {
            keys: keys.to_vec(),
            presence_only: false,
        };
        // The hub sends several separately stored listings in one reply. Give that reply as
        // much room as the hub allows for an upload so the HTTP client's default cap doesn't
        // make all of the requested listings appear missing during tip verification.
        let path = "/listings/lookup";
        let answer = self.post_raw(path, &request, Some(MAX_BODY_BYTES))?;
        let reply: ListingReply = decode(path, &self.ok(path, answer)?.body)?;
        Ok(reply.listings)
    }

    fn post_raw<B: Serialize>(
        &self,
        path: &str,
        body: &B,
        success_body_limit: Option<u64>,
    ) -> Result<Answer> {
        let bytes = serde_json::to_vec(body).map_err(|e| Error::Invalid(e.to_string()))?;
        // The hub answers an oversized body with 413 and closes the connection before reading
        // it, so the client, still writing, sees a broken pipe instead of the 413. Checking the
        // size first gives the caller the verdict without sending the body.
        if bytes.len() as u64 > MAX_BODY_BYTES {
            return Err(Error::Invalid(format!(
                "{TOO_LARGE}{path}: the body is {} bytes, over the hub's limit of \
                 {MAX_BODY_BYTES}; it was not sent",
                bytes.len()
            )));
        }
        let url = format!("{}{path}", self.base);
        self.with_retries(path, success_body_limit, || {
            self.authorized(self.agent.post(&url))
                .header("Content-Type", "application/json")
                .send(&bytes[..])
        })
    }

    fn authorized<B>(&self, request: ureq::RequestBuilder<B>) -> ureq::RequestBuilder<B> {
        request
            .header("Authorization", &format!("Bearer {}", self.token()))
            .header("X-Actor", &self.actor)
    }
}

impl Hub for HubClient {
    /// Sends the keys in requests of at most [`LOOKUP_CHUNK`] keys, one after another, and
    /// joins the replies in order. A tip round looks up every required check at once, about
    /// 180,000 keys, and a busy hub could not answer that in one request within
    /// [`REQUEST_TIMEOUT`], which failed the whole round.
    fn lookup(&self, keys: &[ResultKey]) -> Result<Vec<Option<CachedResult>>> {
        let path = "/results/lookup";
        let mut results = Vec::with_capacity(keys.len());
        for chunk in keys.chunks(LOOKUP_CHUNK) {
            let request = LookupRequest {
                keys: chunk.to_vec(),
            };
            // Each hit echoes its key with the cached verdict, so even a chunk's reply can
            // pass the HTTP client's default cap. Allow a larger, bounded body.
            let answer = self.post_raw(path, &request, Some(MAX_BODY_BYTES))?;
            let reply: LookupReply = decode(path, &self.ok(path, answer)?.body)?;
            if reply.results.len() != chunk.len() {
                return Err(Error::Invalid(format!(
                    "{path}: the hub answered {} of {} keys",
                    reply.results.len(),
                    chunk.len()
                )));
            }
            results.extend(reply.results);
        }
        Ok(results)
    }

    fn store(&self, results: &[NewResult]) -> Result<()> {
        let request = StoreRequest {
            results: results.to_vec(),
            areas: Vec::new(),
        };
        let _: serde_json::Value = self.post("/results/store", &request)?;
        Ok(())
    }

    /// The hub answers `POST /next` with a reservation, or `null` when it has nothing.
    fn next(&self, free: &MachineFree) -> Result<Option<Reservation>> {
        self.post("/next", free)
    }

    fn refuse_reservation(&self, reservation: &Reservation) -> Result<()> {
        let _: serde_json::Value = self.post("/reservations/refuse", reservation)?;
        Ok(())
    }

    fn next_explained(&self, free: &MachineFree) -> Result<ignite_core::protocol::hub::NextReply> {
        // Keep `room`: a daemon sends no idle workers, so the room is all the hub reserves by.
        let free = MachineFree {
            explain: true,
            ..free.clone()
        };
        self.post("/next", &free)
    }

    fn claim(&self, claim: &Claim) -> Result<TicketBrief> {
        self.post("/claims", claim)
    }

    fn landed(&self, landed: &Landed) -> Result<LandedReply> {
        self.post("/landed", landed)
    }

    fn lease(&self, name: &str, op: LeaseOp) -> Result<LeaseReply> {
        let path = format!("/leases/{name}");
        let answer = self.post_raw(&path, &op, None)?;
        if answer.status == 409 {
            return Ok(LeaseReply::Busy(decode::<LeaseBusy>(&path, &answer.body)?));
        }
        Ok(LeaseReply::Held(decode::<Lease>(
            &path,
            &self.ok(&path, answer)?.body,
        )?))
    }

    fn feed(&self, since: Seq, wait_s: u32) -> Result<FeedBatch> {
        let url = format!("{}/feed", self.base);
        let timeout = REQUEST_TIMEOUT + Duration::from_secs(u64::from(wait_s));
        let answer = self.with_retries("/feed", None, || {
            self.authorized(self.agent.get(&url))
                .query("since", since.0.to_string())
                .query("wait", wait_s.to_string())
                .config()
                .timeout_global(Some(timeout))
                .build()
                .call()
        })?;
        decode("/feed", &self.ok("/feed", answer)?.body)
    }

    fn records(&self, batch: &[Record]) -> Result<()> {
        self.numbered_records(batch).map(drop)
    }

    fn numbered_records(&self, batch: &[Record]) -> Result<Vec<RecordId>> {
        // A reply without IDs still means the records were taken.
        #[derive(serde::Deserialize)]
        struct Numbered {
            #[serde(default)]
            ids: Vec<RecordId>,
        }
        let request = RecordBatch {
            records: batch.to_vec(),
        };
        let numbered: Numbered = self.post("/records", &request)?;
        Ok(numbered.ids)
    }

    fn metrics(&self, import: &MetricsImport) -> Result<()> {
        let _: serde_json::Value = self.post("/metrics/import", import)?;
        Ok(())
    }

    fn flaky(&self, report: &FlakyReport) -> Result<()> {
        let _: serde_json::Value = self.post("/flaky", report)?;
        Ok(())
    }

    fn flaky_batch(&self, reports: &[FlakyReport]) -> Result<()> {
        match self.post::<_, serde_json::Value>("/flaky/batch", &reports) {
            Ok(_) => Ok(()),
            // Older hubs still apply their original policy to the individual reports.
            Err(Error::NotFound(_)) => reports.iter().try_for_each(|report| self.flaky(report)),
            Err(error) => Err(error),
        }
    }

    fn transcripts(&self, append: &TranscriptAppend) -> Result<()> {
        let _: serde_json::Value = self.post("/transcripts/append", append)?;
        Ok(())
    }

    fn transcript_page(&self, target: &str, after: i64) -> Result<Option<TranscriptPage>> {
        match self.get(
            &format!("/transcripts/{target}"),
            &[("after", after.to_string())],
        ) {
            Err(Error::NotFound(_)) => Ok(None),
            page => page.map(Some),
        }
    }

    fn session_title(&self, title: &SessionTitle) -> Result<()> {
        let _: serde_json::Value = self.post("/session-titles", title)?;
        Ok(())
    }

    fn tip_claim(&self, claim: &TipClaim) -> Result<TipClaimReply> {
        self.post("/tips/claim", claim)
    }

    fn tip_unclaimed(&self, ask: &TipUnclaimed) -> Result<TipUnclaimedReply> {
        self.post_large("/tips/unclaimed", ask)
    }

    fn tip_candidate(&self) -> Result<Option<TipCandidate>> {
        match self.get("/tips/candidate", &[]) {
            Err(Error::NotFound(_)) => Ok(None),
            reply => reply,
        }
    }

    fn update_tip_candidate(&self, update: &TipCandidateUpdate) -> Result<bool> {
        if update.replacement.fallback.is_some()
            || update
                .expected
                .as_ref()
                .is_some_and(|tip| tip.fallback.is_some())
        {
            // An older hub would accept the commit but discard the fallback's bounds.
            return match self.post("/tips/candidate/fallback", update) {
                Err(Error::NotFound(_)) => Ok(false),
                reply => reply,
            };
        }
        match self.post("/tips/candidate/update", update) {
            // An older hub has no candidate slot. Keep verifying during a rolling upgrade.
            Err(Error::NotFound(_)) => Ok(true),
            reply => reply,
        }
    }

    fn tip_budget(
        &self,
        commit: &Commit,
        platform: ignite_core::config::Os,
    ) -> Result<Option<TipBudgetPlan>> {
        match self.get_with_limit(
            "/tips/budget",
            &[
                ("commit", commit.to_string()),
                ("platform", platform.to_string()),
            ],
            Some(MAX_BODY_BYTES),
        ) {
            Err(Error::NotFound(_)) => Ok(None),
            reply => reply,
        }
    }

    fn put_tip_budget(&self, plan: &TipBudgetPlan) -> Result<bool> {
        match self.post("/tips/budget", plan) {
            Err(Error::NotFound(_)) => Ok(false),
            reply => reply,
        }
    }

    fn tip_selection(&self, commit: &Commit) -> Result<Option<TipSelection>> {
        self.read_tip_selection(commit)
    }

    fn update_tip_selection(&self, update: &TipSelectionUpdate) -> Result<Option<bool>> {
        match self.post("/tips/selection", update) {
            Err(Error::NotFound(_)) => Ok(None),
            reply => reply.map(Some),
        }
    }

    fn tip_coverage(&self) -> Result<TipCoverage> {
        match self.get("/tips/coverage", &[]) {
            Err(Error::NotFound(_)) => Ok(TipCoverage::default()),
            reply => reply,
        }
    }

    fn update_tip_coverage(&self, update: &TipCoverageUpdate) -> Result<bool> {
        self.post("/tips/coverage/update", update)
    }

    fn tip_check_failures(&self, failures: &TipCheckFailures) -> Result<()> {
        let _: serde_json::Value = self.post("/tips/failures", failures)?;
        Ok(())
    }

    fn regression_repairs(
        &self,
        failures: &TipCheckFailures,
    ) -> Result<Vec<ignite_core::protocol::hub::RegressionRepair>> {
        match self.post_large("/regressions/repairs", failures) {
            Err(Error::NotFound(_)) => Ok(Vec::new()),
            reply => reply,
        }
    }

    fn tip_verified(&self, verified: &TipVerified) -> Result<()> {
        let _: serde_json::Value = self.post("/tips/verified", verified)?;
        Ok(())
    }

    fn regression(&self, report: &RegressionReport) -> Result<RegressionFiled> {
        self.post("/regressions", report)
    }

    fn landing_regression(&self, failure: &LandingRegression) -> Result<RegressionFiled> {
        match self.post("/regressions/landing", failure) {
            Err(Error::NotFound(_)) => self.regression(&failure.report),
            reply => reply,
        }
    }

    fn next_landing_attribution(&self) -> Result<Option<LandingAttribution>> {
        match self.get("/regressions/landing", &[]) {
            Err(Error::NotFound(_)) => Ok(None),
            reply => reply,
        }
    }

    fn landing_attribution_current(&self, pending: &LandingAttribution) -> Result<bool> {
        match self.post("/regressions/attribution/current", pending) {
            Err(Error::NotFound(_)) => Ok(true),
            reply => reply,
        }
    }

    fn culprit_searcher(&self, check: &CheckName) -> Result<Option<CulpritSearcher>> {
        // A hub older than the route has every machine search for itself.
        match self.get("/regressions/searcher", &[("check", check.to_string())]) {
            Err(Error::NotFound(_)) => Ok(None),
            reply => reply,
        }
    }

    fn handoff_regression(&self, failure: &LandingRegression) -> Result<RegressionFiled> {
        self.post("/regressions/handoff", failure)
    }

    fn attribute_regression(&self, attribution: &RegressionAttribution) -> Result<()> {
        let _: serde_json::Value = self.post("/regressions/attribution", attribution)?;
        Ok(())
    }

    fn reverted(&self, reverted: &Reverted) -> Result<RevertFiled> {
        self.post("/reverted", reverted)
    }

    fn open_regressions(&self) -> Result<Vec<OpenRegression>> {
        let reply: OpenRegressions = self.get("/regressions/open", &[])?;
        Ok(reply.regressions)
    }

    fn audit(&self, report: &AuditReport) -> Result<ReportFiled> {
        self.post("/audits", report)
    }

    fn find(&self, find: &ExplorationFind) -> Result<ReportFiled> {
        self.post("/finds", find)
    }

    fn justiciar(&self, report: &JusticiarReport) -> Result<ReportFiled> {
        self.post("/justiciar", report)
    }

    fn justiciar_cleared(&self, report: &JusticiarCleared) -> Result<()> {
        self.post::<_, serde_json::Value>("/justiciar/cleared", report)
            .map(|_| ())
    }

    fn incomplete(&self, report: &IncompleteReport) -> Result<ReportFiled> {
        self.post("/incomplete", report)
    }

    fn pause(&self, pause: &Pause) -> Result<()> {
        let _: serde_json::Value = self.post("/pause", pause)?;
        Ok(())
    }

    fn shed(&self, order: &ignite_core::protocol::hub::shed::ShedOrder) -> Result<()> {
        self.post::<_, serde_json::Value>("/shed", order)
            .map(|_| ())
    }

    fn stop(&self, order: &ignite_core::protocol::hub::stop::StopOrder) -> Result<()> {
        self.post::<_, serde_json::Value>("/stop", order)
            .map(|_| ())
    }

    fn landing_move(&self, ask: &LandingMove) -> Result<LandingMoveReply> {
        self.post("/landing/move", ask)
    }

    fn pending_releases(
        &self,
        ask: &ignite_core::protocol::hub::release_queue::PendingReleasesAsk,
    ) -> Result<ignite_core::protocol::hub::release_queue::PendingReleases> {
        self.post("/releases/pending", ask)
    }

    fn release_settled(
        &self,
        settled: &ignite_core::protocol::hub::release_queue::ReleaseSettled,
    ) -> Result<()> {
        self.post::<_, serde_json::Value>("/releases/settled", settled)
            .map(|_| ())
    }

    fn recover_release(&self, release: &ignite_core::protocol::hub::Release) -> Result<()> {
        self.post::<_, serde_json::Value>("/release/recover", release)
            .map(|_| ())
    }

    fn shed_done(&self, done: &ignite_core::protocol::hub::shed::ShedDone) -> Result<()> {
        self.post::<_, serde_json::Value>("/shed/done", done)
            .map(|_| ())
    }

    fn set_fleet_machine_state(
        &self,
        machine: &ignite_core::ids::MachineId,
        state: ignite_core::fleet::MachineState,
        actor: Option<&str>,
    ) -> Result<()> {
        use ignite_core::fleet::FleetUpdate;

        let mut client = self.clone();
        if let Some(actor) = actor {
            actor.clone_into(&mut client.actor);
        }
        let view = client.fleet_view()?;
        let name = view
            .machines
            .iter()
            .find(|host| host.id == *machine)
            .ok_or_else(|| Error::NotFound(format!("machine {machine} is not registered")))?
            .name
            .clone();
        let mut settings = view.settings;
        for attempt in 0..2 {
            if settings.machine(&name).state == state {
                return Ok(());
            }
            let version = settings.version;
            settings.machines.entry(name.clone()).or_default().state = state;
            let bytes = serde_json::to_vec(&FleetUpdate { version, settings })
                .map_err(|e| Error::Invalid(e.to_string()))?;
            let url = format!("{}/fleet", client.base);
            let reply = client.with_retries("/fleet", None, || {
                client
                    .authorized(client.agent.put(&url))
                    .header("Content-Type", "application/json")
                    .send(&bytes[..])
            })?;
            if attempt == 0 && reply.status == 409 {
                settings = decode("/fleet", &reply.body)?;
            } else {
                client.ok("/fleet", reply)?;
                return Ok(());
            }
        }
        unreachable!("the second request returns its result")
    }

    fn emergency(
        &self,
        change: &ignite_core::protocol::emergency::EmergencyChange,
    ) -> Result<Option<ignite_core::protocol::emergency::Emergency>> {
        let reply: ignite_core::protocol::emergency::EmergencyReply =
            self.post("/emergency", change)?;
        Ok(reply.emergency)
    }

    fn emergency_in_force(&self) -> Result<Option<ignite_core::protocol::emergency::Emergency>> {
        let reply: ignite_core::protocol::emergency::EmergencyReply =
            self.get("/emergency", &[])?;
        Ok(reply.emergency)
    }

    fn emergency_history(&self) -> Result<ignite_core::protocol::emergency::EmergencyHistory> {
        self.get("/emergency/history", &[])
    }

    fn landed_commits(&self, commits: &[Commit]) -> Result<Vec<LandedCommit>> {
        let request = LandingsRequest {
            commits: commits.to_vec(),
        };
        let reply: LandingsReply = self.post("/landings/lookup", &request)?;
        Ok(reply.commits)
    }

    fn listings(&self, keys: &[ListingKey]) -> Result<Vec<Option<String>>> {
        let found = self.listings_raw(keys)?;
        self.join_listing_parts(keys, found)
    }

    fn listing_presence(&self, keys: &[ListingKey]) -> Result<Vec<bool>> {
        let request = ListingLookup {
            keys: keys.to_vec(),
            presence_only: true,
        };
        let reply: ListingReply = self.post("/listings/lookup", &request)?;
        Ok(reply.listings.iter().map(Option::is_some).collect())
    }

    fn verdict(&self, key: &VerdictKey) -> Result<Option<Verdict>> {
        self.post("/verdicts/lookup", key)
    }

    fn store_verdict(&self, verdict: &Verdict) -> Result<()> {
        let _: serde_json::Value = self.post("/verdicts/store", verdict)?;
        Ok(())
    }

    fn store_listing(&self, listing: &StoredListing) -> Result<()> {
        self.store_listing_in_parts(listing, listing_parts::PART_BYTES)
    }

    fn tip_waiting(&self, waiting: &TipWaiting) -> Result<TipWaitingFiled> {
        self.post("/tips/waiting", waiting)
    }

    fn tip_costs(&self, request: &TipCostsRequest) -> Result<TipCosts> {
        self.read_tip_costs(request)
    }

    fn tip_round(&self, round: &TipRound) -> Result<TipRoundFiled> {
        self.post("/tips/rounds", round)
    }

    fn last_tip_round(&self) -> Result<Option<TipRound>> {
        let reply: LastTipRound = self.get("/tips/rounds/last", &[])?;
        Ok(reply.round)
    }

    fn rates(&self) -> Result<ignite_core::budget::ClassRates> {
        self.get("/rates", &[])
    }

    fn fleet_versions(&self) -> Result<ignite_core::protocol::fleet::FleetVersions> {
        self.get("/machines/versions", &[])
    }

    /// `GET /tickets/<id>` with its comments and history.
    fn ticket(&self, id: &TicketId) -> Result<TicketDetail> {
        let query = [("comments", "1".to_owned()), ("history", "1".to_owned())];
        self.get(&format!("/tickets/{id}"), &query)
    }

    fn tickets(&self, query: &TicketQuery) -> Result<Vec<Ticket>> {
        self.get("/tickets", &ticket_query::ticket_query(query))
    }

    fn batch(&self, request: &BatchRequest) -> Result<BatchReply> {
        self.post("/batch", request)
    }

    /// `GET /export`, whose body is JSON Lines: one whole ticket per line.
    fn export(&self, after: Option<&TicketId>, ids: &[TicketId]) -> Result<Vec<WholeTicket>> {
        let mut query: Vec<(&str, String)> = ids.iter().map(|id| ("id", id.to_string())).collect();
        if let Some(after) = after {
            query.push(("after", after.to_string()));
        }
        let url = format!("{}/export", self.base);
        let answer = self.with_retries("/export", Some(MAX_EXPORT_BYTES), || {
            let mut request = self.authorized(self.agent.get(&url));
            for (key, value) in &query {
                request = request.query(*key, value);
            }
            request.call()
        })?;
        let body = self.ok("/export", answer)?.body;
        body.split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| decode("/export", line))
            .collect()
    }

    fn import(&self, request: &ImportRequest) -> Result<ImportReply> {
        self.post("/import", request)
    }
}

#[cfg(test)]
#[path = "hubclient_tests.rs"]
pub(crate) mod tests;

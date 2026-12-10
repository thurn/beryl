//! In-memory fakes of every trait in [`crate::traits`], for tests.
//!
//! Each fake records the calls it receives and answers from what the test scripted, with a
//! plain default when nothing was. They hold their state behind mutexes, because the traits take
//! `&self` and must be `Send + Sync`.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::ids::{Commit, RecordId, Seq, TicketId};
use crate::protocol::cli::TranscriptAppend;
use crate::protocol::cli::TranscriptLine;
use crate::protocol::hub::{
    AuditReport, CachedResult, Claim, CulpritSearcher, ExplorationFind, FlakyReport,
    IncompleteReport, JusticiarCleared, JusticiarReport, Landed, LandedCommit, LandedReply,
    LandingRegression, ListingKey, MachineFree, MetricsImport, NewResult, OpenRegression, Pause,
    Record, RegressionFiled, RegressionReport, ReportFiled, Reservation, ResultKey, RevertFiled,
    Reverted, SessionTitle, StoredListing, TicketBrief, TipClaim, TipClaimReply, TipUnclaimed,
    TipUnclaimedReply, TipVerified, TipWaiting, TipWaitingFiled, Verdict,
};
use crate::protocol::tickets::{
    BatchReply, BatchRequest, Comment, FeedBatch, FeedChange, ImportReply, ImportRequest, Lease,
    LeaseBusy, LeaseOp, LeaseReply, Operation, OperationResult, Precondition, Ticket, TicketDetail,
    TicketQuery, WholeTicket,
};
use crate::time::Timestamp;
use crate::tipround::{
    TipCandidate, TipCandidateUpdate, TipCosts, TipCostsRequest, TipCoverage, TipCoverageUpdate,
    TipRound, TipRoundFiled,
};
use crate::traits::{Error, Hub, Result};

mod builds;
mod cli;
mod clock;
mod fleet;
mod git;
mod host;
mod launcher;
mod releases;
mod tips;
mod verdicts;
mod whole;
pub use builds::FakeBuilds;
pub use cli::{FakeCliApp, ScriptedLauncher, ScriptedTurn};
pub use clock::FakeClock;
pub use git::FakeGit;
pub use host::FakeHost;
pub use launcher::FakeLauncher;

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A hub held in memory. [`FakeHub::set_unreachable`] makes every call fail as a network outage
/// would.
#[derive(Debug, Default)]
pub struct FakeHub {
    unreachable: AtomicBool,
    records_down: AtomicBool,
    results: Mutex<HashMap<ResultKey, CachedResult>>,
    /// Every result sent to `store`, in order.
    stored: Mutex<Vec<NewResult>>,
    reservations: Mutex<VecDeque<Reservation>>,
    refused: Mutex<Vec<Reservation>>,
    briefs: Mutex<HashMap<TicketId, TicketBrief>>,
    claims: Mutex<Vec<Claim>>,
    landings: Mutex<Vec<Landed>>,
    leases: Mutex<HashMap<String, Lease>>,
    feed: Mutex<Vec<FeedChange>>,
    records: Mutex<Vec<Record>>,
    metrics: Mutex<Vec<MetricsImport>>,
    flaky: Mutex<Vec<FlakyReport>>,
    session_titles: Mutex<Vec<SessionTitle>>,
    transcript_lines: Mutex<Vec<TranscriptLine>>,
    transcript_sessions: Mutex<Vec<crate::protocol::cli::TranscriptSession>>,
    tip_claims: Mutex<Vec<TipClaim>>,
    /// Every tip claim asked, renewals included.
    tip_claim_asks: Mutex<Vec<TipClaim>>,
    tip_states: Mutex<Vec<TipVerified>>,
    regressions: Mutex<Vec<RegressionReport>>,
    /// The open regressions `open_regressions` answers; none set means the hub does not know the
    /// request (see `set_open_regressions`).
    open_regressions: Mutex<Option<Vec<OpenRegression>>>,
    tips_waiting: Mutex<Vec<TipWaiting>>,
    tickets: Mutex<BTreeMap<TicketId, TicketDetail>>,
    /// Whole tickets, for `export` and `import` (see `whole`).
    whole: Mutex<BTreeMap<TicketId, WholeTicket>>,
    /// The most tickets one export reply holds, as the real hub cuts a large page short; 0 for
    /// no cap beyond the page size.
    export_cap: Mutex<usize>,
    imports: Mutex<Vec<ImportRequest>>,
    batches: Mutex<Vec<BatchRequest>>,
    pauses: Mutex<Vec<Pause>>,
    /// The emergency, changed at [`Timestamp::EPOCH`] and ended by resuming every machine.
    emergency: Mutex<Option<crate::protocol::emergency::Emergency>>,
    asked: Mutex<Vec<MachineFree>>,
    audits: Mutex<Vec<AuditReport>>,
    finds: Mutex<Vec<ExplorationFind>>,
    justiciars: Mutex<Vec<JusticiarReport>>,
    justiciar_recoveries: Mutex<Vec<JusticiarCleared>>,
    incompletes: Mutex<Vec<IncompleteReport>>,
    listings: Mutex<HashMap<ListingKey, String>>,
    tips: tips::FakeTips,
    fleet: fleet::FakeFleet,
    verdicts: verdicts::FakeVerdicts,
    releases: releases::FakeReleases,
}

impl FakeHub {
    /// Stores a ticket for `ticket`, `tickets` and `batch` to read and change.
    pub fn insert_ticket(&self, detail: TicketDetail) {
        lock(&self.tickets).insert(detail.ticket.id.clone(), detail);
    }

    /// Every batch applied so far, in order.
    pub fn batches(&self) -> Vec<BatchRequest> {
        lock(&self.batches).clone()
    }

    /// Every pause or resume sent so far, in order.
    pub fn pauses(&self) -> Vec<Pause> {
        lock(&self.pauses).clone()
    }

    /// What each call to `next` said the machine had free, in order.
    pub fn asked(&self) -> Vec<MachineFree> {
        lock(&self.asked).clone()
    }

    /// Makes `records` alone fail, as a hub that refuses telemetry does.
    pub fn set_records_down(&self, down: bool) {
        self.records_down.store(down, Ordering::SeqCst);
    }

    pub fn set_unreachable(&self, unreachable: bool) {
        self.unreachable.store(unreachable, Ordering::SeqCst);
    }

    /// Reservations the daemon gave back before claiming.
    pub fn refused_reservations(&self) -> Vec<Reservation> {
        lock(&self.refused).clone()
    }

    /// Queues a reservation for the next call to `next`.
    pub fn queue_reservation(&self, reservation: Reservation) {
        lock(&self.reservations).push_back(reservation);
    }

    /// The brief that a claim of this ticket returns.
    pub fn set_brief(&self, brief: TicketBrief) {
        lock(&self.briefs).insert(brief.ticket.id.clone(), brief);
    }

    /// Appends a change to the feed, numbered after the last one.
    pub fn push_change(&self, kind: &str, ticket: Option<TicketId>) -> Seq {
        let mut feed = lock(&self.feed);
        let seq = Seq(feed.last().map_or(0, |c| c.seq.0) + 1);
        feed.push(FeedChange {
            seq,
            kind: kind.to_owned(),
            ticket,
            name: None,
        });
        seq
    }

    pub fn claims(&self) -> Vec<Claim> {
        lock(&self.claims).clone()
    }

    pub fn landings(&self) -> Vec<Landed> {
        lock(&self.landings).clone()
    }

    /// Every result the daemon sent to be stored, in order.
    pub fn stored_results(&self) -> Vec<NewResult> {
        lock(&self.stored).clone()
    }

    pub fn stored_records(&self) -> Vec<Record> {
        lock(&self.records).clone()
    }

    /// Every efficiency import sent so far, in order.
    pub fn metrics_imports(&self) -> Vec<MetricsImport> {
        lock(&self.metrics).clone()
    }

    pub fn flaky_reports(&self) -> Vec<FlakyReport> {
        lock(&self.flaky).clone()
    }

    /// Every transcript line the hub holds, in the order they were first sent. A line sent again
    /// (the same session, turn and index) is held once, as the real hub holds it.
    pub fn transcript_lines(&self) -> Vec<TranscriptLine> {
        lock(&self.transcript_lines).clone()
    }

    /// Every session's model and effort reported with transcript lines so far, in order.
    pub fn transcript_sessions(&self) -> Vec<crate::protocol::cli::TranscriptSession> {
        lock(&self.transcript_sessions).clone()
    }

    /// Every session title reported so far, in order.
    pub fn session_titles(&self) -> Vec<SessionTitle> {
        lock(&self.session_titles).clone()
    }

    /// Every tip claim granted so far, in order. A batch is granted to the first machine that
    /// claims it, and again to that machine; claims never expire here. A sole claim is refused
    /// while another machine, and not the asking one, holds any batch of the family at the
    /// commit.
    pub fn tip_claims(&self) -> Vec<TipClaim> {
        lock(&self.tip_claims).clone()
    }

    /// Every tip claim asked so far, in order, renewals of a claim already held included.
    pub fn tip_claim_asks(&self) -> Vec<TipClaim> {
        lock(&self.tip_claim_asks).clone()
    }

    /// Every tip state reported so far, in order.
    pub fn tip_states(&self) -> Vec<TipVerified> {
        lock(&self.tip_states).clone()
    }

    /// Sets what `open_regressions` answers.
    pub fn set_open_regressions(&self, open: Vec<OpenRegression>) {
        *lock(&self.open_regressions) = Some(open);
    }

    /// Every regression reported so far, in order.
    pub fn regressions(&self) -> Vec<RegressionReport> {
        lock(&self.regressions).clone()
    }

    /// Every waiting tip reported so far, in order.
    pub fn tips_waiting(&self) -> Vec<TipWaiting> {
        lock(&self.tips_waiting).clone()
    }

    pub fn audit_reports(&self) -> Vec<AuditReport> {
        lock(&self.audits).clone()
    }

    /// Every incomplete-check report sent so far, in order.
    pub fn incomplete_reports(&self) -> Vec<IncompleteReport> {
        lock(&self.incompletes).clone()
    }

    pub fn exploration_finds(&self) -> Vec<ExplorationFind> {
        lock(&self.finds).clone()
    }

    pub fn justiciar_reports(&self) -> Vec<JusticiarReport> {
        lock(&self.justiciars).clone()
    }

    pub fn justiciar_recoveries(&self) -> Vec<JusticiarCleared> {
        lock(&self.justiciar_recoveries).clone()
    }

    /// The keys of every listing stored so far.
    pub fn listing_keys(&self) -> Vec<ListingKey> {
        lock(&self.listings).keys().cloned().collect()
    }

    /// The ticket a report filed: one per report, numbered in the order they arrived.
    fn filed(number: usize) -> ReportFiled {
        ReportFiled {
            ticket: TicketId::new(format!("T.{number}")).unwrap_or_else(|_| unreachable!()),
        }
    }

    fn reachable(&self) -> Result<()> {
        if self.unreachable.load(Ordering::SeqCst) {
            Err(Error::Unreachable("fake hub is down".to_owned()))
        } else {
            Ok(())
        }
    }
}

impl Hub for FakeHub {
    fn lookup(&self, keys: &[ResultKey]) -> Result<Vec<Option<CachedResult>>> {
        self.reachable()?;
        let results = lock(&self.results);
        Ok(keys.iter().map(|key| results.get(key).cloned()).collect())
    }

    fn store(&self, new: &[NewResult]) -> Result<()> {
        self.reachable()?;
        lock(&self.stored).extend_from_slice(new);
        let mut results = lock(&self.results);
        for result in new {
            let cached = CachedResult {
                key: result.key.clone(),
                outcome: result.outcome,
                machine: result.machine.clone(),
                record: result.record,
                at: Timestamp::EPOCH,
                output: result.output.clone(),
            };
            results.insert(result.key.clone(), cached);
        }
        Ok(())
    }

    fn listings(&self, keys: &[ListingKey]) -> Result<Vec<Option<String>>> {
        self.reachable()?;
        let listings = lock(&self.listings);
        Ok(keys.iter().map(|key| listings.get(key).cloned()).collect())
    }

    fn tip_costs(&self, request: &TipCostsRequest) -> Result<TipCosts> {
        self.fake_tip_costs(request)
    }

    fn tip_round(&self, round: &TipRound) -> Result<TipRoundFiled> {
        self.fake_tip_round(round)
    }

    fn last_tip_round(&self) -> Result<Option<TipRound>> {
        self.fake_last_tip_round()
    }

    fn fleet_versions(&self) -> Result<crate::protocol::fleet::FleetVersions> {
        self.fake_fleet_versions()
    }

    fn verdict(&self, key: &crate::protocol::hub::VerdictKey) -> Result<Option<Verdict>> {
        self.fake_verdict(key)
    }

    fn store_verdict(&self, verdict: &Verdict) -> Result<()> {
        self.fake_store_verdict(verdict)
    }

    fn reverted(&self, reverted: &Reverted) -> Result<RevertFiled> {
        self.fake_reverted(reverted)
    }

    fn pending_releases(
        &self,
        ask: &crate::protocol::hub::release_queue::PendingReleasesAsk,
    ) -> Result<crate::protocol::hub::release_queue::PendingReleases> {
        self.fake_pending_releases(ask)
    }

    fn release_settled(
        &self,
        settled: &crate::protocol::hub::release_queue::ReleaseSettled,
    ) -> Result<()> {
        self.fake_release_settled(settled)
    }

    fn store_listing(&self, listing: &StoredListing) -> Result<()> {
        self.reachable()?;
        let mut listings = lock(&self.listings);
        listings.insert(listing.key.clone(), listing.listing.clone());
        Ok(())
    }

    fn next(&self, free: &MachineFree) -> Result<Option<Reservation>> {
        self.reachable()?;
        lock(&self.asked).push(free.clone());
        Ok(lock(&self.reservations).pop_front())
    }

    fn refuse_reservation(&self, reservation: &Reservation) -> Result<()> {
        self.reachable()?;
        lock(&self.refused).push(reservation.clone());
        Ok(())
    }

    fn claim(&self, claim: &Claim) -> Result<TicketBrief> {
        self.reachable()?;
        let brief = lock(&self.briefs)
            .get(&claim.ticket)
            .cloned()
            .ok_or_else(|| Error::NotFound(claim.ticket.to_string()))?;
        lock(&self.claims).push(claim.clone());
        Ok(brief)
    }

    fn landed(&self, landed: &Landed) -> Result<LandedReply> {
        self.reachable()?;
        lock(&self.landings).push(landed.clone());
        self.queue_release(landed);
        Ok(LandedReply { next: None })
    }

    /// Leases never expire here: an acquire succeeds when the lease is free or already the
    /// holder's, and a release by the holder frees it.
    fn lease(&self, name: &str, op: LeaseOp) -> Result<LeaseReply> {
        self.reachable()?;
        let mut leases = lock(&self.leases);
        let busy = |lease: &Lease| {
            LeaseReply::Busy(LeaseBusy {
                holder: Some(lease.holder.clone()),
                expires_at: Some(lease.expires_at),
                position: None,
                seq: None,
            })
        };
        match op {
            LeaseOp::Acquire {
                holder, payload, ..
            }
            | LeaseOp::Renew {
                holder, payload, ..
            } => {
                if let Some(lease) = leases.get(name)
                    && lease.holder != holder
                {
                    return Ok(busy(lease));
                }
                let lease = Lease {
                    name: name.to_owned(),
                    holder,
                    machine: String::new(),
                    expires_at: Timestamp::EPOCH,
                    payload: payload.unwrap_or_default(),
                    waiters: Vec::new(),
                };
                leases.insert(name.to_owned(), lease.clone());
                Ok(LeaseReply::Held(lease))
            }
            LeaseOp::Release { holder, .. } => match leases.get(name) {
                Some(lease) if lease.holder == holder => Ok(LeaseReply::Held(
                    leases.remove(name).unwrap_or_else(|| unreachable!()),
                )),
                Some(lease) => Ok(busy(lease)),
                None => Err(Error::NotFound(name.to_owned())),
            },
        }
    }

    fn feed(&self, since: Seq, _wait_s: u32) -> Result<FeedBatch> {
        self.reachable()?;
        let feed = lock(&self.feed);
        Ok(FeedBatch {
            seq: feed.last().map_or(Seq(0), |c| c.seq),
            changes: feed.iter().filter(|c| c.seq > since).cloned().collect(),
        })
    }

    fn records(&self, batch: &[Record]) -> Result<()> {
        self.reachable()?;
        if self.records_down.load(Ordering::SeqCst) {
            return Err(Error::Unreachable("records are refused".to_owned()));
        }
        lock(&self.records).extend_from_slice(batch);
        Ok(())
    }

    /// Numbers each record by its place among every record sent, from 1.
    fn numbered_records(&self, batch: &[Record]) -> Result<Vec<RecordId>> {
        let first = lock(&self.records).len() as u64 + 1;
        self.records(batch)?;
        Ok((first..).take(batch.len()).map(RecordId).collect())
    }

    fn metrics(&self, import: &MetricsImport) -> Result<()> {
        self.reachable()?;
        lock(&self.metrics).push(import.clone());
        Ok(())
    }

    fn flaky(&self, report: &FlakyReport) -> Result<()> {
        self.reachable()?;
        lock(&self.flaky).push(report.clone());
        Ok(())
    }

    fn transcripts(&self, append: &TranscriptAppend) -> Result<()> {
        self.reachable()?;
        let mut held = lock(&self.transcript_lines);
        for line in &append.lines {
            let known = held
                .iter()
                .any(|h| h.session == line.session && h.turn == line.turn && h.index == line.index);
            if !known {
                held.push(line.clone());
            }
        }
        lock(&self.transcript_sessions).extend(append.sessions.iter().cloned());
        Ok(())
    }

    /// Answers as the hub does: a session with lines names itself, otherwise a ticket names the
    /// last session with lines on it. A line's `seq` is its place in the order sent, from 1.
    fn transcript_page(
        &self,
        target: &str,
        after: i64,
    ) -> Result<Option<crate::protocol::cli::TranscriptPage>> {
        self.reachable()?;
        let held = lock(&self.transcript_lines);
        let session = held
            .iter()
            .find(|line| line.session.as_str() == target)
            .or_else(|| {
                held.iter()
                    .rev()
                    .find(|line| line.ticket.as_ref().is_some_and(|t| t.as_str() == target))
            })
            .map(|line| line.session.clone());
        let Some(session) = session else {
            return Ok(None);
        };
        let lines = held
            .iter()
            .enumerate()
            .filter(|(index, line)| line.session == session && *index as i64 + 1 > after)
            .map(|(index, line)| crate::protocol::cli::StoredTranscriptLine {
                seq: index as i64 + 1,
                machine: crate::ids::MachineId::new("fake-machine").expect("a valid machine ID"),
                line: line.clone(),
            })
            .collect();
        Ok(Some(crate::protocol::cli::TranscriptPage {
            session,
            lines,
        }))
    }

    fn session_title(&self, title: &SessionTitle) -> Result<()> {
        self.reachable()?;
        lock(&self.session_titles).push(title.clone());
        Ok(())
    }

    fn tip_claim(&self, claim: &TipClaim) -> Result<TipClaimReply> {
        self.reachable()?;
        lock(&self.tip_claim_asks).push(claim.clone());
        let mut claims = lock(&self.tip_claims);
        let on_family = |c: &&TipClaim| c.commit == claim.commit && c.family == claim.family;
        if claim.sole
            && !claims
                .iter()
                .filter(on_family)
                .any(|c| c.machine == claim.machine)
            && let Some(other) = claims.iter().find(on_family)
        {
            return Ok(TipClaimReply {
                granted: false,
                expires_at: None,
                builder: Some(other.machine.clone()),
            });
        }
        let holder = claims.iter().find(|c| {
            c.commit == claim.commit && c.family == claim.family && c.batch == claim.batch
        });
        let granted = holder.is_none_or(|c| c.machine == claim.machine);
        if granted && holder.is_none() {
            claims.push(claim.clone());
        }
        Ok(TipClaimReply {
            granted,
            expires_at: None,
            builder: None,
        })
    }

    fn tip_unclaimed(&self, ask: &TipUnclaimed) -> Result<TipUnclaimedReply> {
        self.fake_tip_unclaimed(ask)
    }

    fn tip_candidate(&self) -> Result<Option<TipCandidate>> {
        self.fake_tip_candidate()
    }

    fn update_tip_candidate(&self, update: &TipCandidateUpdate) -> Result<bool> {
        self.fake_update_tip_candidate(update)
    }

    fn tip_budget(
        &self,
        commit: &Commit,
        platform: crate::config::Os,
    ) -> Result<Option<crate::tipround::TipBudgetPlan>> {
        self.fake_tip_budget(commit, platform)
    }

    fn put_tip_budget(&self, plan: &crate::tipround::TipBudgetPlan) -> Result<bool> {
        self.fake_put_tip_budget(plan)
    }

    fn tip_selection(&self, commit: &Commit) -> Result<Option<crate::tipround::TipSelection>> {
        self.fake_tip_selection(commit)
    }

    fn update_tip_selection(
        &self,
        update: &crate::tipround::TipSelectionUpdate,
    ) -> Result<Option<bool>> {
        self.fake_update_tip_selection(update)
    }

    fn tip_coverage(&self) -> Result<TipCoverage> {
        self.fake_tip_coverage()
    }

    fn update_tip_coverage(&self, update: &TipCoverageUpdate) -> Result<bool> {
        self.fake_update_tip_coverage(update)
    }

    fn tip_verified(&self, verified: &TipVerified) -> Result<()> {
        self.reachable()?;
        lock(&self.tip_states).push(verified.clone());
        Ok(())
    }

    fn regression(&self, report: &RegressionReport) -> Result<RegressionFiled> {
        self.reachable()?;
        let mut regressions = lock(&self.regressions);
        regressions.push(report.clone());
        let ticket = TicketId::new(format!("tk.{}", regressions.len()))
            .map_err(|e| Error::Invalid(e.to_string()))?;
        Ok(RegressionFiled { ticket })
    }

    fn culprit_searcher(&self, _: &crate::ids::CheckName) -> Result<Option<CulpritSearcher>> {
        self.fake_culprit_searcher()
    }
    fn handoff_regression(&self, failure: &LandingRegression) -> Result<RegressionFiled> {
        self.fake_handoff_regression(failure)
    }

    fn regression_repairs(
        &self,
        failures: &crate::protocol::hub::TipCheckFailures,
    ) -> Result<Vec<crate::protocol::hub::RegressionRepair>> {
        self.fake_regression_repairs(failures)
    }

    fn open_regressions(&self) -> Result<Vec<OpenRegression>> {
        self.reachable()?;
        lock(&self.open_regressions)
            .clone()
            .ok_or_else(|| Error::Invalid("open regressions are not supported".to_owned()))
    }

    fn ticket(&self, id: &TicketId) -> Result<TicketDetail> {
        self.reachable()?;
        lock(&self.tickets)
            .get(id)
            .cloned()
            .ok_or_else(|| Error::NotFound(id.to_string()))
    }

    /// Filters by status and assignee only.
    fn tickets(&self, query: &TicketQuery) -> Result<Vec<Ticket>> {
        self.reachable()?;
        Ok(lock(&self.tickets)
            .values()
            .map(|detail| &detail.ticket)
            .filter(|t| query.status.is_none_or(|status| t.status == status))
            .filter(|t| query.assignee.is_none() || t.assignee == query.assignee)
            .filter(|t| {
                query.label_any.is_empty() || query.label_any.iter().any(|l| t.labels.contains(l))
            })
            .cloned()
            .collect())
    }

    /// Checks `version` preconditions and applies comments and metadata updates; any other
    /// operation or precondition is refused as invalid. Each changed ticket gets a new version
    /// and a feed change.
    fn batch(&self, request: &BatchRequest) -> Result<BatchReply> {
        self.reachable()?;
        let mut tickets = lock(&self.tickets);
        let mut changed = tickets.clone();
        for precondition in &request.preconditions {
            let Precondition::Version { id, version } = precondition else {
                return Err(Error::Invalid("fake hub checks only versions".to_owned()));
            };
            let current = changed
                .get(id)
                .ok_or_else(|| Error::NotFound(id.to_string()))?;
            if current.ticket.version != *version {
                return Err(Error::Conflict(format!("{id} has changed")));
            }
        }
        let mut results = Vec::new();
        for operation in &request.ops {
            let (Operation::Comment { id, .. } | Operation::Update { id, .. }) = operation else {
                return Err(Error::Invalid(
                    "fake hub applies only comments and updates".to_owned(),
                ));
            };
            let id = TicketId::new(id.clone()).map_err(|e| Error::Invalid(e.to_string()))?;
            let detail = changed
                .get_mut(&id)
                .ok_or_else(|| Error::NotFound(id.to_string()))?;
            match operation {
                Operation::Comment { text, .. } => {
                    let comments = detail.comments.get_or_insert_with(Vec::new);
                    let n = comments.iter().map(|c| c.n).max().unwrap_or(0) + 1;
                    comments.push(Comment {
                        ticket: id.clone(),
                        n,
                        author: "fake".to_owned(),
                        at: Timestamp::EPOCH,
                        text: text.clone(),
                        legacy_id: None,
                    });
                }
                Operation::Update { set_meta, .. } => {
                    detail.ticket.metadata.extend(set_meta.clone());
                }
                _ => unreachable!("refused above"),
            }
            results.push(OperationResult {
                id,
                closed: Vec::new(),
                filed: Vec::new(),
                ready: None,
            });
        }
        let mut seq = Seq(0);
        for result in &results {
            seq = self.push_change("ticket", Some(result.id.clone()));
            if let Some(detail) = changed.get_mut(&result.id) {
                detail.ticket.version = seq;
            }
        }
        *tickets = changed;
        lock(&self.batches).push(request.clone());
        Ok(BatchReply { seq, results })
    }

    fn export(&self, after: Option<&TicketId>, ids: &[TicketId]) -> Result<Vec<WholeTicket>> {
        self.export_whole(after, ids)
    }

    fn import(&self, request: &ImportRequest) -> Result<ImportReply> {
        self.import_whole(request)
    }

    fn set_fleet_machine_state(
        &self,
        machine: &crate::ids::MachineId,
        state: crate::fleet::MachineState,
        actor: Option<&str>,
    ) -> Result<()> {
        self.fake_set_machine_state(machine, state, actor)
    }

    fn shed(&self, order: &crate::protocol::hub::shed::ShedOrder) -> Result<()> {
        self.fake_shed(order)
    }

    fn shed_done(&self, done: &crate::protocol::hub::shed::ShedDone) -> Result<()> {
        self.fake_shed_done(done)
    }

    fn stop(&self, order: &crate::protocol::hub::stop::StopOrder) -> Result<()> {
        self.fake_stop(order)
    }

    fn recover_release(&self, release: &crate::protocol::hub::Release) -> Result<()> {
        self.fake_recover_release(release)
    }

    fn pause(&self, pause: &Pause) -> Result<()> {
        self.reachable()?;
        lock(&self.pauses).push(pause.clone());
        Ok(())
    }

    fn emergency(
        &self,
        change: &crate::protocol::emergency::EmergencyChange,
    ) -> Result<Option<crate::protocol::emergency::Emergency>> {
        self.reachable()?;
        let mut current = lock(&self.emergency);
        // A refused change leaves the emergency as it was.
        let next =
            crate::protocol::emergency::apply(current.clone(), change, Timestamp::EPOCH, false)
                .map_err(Error::Conflict)?;
        *current = next;
        Ok(current.clone())
    }

    fn emergency_in_force(&self) -> Result<Option<crate::protocol::emergency::Emergency>> {
        self.reachable()?;
        Ok(lock(&self.emergency).clone())
    }

    fn audit(&self, report: &AuditReport) -> Result<ReportFiled> {
        self.reachable()?;
        let mut audits = lock(&self.audits);
        audits.push(report.clone());
        Ok(Self::filed(audits.len()))
    }

    fn incomplete(&self, report: &IncompleteReport) -> Result<ReportFiled> {
        self.reachable()?;
        let mut reports = lock(&self.incompletes);
        reports.push(report.clone());
        Ok(Self::filed(reports.len()))
    }

    fn find(&self, find: &ExplorationFind) -> Result<ReportFiled> {
        self.reachable()?;
        let mut finds = lock(&self.finds);
        finds.push(find.clone());
        Ok(Self::filed(finds.len()))
    }

    fn justiciar(&self, report: &JusticiarReport) -> Result<ReportFiled> {
        self.reachable()?;
        let mut reports = lock(&self.justiciars);
        reports.push(report.clone());
        Ok(Self::filed(reports.len()))
    }

    fn justiciar_cleared(&self, report: &JusticiarCleared) -> Result<()> {
        self.reachable()?;
        lock(&self.justiciar_recoveries).push(report.clone());
        Ok(())
    }

    /// Answered from the landings recorded with [`Hub::landed`]; a later landing of the same
    /// commit wins.
    fn landed_commits(&self, commits: &[Commit]) -> Result<Vec<LandedCommit>> {
        self.reachable()?;
        let landings = lock(&self.landings);
        Ok(commits
            .iter()
            .filter_map(|commit| {
                landings
                    .iter()
                    .rev()
                    .find(|landed| landed.work.commits.contains(commit))
                    .map(|landed| LandedCommit {
                        commit: commit.clone(),
                        ticket: landed.ticket.clone(),
                        gated_base: landed.work.gated_base.clone(),
                    })
            })
            .collect())
    }

    fn tip_waiting(&self, waiting: &TipWaiting) -> Result<TipWaitingFiled> {
        self.reachable()?;
        let mut reports = lock(&self.tips_waiting);
        reports.push(waiting.clone());
        Ok(TipWaitingFiled {
            tickets: vec![Self::filed(reports.len()).ticket],
        })
    }
}

#[cfg(test)]
mod tests;

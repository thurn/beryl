//! The hub's routes beyond tickets, under `/<project>/api`.
//!
//! - Machines: `POST /machines/register`, `POST /machines/heartbeat`.
//! - Hand-offs: `POST /next`, `POST /claims`, `POST /landed`, `POST /release`.
//! - The result cache: `POST /results/lookup`, `POST /results/store`, `POST /flaky`,
//!   `GET /checks/stats?family=`.
//! - Tips: `POST /tips/claim`, `POST /tips/unclaimed`, `POST /tips/verified`,
//!   `POST /tips/waiting`, `POST /regressions`, `POST /landings/lookup`.
//! - Records: `POST /records`, `POST /metrics/import`.
//! - Listings: `POST /listings/lookup`, `POST /listings/store`.
//! - The release queue: `POST /releases/pending`, `POST /releases/settled`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::tickets::{LandedWork, Ticket};
use super::{Class, Outcome};
use crate::config::Os;
use crate::dispatch_pressure::DispatchPressure;
use crate::fleet::FleetNotice;
use crate::ids::{CheckName, Commit, MachineId, RecordId, SessionId, TicketId, TreeId};
use crate::time::Timestamp;

/// The largest request body the hub reads from a machine with a token, as the ticket service
/// allowed. The hub answers a larger one with 413 before reading it, so a client checks a body
/// against this before sending it.
pub const MAX_BODY_BYTES: u64 = 100 * 1024 * 1024;

/// History and cost pages must fit clients that use the default 10 MiB HTTP response limit.
pub const CHECK_PAGE_BYTES: usize = 8 * 1024 * 1024;

/// `POST /machines/register`, sent once by `ignite install`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineRegister {
    /// The ID the daemon created and stored for this machine.
    pub machine: MachineId,
    /// The hostname, which names the machine's table in `ignite.toml`.
    pub name: String,
    pub os: Os,
    pub cores: u32,
    pub memory_mb: u64,
    /// The check families the machine can run; empty means every family.
    pub families: Vec<String>,
    /// The Ignite commit the daemon runs.
    pub version: String,
}

/// The reply to a registration: the write token the machine stores.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineRegistered {
    pub machine: MachineId,
    pub token: String,
}

/// The role reported in a machine's heartbeat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkerRole {
    /// Accept older heartbeats that still report the retired desktop role.
    #[serde(other)]
    Worker,
}

/// One pool member, as its machine reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkerState {
    pub session: SessionId,
    /// `claude` or `codex`.
    pub app: String,
    pub role: WorkerRole,
    /// `idle`, `reserved`, `working`, `stalled` or `down`.
    pub state: String,
    pub ticket: Option<TicketId>,
    /// The files the worker's last ticket touched.
    #[serde(default)]
    pub files: Vec<String>,
    /// The `ignite` command the session is running or last ran: the verb and its first
    /// argument, such as `wait L-5521`.
    #[serde(default)]
    pub command: Option<String>,
    /// When that command started, or when it ended if it is no longer running.
    #[serde(default)]
    pub command_since: Option<Timestamp>,
    /// Whether that command is still running.
    #[serde(default)]
    pub command_running: bool,
}

/// `POST /session-titles`: the title a Claude desktop session on `machine` shows, which the
/// dashboard uses to name the session instead of its id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionTitle {
    pub machine: MachineId,
    pub session: SessionId,
    pub title: String,
}

pub use super::machine_state::Heartbeat;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeartbeatReply {
    /// The Ignite commit the hub runs; a daemon on another version updates before asking for
    /// work.
    pub hub_version: String,
    /// The emergency in force, which the daemon enforces until a reply leaves it out (see
    /// [`super::emergency`]). A hub that predates it sends none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emergency: Option<super::emergency::Emergency>,
    /// A full emergency or `ignite pool pause --all` pauses hand-offs on every machine.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused_everywhere: bool,
    /// `ignite pool pause --all --except-holding-master` pauses every hand-off on every machine
    /// except of the tickets that hold `master` back. False while `paused_everywhere` is true.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused_except_master: bool,
    /// Fleet settings and provider holds for this machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fleet: Option<FleetNotice>,
    /// Released tickets this machine's workers still hold trees for ([`super::returning`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reconciled: Vec<super::returning::Reconciled>,
    /// The build tickets this machine holds and its limit, in a reply to a beat with a sample.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_tickets: Option<shed::BuildHoldings>,
    /// An `ignite pool shed --machine` order for this machine, delivered once ([`shed`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shed: Option<shed::ShedOrder>,
    /// `ignite pool stop` orders for workers on this machine, each delivered once ([`stop`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stops: Vec<stop::StopOrder>,
    /// Dashboard actions for this machine to run, each delivered once ([`crate::actions`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<crate::actions::ActionOrder>,
}

/// An idle pool member that could take a ticket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IdleWorker {
    pub session: SessionId,
    pub app: String,
    /// The model tiers the worker's app can run, such as `opus` or `sonnet`.
    pub models: Vec<String>,
    /// The IDs behind these tiers, so the hub can match a family-specific plan window.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_ids: BTreeMap<String, String>,
    /// The model ID an untiered ticket will run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
}

/// `POST /next`: what a machine has free.
// Each flag is a separate field of the request, which older daemons leave out.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MachineFree {
    pub machine: MachineId,
    pub os: Os,
    /// Workers offered by an older daemon. A daemon sending room can omit this list.
    #[serde(default)]
    pub idle_workers: Vec<IdleWorker>,
    pub free_ticket_trees: u32,
    /// The cores the machine's scheduler has free at this moment. Dispatch tests a ticket's
    /// expected cores against it only when `admit_cores` is missing.
    pub free_cores: f64,
    /// The cores the machine admits tickets against: all the cores its scheduler hands out. The
    /// hub tests a ticket's expected cores against this less the expected cores of the tickets
    /// in progress on the machine or reserved for it ([`crate::dispatch::room`]), not against
    /// `free_cores`, because a landing that fills the scheduler for a minute says nothing about
    /// room for a ticket whose worker will spend its first minutes reading and editing. A
    /// daemon that predates it sends none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admit_cores: Option<f64>,
    /// The machine's current disk and build-queue pressure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure: Option<DispatchPressure>,
    /// The families the machine can run; empty means every family.
    pub families: Vec<String>,
    /// The machine's registered name, which a `needs:<name>` label asks for. The hub fills it
    /// from the machine's registration.
    #[serde(default)]
    pub name: Option<String>,
    /// Offer only justiciar tickets. A daemon asks this way for its last idle worker while its
    /// pool has more than one, so a pool whose other workers all hold stuck tickets still has
    /// a worker for the justiciar ticket that would free them.
    #[serde(default)]
    pub justiciar_only: bool,
    /// Offer only a ticket that holds `master` back (a justiciar or regression ticket). A
    /// checks-only machine gets none while it already holds one. A daemon asks this way while its own pool is
    /// paused (`ignite pool pause`): a pause stops new feature work, but `master` must not stay
    /// stuck behind it.
    #[serde(default)]
    pub master_only: bool,
    /// Answer `{"nothing": "<reason>"}` instead of `null` when no ticket fits, so the daemon can
    /// show in `ignite status` why its idle workers are idle ([`NextReply`]). A daemon that
    /// predates it sends none and gets `null`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub explain: bool,
    /// How many more workers can start and which providers can run them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<Room>,
    /// The capabilities the machine offers (`[capabilities]` in `ignite.toml`), which every
    /// need of a ticket must be among. The hub fills it from the configuration it published;
    /// `None` offers every capability, as when no `[capabilities]` table is published.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offers: Option<Vec<String>>,
    /// Ask on behalf of the cloud pseudo-machine (`[pool.cloud]`) instead of the asking
    /// machine. Only the machine `[pool.cloud] launcher` names may ask this way; the hub then
    /// answers as for the machine `cloud`, under the fleet's cloud policy.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cloud: bool,
    /// For the cloud pseudo-machine, `[pool.cloud] refuse_paths`: path patterns, as in a family's
    /// `inputs`, such that a ticket naming a matching file is not offered. The hub fills it; a
    /// daemon sends none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub refuse_paths: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    pub start: u32,
    pub providers: Vec<ProviderOffer>,
    /// Memory pressure also blocks tickets that would otherwise bypass `start`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub memory_pressed: bool,
}

/// A provider whose CLI has passed its probe on an asking machine.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderOffer {
    pub name: String,
    pub tiers: Vec<String>,
    /// Model IDs make family-specific holds work even when a tier has a different name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_ids: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
}

/// The hub's answer to `POST /next`: a reservation, or nothing with the reason when the request
/// set `explain` and the hub knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextReply {
    Reserved(Reservation),
    Nothing(Option<String>),
}

/// `POST /next`'s body on the wire: a reservation, `{"nothing": "<reason>"}`, or `null`.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum NextWire {
    Reserved(Reservation),
    Nothing { nothing: String },
}

impl Serialize for NextReply {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Reserved(r) => r.serialize(serializer),
            Self::Nothing(None) => serializer.serialize_none(),
            Self::Nothing(Some(reason)) => NextWire::Nothing {
                nothing: reason.clone(),
            }
            .serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for NextReply {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Option::<NextWire>::deserialize(deserializer)? {
            Some(NextWire::Reserved(r)) => Self::Reserved(r),
            Some(NextWire::Nothing { nothing }) => Self::Nothing(Some(nothing)),
            None => Self::Nothing(None),
        })
    }
}

/// A ticket reserved for one machine and session until `expires_at`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reservation {
    pub ticket: TicketId,
    pub machine: MachineId,
    /// The worker session for a lane continuation or older daemon, or a reservation-specific
    /// identifier when a daemon offers room and has yet to create its worker.
    pub session: SessionId,
    pub expires_at: Timestamp,
    /// The one-time code that the hand-off's `ignite start --reservation <code>` must send to
    /// claim the ticket, so that a hand-off arriving after the ticket went elsewhere claims
    /// nothing.
    pub code: String,
    /// The provider the hub chose, if the daemon asked with worker room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// The hub admitted this ticket as a master blocker. It may start at zero ordinary room.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub master_blocker: bool,
}

/// `POST /claims`: `ignite start` turning a reservation (or nothing) into a claim.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Claim {
    pub ticket: TicketId,
    pub machine: MachineId,
    pub session: SessionId,
    pub tree: TreeId,
    /// The reservation's code. A reserved ticket is claimed only with it, by any session of the
    /// machine it was reserved for; a claim with a code but no live reservation is refused.
    #[serde(default)]
    pub code: Option<String>,
}

/// What a dependency left behind, printed by `ignite start`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyNote {
    pub ticket: TicketId,
    pub title: String,
    pub landed: Option<LandedWork>,
    pub close_reason: Option<String>,
}

/// The reply to a claim.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TicketBrief {
    pub ticket: Ticket,
    pub needs: Vec<DependencyNote>,
    /// The branch on the remote where an earlier release saved the ticket's unfinished work.
    #[serde(default)]
    pub saved_branch: Option<String>,
    /// The ticket's image attachments, which `ignite start` lists with the command that fetches
    /// each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<crate::protocol::attachments::Attachment>,
    /// Selected verbatim sections of the parent epic, when the child names any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epic_design: Option<crate::protocol::tickets::EpicDesign>,
}

/// `POST /landed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Landed {
    pub ticket: TicketId,
    pub machine: MachineId,
    pub session: SessionId,
    pub work: LandedWork,
    /// `ignite land --fresh`: the session's context is already heavy, so the next ticket of
    /// its chain goes to a cleared session instead of continuing in this one.
    #[serde(default)]
    pub fresh: bool,
    /// The current admission budget for assigning a lane successor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressure: Option<DispatchPressure>,
    /// The daemon supports admission checks, but has no current reading. Finish the landing and
    /// let ordinary dispatch take its successor when capacity can be read again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub defer_successor: bool,
    /// Paths in `work.files` whose changes touched only test-only code (such as Rust
    /// `#[cfg(test)]` items), even though the path itself does not match `test_paths`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub test_only_files: Vec<String>,
    /// Paths in `work.files` that match `repository.harness_paths`: shared test-harness code,
    /// whose fix is neither a product fix nor a test-only fix.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub harness_files: Vec<String>,
    /// The landing ticket's own regression checks that the hub had switched off and that the
    /// landing's gate ran and passed. The hub switches each back on as the ticket closes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub switch_on: Vec<CheckName>,
    /// The landing ticket's own regression checks that the landing explicitly retired after a
    /// successful authoritative listing at the candidate confirmed their deletion.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retire: Vec<CheckName>,
    /// The landing ticket's own regression checks that failed in the landing's gate and at its
    /// base too, so the change did not break them and did not fix them. The hub releases the
    /// ticket instead of closing it, with a comment naming them, so that its fix lands while
    /// those checks wait for their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub still_failing: Vec<CheckName>,
    /// The landed commit, when it changed Ignite's source and every check of the release family
    /// passed on it, so it may move the release ref. The hub queues it until a fleet machine
    /// publishes it (see [`release_queue`]). `None` when the landing judged no release or the
    /// verdict failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<Commit>,
}

// `ResultCost` lives in a file of its own, with its tests, to keep this one short.
#[path = "hub_cost.rs"]
mod cost;
pub use cost::ResultCost;

// Releases and closes, and why a ticket was released, live in a file of their own, with their
// tests.
#[path = "hub_releases.rs"]
mod releases;
pub use releases::{
    ClaimRecovery, Close, LAST_HOLDER_KEY, LastHolder, Release, ReleaseCause, ReleaseHold,
};

#[path = "hub_shed.rs"]
pub mod shed;

#[path = "hub_stop.rs"]
pub mod stop;

#[path = "hub_landing_move.rs"]
pub mod landing_move;

#[path = "hub_release_queue.rs"]
pub mod release_queue;

// Verdicts and reverted landings live in a file of their own, with their tests.
#[path = "hub_verdicts.rs"]
mod verdicts;
pub use verdicts::{RevertFiled, Reverted, Verdict, VerdictKey, verdict_settings};

#[path = "hub_checks.rs"]
mod checks;
pub use checks::*;

/// `POST /tips/claim`: one batch of one family's checks at one tip.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipClaim {
    pub commit: Commit,
    pub family: String,
    pub batch: u32,
    pub machine: MachineId,
    /// Grant the batch only when no other machine holds an unexpired claim on any batch of the
    /// family at the commit. A tip round sets it on its first claim of a family whose unclaimed
    /// checks one machine can run within the tip budget, so a second machine of the platform
    /// does not build the family's products again for work the first will finish anyway. An
    /// older hub ignores it and grants as before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sole: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipClaimReply {
    pub granted: bool,
    pub expires_at: Option<Timestamp>,
    /// When a [`TipClaim::sole`] claim is refused because another machine already works on the
    /// family at the commit, that machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builder: Option<MachineId>,
}

/// A tip's verification state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TipState {
    Seen,
    Verifying,
    Verified,
    Failed,
}

/// `POST /tips/verified`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipVerified {
    pub commit: Commit,
    pub machine: MachineId,
    pub state: TipState,
    /// Exact results witnessed by this round for checks with an open regression. Older
    /// daemons sent only the tip's state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regression_passes: Option<Vec<ResultKey>>,
    /// Open regression checks positively confirmed absent by a successful authoritative listing
    /// at this tip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regression_absences: Option<Vec<CheckName>>,
    /// Present on a failed round from a daemon that records which checks failed at this tip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<TipFailure>,
    /// A round checked this earlier commit while this descendant still had a failure.
    /// The ancestor's verdict must preserve newer candidates and their evidence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_descendant: Option<Commit>,
}

/// `POST /tips/waiting`: a tip has waited an hour for checks that only a machine running
/// `platform` can run, or waits on families no such machine runs at all. The hub files one P1
/// ticket naming each such machine, or one naming the families.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TipWaiting {
    pub commit: Commit,
    /// The machine that is waiting.
    pub machine: MachineId,
    pub platform: Os,
    /// The checks the tip waits for. A missing family listing is named `<family>:listing`.
    pub checks: Vec<CheckName>,
    /// How long the tips since the last verified commit have waited on `platform`.
    pub waited_s: f64,
    /// The families of those checks that no `platform` machine declared in `ignite.toml` lists
    /// in its `families`, so the tip can never verify. Sent at once rather than after an hour.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unrunnable: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TipWaitingFiled {
    pub tickets: Vec<TicketId>,
}

/// `POST /landings/lookup`: which ticket landed each of these commits.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandingsRequest {
    pub commits: Vec<Commit>,
}

/// One commit and the ticket whose landing recorded it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandedCommit {
    pub commit: Commit,
    pub ticket: TicketId,
    /// The base the landing's gate passed on, when the landing pushed its change replayed onto
    /// a newer tip than that (see [`LandedWork::gated_base`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gated_base: Option<Commit>,
}

/// The requested commits that a ticket's landing recorded; a commit no landing recorded, such
/// as one pushed by hand, is left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandingsReply {
    pub commits: Vec<LandedCommit>,
}

/// `POST /regressions`: a check that passed at `last_good` fails from `first_bad`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegressionReport {
    pub check: CheckName,
    pub first_bad: Commit,
    pub last_good: Commit,
    /// The ticket whose landing introduced `first_bad`, when known.
    pub caused_by: Option<TicketId>,
    /// The last lines of the failure's output.
    pub output: String,
    /// When the culprit search ended with a range instead of one landing: the ticket of every
    /// landing in it.
    #[serde(default)]
    pub suspects: Vec<TicketId>,
    /// The operating system the check failed on, for a check that is not portable.
    #[serde(default)]
    pub platform: Option<Os>,
    /// How the culprit search ended; `None` from a daemon built before it said.
    #[serde(default)]
    pub search: Option<crate::tipround::CulpritSearch>,
    /// Who found the failure. A landing that finds it means tip verification missed it, and
    /// the hub records why.
    #[serde(default)]
    pub found_by: FoundBy,
    /// The tip where the gate observed the failure, which the search may narrow to an
    /// earlier first bad commit. Older reports used the first bad commit for both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_at: Option<Commit>,
}

/// Who found a regression.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FoundBy {
    /// A tip verification round, at the tip it verified.
    #[default]
    TipVerification,
    /// A landing's gate, at the `staging` tip the landing was rebased onto.
    Landing,
}

/// A check whose regression is open, with the open ticket that holds it. One ticket can hold
/// several checks, because the hub groups failing checks onto few tickets.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenRegression {
    pub check: CheckName,
    pub ticket: TicketId,
    /// The hub has switched the check off, so no gate or tip round runs it and its failure
    /// shows nowhere until someone switches it on. A hub too old to say answers `false`.
    #[serde(default)]
    pub off: bool,
}

/// `GET /regressions/open`: every check with an open regression and its ticket.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenRegressions {
    pub regressions: Vec<OpenRegression>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegressionFiled {
    pub ticket: TicketId,
}

#[path = "hub_landing_attribution.rs"]
mod landing_attribution;
pub use landing_attribution::{
    BaselineFailure, BaselineResolution, CulpritSearcher, LandingAttribution, LandingRegression,
    RegressionAttribution,
};

/// The record one command leaves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub machine: MachineId,
    pub ticket: Option<TicketId>,
    pub session: Option<SessionId>,
    pub tree: Option<TreeId>,
    /// The verb, such as `test`, or `build`, `tip` or `idle` for the daemon's own work.
    pub verb: String,
    pub class: Class,
    pub family: Option<String>,
    pub queued_s: f64,
    pub wall_s: f64,
    pub cpu_s: f64,
    pub instructions: Option<f64>,
    pub peak_mb: u64,
    pub outcome: Option<Outcome>,
    pub commit: Option<Commit>,
    /// The Ignite commit that produced the record.
    pub ignite: String,
    pub at: Timestamp,
    /// Output bytes recovered by a tree cleanup, measured in the same units as its ceiling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_freed: Option<u64>,
    /// Disk observations for a cloud check or landing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk: Option<DiskObservation>,
    /// Per-crate compile costs measured by the compiler wrapper.
    #[serde(default)]
    pub compile_units: Vec<CompileUnit>,
}

/// Disk admission inputs or the lowest free space observed during a verb.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DiskObservation {
    Wait {
        admissions: Vec<DiskAdmission>,
    },
    Refused {
        admission: DiskAdmission,
        /// Logical size of eligible configured outputs still on disk.
        reclaimable_bytes: Option<u64>,
        reclaimed_bytes: u64,
        reason: String,
    },
    /// A null minimum means none of the probes produced a reading.
    Progress {
        min_free_bytes: Option<u64>,
    },
}

/// The inputs when a build starts waiting for disk space or is refused.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskAdmission {
    pub at: Timestamp,
    pub product: String,
    pub free_bytes: u64,
    pub predicted_growth_bytes: u64,
    pub reserved_bytes: u64,
    /// Recent measured growth before the margin, or null when the estimate used the fallback.
    pub measured_growth_bytes: Option<u64>,
}

/// One compiler process's cost.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompileUnit {
    #[serde(rename = "crate")]
    pub crate_name: String,
    /// `build`, `test`, `check` or another Cargo mode.
    pub mode: String,
    pub instructions: Option<f64>,
    pub cpu_s: f64,
    pub rebuilt: bool,
    /// For a unit that was not rebuilt, whether its output directory held an output of the same
    /// crate and kind under another hash, so Cargo changed the unit's hash rather than compiling
    /// a crate new to the tree. Null for a test process, and from daemons that predate it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash_changed: Option<bool>,
}

/// `POST /records`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecordBatch {
    pub records: Vec<Record>,
}

/// `POST /metrics/import`: one machine's new efficiency rows, as the dashboard's ingest wrote
/// them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MetricsImport {
    pub machine: MachineId,
    pub source: String,
    pub rows: Vec<serde_json::Value>,
}

/// `POST /claims` from `ignite start "<summary>"`, for a session handed a task and no ticket:
/// the hub files a ticket titled with the summary and labelled `adhoc`, and claims it, in one
/// request. The reply is a [`TicketBrief`], as for a [`Claim`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdhocClaim {
    pub summary: String,
    pub machine: MachineId,
    pub session: SessionId,
    pub tree: TreeId,
}

/// The reply to `POST /landed`: the next ticket of the landed ticket's `lane:` chain, already
/// reserved for the same session. A retry returns that reservation while it can still be claimed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandedReply {
    pub next: Option<Reservation>,
}

/// `POST /incomplete`: one cause that left checks `incomplete` on a machine, such as a build
/// that failed or a command that ended without reporting them. The hub files one ticket per
/// cause, never one per check.
///
/// `check` is the first check the cause holds back, or a name for the cause itself such as
/// `<family>:build`. A report from an older daemon names one check and leaves `checks`,
/// `count` and `product` empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncompleteReport {
    pub check: CheckName,
    pub machine: MachineId,
    /// The machine's hostname, which the ticket names and its signature leaves out.
    pub host: String,
    /// The operating system, for a check that is not portable.
    #[serde(default)]
    pub platform: Option<Os>,
    pub attempts: u32,
    pub reason: IncompleteReason,
    pub commit: Commit,
    /// The last lines of the command's output.
    pub output: String,
    /// The first [`INCOMPLETE_LISTED`] of the checks this cause holds back, for the ticket.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<CheckName>,
    /// How many checks this cause holds back, when that is more than `check` alone.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub count: u32,
    /// The build product whose build failed or was refused, for [`IncompleteReason::BuildFailed`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product: Option<String>,
    /// Whether the tip being verified waits on some check this cause holds back, so that
    /// `master` cannot move until the cause is fixed. The hub files such a ticket released. An
    /// older daemon leaves it out, which reads as `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub holds_tip: bool,
}

/// How many checks an [`IncompleteReport`] names; `count` gives the whole number.
pub const INCOMPLETE_LISTED: usize = 20;

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// The words that end the refusal of a machine-relative check listed without a calibration
/// digest (`<check> has no calibration digest`). The listing command prints no digest when it
/// cannot measure the machine at that moment, such as when a benchmark guest is not running, so
/// the refusal is the machine's state and not a fault in the check's manifest entry: the daemon
/// reports it as [`IncompleteReason::Unreported`], and the hub reads an older daemon's
/// [`IncompleteReason::InvalidEntry`] report with these words the same way.
pub const NO_CALIBRATION_DIGEST: &str = " has no calibration digest";

/// Why a run left a check without a verdict. New values are appended, so that an older hub's
/// reading of the ones it knows is unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IncompleteReason {
    /// The command ended without reporting the check.
    Unreported,
    /// The command said it cannot run on this machine.
    CannotRun,
    /// The command ran past its hang limit and was ended.
    Hung,
    /// A build the checks need failed or was refused, so their command never ran.
    BuildFailed,
    /// The checks' manifest entry is invalid: their inputs cannot be resolved.
    InvalidEntry,
    /// The check's family listed cleanly at this commit without the check (for example, a check
    /// added by a later landing).
    NotListed,
}

/// `POST /audits`: a rerun of a cache hit that disagreed with the cached result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditReport {
    pub key: ResultKey,
    /// The cached result and the record of the run that produced it.
    pub cached: Outcome,
    pub cached_record: RecordId,
    pub cached_machine: MachineId,
    /// The rerun's result, record and machine.
    pub rerun: Outcome,
    pub rerun_record: RecordId,
    pub rerun_machine: MachineId,
    pub commit: Commit,
    /// The last lines of the rerun's output.
    pub output: String,
}

/// `POST /finds`: an exploration check that failed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExplorationFind {
    pub check: CheckName,
    pub machine: MachineId,
    /// The machine's hostname, which the signature leaves out.
    pub host: String,
    pub commit: Commit,
    /// The command that plays the check again.
    pub replay: String,
    /// The last lines of the failure's output.
    pub output: String,
}

/// The reply to `/incomplete`, `/audits` and `/finds`: the ticket that holds the report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportFiled {
    pub ticket: TicketId,
}

/// `POST /pause`: stops (or restarts) hand-offs to one machine, or to every machine when
/// `machine` is `None`. While a pause holds, `/next` answers nothing.
///
/// The pause of every machine is the operator's own flag. An emergency pauses hand-offs by
/// itself, so resuming every machine never ends an emergency (`ignite emergency end` does).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pause {
    pub machine: Option<MachineId>,
    pub paused: bool,
    /// The session that asks.
    #[serde(default)]
    pub session: Option<SessionId>,
    /// With `machine` `None` and `paused`: still hand off the tickets that hold `master` back
    /// (regressions and justiciar tickets), one at a time per machine.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub except_holding_master: bool,
}

/// `POST /commands/rejected`: a command line the `ignite` executable refused to parse, sent so
/// the hub can tell which verbs and flags agents look for and do not find. The machine is the
/// one whose token sent it; the hub adds the ticket the session holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RejectedCommand {
    /// The subcommands the parser recognized, then the word it rejected, such as
    /// `ticket dep list` or `ticket children --open`.
    pub verb: String,
    /// Every argument after the executable's name.
    pub args: Vec<String>,
    /// What the parser objected to: `unknown subcommand` or `unknown argument`.
    pub kind: String,
    /// The parser's suggestion, when it had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
}

/// `POST /justiciar`: an emergency that stops work and that no ordinary ticket will fix, such
/// as a crash of Ignite itself, a daemon loop that keeps failing, or a session that asked for
/// one. The hub files a P0 ticket labelled `justiciar`, which is offered before any other
/// ticket. A report whose subject matches an open justiciar ticket adds a comment instead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JusticiarReport {
    /// What the emergency is about, such as `crash:ignite-tip` or `loop:sender`. Reports with
    /// the same subject (and machine, when `on_machine` is set) share one ticket.
    pub subject: String,
    /// The ticket's title.
    pub title: String,
    /// The ticket's body, or the comment on the open ticket: what was seen and where.
    pub details: String,
    /// Names this sighting, such as a crash record's time, so a report sent twice adds nothing.
    pub evidence: String,
    pub machine: MachineId,
    /// The reporting machine's hostname.
    pub host: String,
    /// Whether only that machine can work the ticket, such as for a crash of its daemon. The
    /// ticket is then labelled `needs:<host>`.
    #[serde(default)]
    pub on_machine: bool,
    /// Whether only a person can end the emergency, such as by signing the machine's CLI in
    /// again. The hub then files a `needs:person` ticket in place of a justiciar ticket, with
    /// no machine pin, under the same signature, so the daemon's recovery still closes it.
    #[serde(default)]
    pub person: bool,
}

/// `POST /justiciar/cleared`: the authenticated daemon has evidence that its fault ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JusticiarCleared {
    /// The original report's subject, before the hub adds the reporting machine.
    pub subject: String,
    pub recovery: JusticiarRecovery,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JusticiarRecovery {
    /// A successful loop round. It can clear a sighting from a previous daemon process.
    LoopRound { finished_at: Timestamp },
    /// Recovery from a specific idle-job failure streak or rejected release.
    Sighting { evidence: String },
}

#[cfg(test)]
#[path = "hub_tests.rs"]
mod tests;

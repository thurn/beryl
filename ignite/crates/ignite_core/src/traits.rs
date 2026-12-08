//! The traits that keep Ignite's parts apart.
//!
//! Each part that needs the clock, a command runner, the builds, git or the hub takes one of
//! these traits, so it can be tested against the in-memory fakes in [`crate::fakes`] before the
//! real implementation exists.

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::ids::{CheckName, Commit, Oid, RecordId, Seq, SessionId, TicketId, TreeId};
use crate::protocol::Class;
use crate::protocol::Usage;
use crate::protocol::cli::{TranscriptAppend, TranscriptPage};
use crate::protocol::hub::{
    AuditReport, CachedResult, Claim, CompileUnit, ExplorationFind, FlakyReport, IncompleteReport,
    JusticiarCleared, JusticiarReport, Landed, LandedCommit, LandedReply, LandingAttribution,
    LandingRegression, ListingKey, MachineFree, MetricsImport, NewResult, OpenRegression, Pause,
    Record, RegressionAttribution, RegressionFiled, RegressionReport, ReportFiled, Reservation,
    ResultKey, SessionTitle, StoredListing, TicketBrief, TipCheckFailures, TipClaim, TipClaimReply,
    TipUnclaimed, TipUnclaimedReply, TipVerified, TipWaiting, TipWaitingFiled,
};
use crate::protocol::hub::{
    CandidateVerdict, CulpritSearcher, RevertFiled, Reverted, Verdict, VerdictKey,
};
use crate::protocol::tickets::{
    BatchReply, BatchRequest, FeedBatch, ImportReply, ImportRequest, LeaseOp, LeaseReply, Ticket,
    TicketDetail, TicketQuery, WholeTicket,
};
use crate::time::Timestamp;
use crate::tipround::{
    TipBudgetPlan, TipCandidate, TipCandidateUpdate, TipCosts, TipCostsRequest, TipCoverage,
    TipCoverageUpdate, TipRound, TipRoundFiled, TipSelection, TipSelectionUpdate,
};

/// Why an operation behind one of these traits failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The hub or the git remote cannot be reached.
    Unreachable(String),
    /// A rebase conflict, a lost claim or a failed precondition.
    Conflict(String),
    /// The named thing does not exist.
    NotFound(String),
    /// The request was malformed or the configuration is wrong.
    Invalid(String),
    /// A local file or process failed.
    Io(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Unreachable(m) => write!(f, "unreachable: {m}"),
            Error::Conflict(m) => write!(f, "conflict: {m}"),
            Error::NotFound(m) => write!(f, "not found: {m}"),
            Error::Invalid(m) => write!(f, "invalid: {m}"),
            Error::Io(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Error::Io(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub trait Clock: Send + Sync {
    fn now(&self) -> Timestamp;
}

/// One command for a supervisor to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    /// The program and its arguments.
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// Variables added to the daemon's environment.
    pub env: Vec<(String, String)>,
    pub class: Class,
    /// Cores wanted; the grant may be smaller.
    pub cores: u32,
    /// Shared resources held while it runs.
    pub resources: Vec<String>,
    /// The command rereads the file `IGNITE_CORES_FILE` names while it runs and starts more
    /// threads as its grant grows (`grows` on a family or product).
    pub grows: bool,
    pub tree: Option<TreeId>,
    pub ticket: Option<TicketId>,
    /// Seconds the command may run before its supervisor ends it with everything it started.
    /// Time spent waiting for cores does not count. `None` lets it run until it exits.
    pub hang_limit_s: Option<u64>,
    /// Cores set aside for this kind of command, outside the cores the scheduler shares among
    /// every other request; `None` for an ordinary request.
    pub reserve: Option<Reserve>,
}

/// Cores a machine sets aside for one kind of command, which the scheduler never grants to any
/// other request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reserve {
    /// The build checks of a tip round, which decide whether the green branch moves:
    /// `tip_build_cores` on the machine. Served from the reserve first, and ahead of every
    /// class for the rest of what they ask for.
    TipBuild,
    /// The other builds and checks a tip round runs before `master` moves. They take whatever
    /// of `tip_build_cores` no build check holds, and the rest of what they ask for in their
    /// own class.
    TipRound,
}

/// How a supervised command ended.
#[derive(Clone, Debug, PartialEq)]
pub struct RunResult {
    /// The exit code; `None` if a signal ended it.
    pub exit: Option<i32>,
    /// The file that holds its whole output.
    pub output: PathBuf,
    pub usage: Usage,
    /// It ran past its hang limit and its supervisor ended it.
    pub hung: bool,
}

pub trait Launcher: Send + Sync {
    /// Runs one command under a supervisor and waits for it.
    fn run(&self, spec: &CommandSpec) -> RunResult;

    /// [`Launcher::run`], reporting the live output file when the supervisor starts it.
    fn run_with_output(&self, spec: &CommandSpec, output: &dyn Fn(&Path)) -> RunResult {
        let _ = output;
        self.run(spec)
    }

    /// [`Launcher::run`], except that the command is ended once `cancelled` returns true, as
    /// when the client that asked for it has gone away. A launcher that cannot end a command
    /// runs it to the end.
    fn run_until(&self, spec: &CommandSpec, cancelled: &(dyn Fn() -> bool + Sync)) -> RunResult {
        let _ = cancelled;
        self.run(spec)
    }
}

/// How a request for a build product was answered.
#[derive(Clone, Debug, PartialEq)]
pub enum BuildResult {
    /// The tree already held the product in this state; nothing ran.
    Current,
    /// A build ran (or was joined) and succeeded. `units` are the compiler processes it ran,
    /// as the compiler wrapper recorded them.
    Built {
        usage: Usage,
        units: Vec<CompileUnit>,
    },
    /// The build failed; its output is in the file named.
    Failed { output: PathBuf, usage: Usage },
}

pub trait Builds: Send + Sync {
    /// Makes `product` current in `tree`, joining a build already running.
    fn ensure(&self, tree: &TreeId, product: &str, packages: &[String]) -> BuildResult;

    /// Admit an express build or report its end. Express commands run on reserved cores.
    fn express_build(
        &self,
        _tree: &Path,
        _output: &Path,
        _stage: crate::protocol::host::ExpressBuildStage,
    ) -> Result<()> {
        Ok(())
    }

    /// [`Builds::ensure`] for a command: the build runs in the command's class and is charged
    /// to its ticket and session, so that a landing's builds count as the landing's. An
    /// implementation that cannot tell builds apart ignores `who`.
    fn ensure_for(
        &self,
        tree: &TreeId,
        product: &str,
        packages: &[String],
        who: &BuildFor,
    ) -> BuildResult {
        let _ = who;
        self.ensure(tree, product, packages)
    }

    /// The packages a build of `product` for `packages` selects: `packages` themselves, or none,
    /// standing for the whole workspace, when building them alone would enable other features
    /// on shared dependencies than the whole workspace's build does, and [`Builds::ensure`]
    /// builds the whole workspace instead. A command that compiles what it needs before it
    /// runs, such as a cargo-nextest run, selects the same packages, so that it compiles nothing
    /// the build did not. An implementation that cannot tell selects `packages`.
    fn selected(&self, tree: &TreeId, product: &str, packages: &[String]) -> Vec<String> {
        let _ = (tree, product);
        packages.to_vec()
    }

    /// Whether `tree` has built `product` before, so that making it current is an incremental
    /// rebuild rather than a cold build. The landing gate builds no product a tree has never
    /// built for checks chosen by score. An implementation that cannot tell says it has.
    fn has_built(&self, tree: &TreeId, product: &str) -> bool {
        let _ = (tree, product);
        true
    }

    /// Forgets what `tree` holds, after its build directories were deleted, so the next
    /// request builds instead of answering that the product is current.
    fn forget(&self, tree: &TreeId) {
        let _ = tree;
    }

    /// The products `tree` holds, for any packages and inputs, whose output directories all lie
    /// in `dirs` (paths relative to the tree's root). A lease seeding its tree prefers the donor
    /// holding the most of them: a product the donor never built is built cold in the copy.
    /// An implementation that cannot tell holds none.
    fn held_in(&self, tree: &TreeId, dirs: &[String]) -> BTreeSet<String> {
        let _ = (tree, dirs);
        BTreeSet::new()
    }

    /// Records, after `from`'s directories `dirs` were copied into `to`, that `to` holds each
    /// product [`Builds::held_in`] names for `from`, at inputs no request matches: the copy's
    /// units are there, so [`Builds::has_built`] is true and `to` can be a donor in turn, but
    /// the next request still runs the build, which finds the copied units current.
    fn copy_held(&self, from: &TreeId, to: &TreeId, dirs: &[String]) {
        let _ = (from, to, dirs);
    }
}

/// The command a build is made for: its class, ticket and session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildFor {
    pub class: Class,
    pub ticket: Option<TicketId>,
    pub session: Option<SessionId>,
    /// Build again even when the last build of the same inputs failed and that failure is
    /// remembered, as `ignite check --rerun` and `ignite test --rerun` ask.
    pub retry_failure: bool,
    /// The reserve the build's command may draw on, as the command it is made for may.
    pub reserve: Option<Reserve>,
}

/// How a rebase ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Rebase {
    /// The branch now sits on `onto`; `landed_since` commits arrived since it was last based.
    Clean {
        onto: Commit,
        head: Commit,
        landed_since: u32,
    },
    /// The rebase stopped and was aborted; these files conflicted.
    Conflict { files: Vec<String> },
}

/// How [`Git::revert`] ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RevertOutcome {
    /// One new commit on top of the tip undoes the commits; no ref was moved.
    Clean { commit: Commit },
    /// Undoing the commits on top of the tip conflicted in these files.
    Conflict { files: Vec<String> },
}

/// The lines a run of commits added and removed, as [`Git::line_changes`] reads them. Each line
/// is the text without its leading `+` or `-`; the files they belong to are not kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineChanges {
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

/// How a push ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Push {
    Pushed {
        commit: Commit,
    },
    /// The remote refused it, usually because the branch moved.
    Rejected {
        reason: String,
    },
}

pub trait Git: Send + Sync {
    /// The blob or tree ID of each path in the working tree, uncommitted edits included.
    fn object_ids(&self, tree: &Path, paths: &[String]) -> Result<Vec<(String, Oid)>>;
    /// The blob or tree ID of each path as it exists at `commit`. Missing paths are omitted.
    fn object_ids_at(
        &self,
        _tree: &Path,
        _commit: &Commit,
        _paths: &[String],
    ) -> Result<Vec<(String, Oid)>> {
        Err(git_not_supported("read object IDs at a commit"))
    }
    /// The paths that differ between two commits.
    fn changed(&self, from: &Commit, to: &Commit) -> Result<Vec<String>>;
    /// Paths among `files` whose changes between `from` and `to` touch only test-only code
    /// (such as Rust `#[cfg(test)]` items). Implementations that do not inspect file contents
    /// return an empty list.
    fn test_only_files(
        &self,
        _from: &Commit,
        _to: &Commit,
        _files: &[String],
    ) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
    /// The paths a commit changed against its first parent.
    fn commit_paths(&self, _commit: &Commit) -> Result<Vec<String>> {
        Err(git_not_supported("read the paths a commit changed"))
    }
    /// The text of `path` at `commit`, or `None` when the file does not exist at that commit.
    fn read_file(&self, _commit: &Commit, _path: &str) -> Result<Option<String>> {
        Ok(None)
    }
    fn rebase_onto(&self, tree: &Path, tip: &Commit) -> Result<Rebase>;
    fn push(&self, tree: &Path, commit: &Commit, branch: &str) -> Result<Push>;
    /// The remote branch's newest commit.
    fn tip(&self, branch: &str) -> Result<Commit>;
    /// Makes `commit`'s objects present in the checkout, fetching it from the remote when it is
    /// not, so that a landing tree can be leased at it. Fakes, which never fetch, do nothing.
    fn fetch_commit(&self, _commit: &Commit) -> Result<()> {
        Ok(())
    }
    /// The remote branch's newest commit as this checkout last saw it, by a fetch or by a push
    /// from it, without asking the remote. Cheap enough to call every few seconds. Fakes, which
    /// never fetch, answer [`Git::tip`].
    fn known_tip(&self, branch: &str) -> Result<Commit> {
        self.tip(branch)
    }
    /// The commit the local ref `name` (a full name, `refs/...`) points at; `None` when there is
    /// no such ref. Cheap enough to call every second. Fakes have no refs of their own.
    fn local_ref(&self, _name: &str) -> Result<Option<Commit>> {
        Ok(None)
    }
    /// Points the local ref `name` at `commit` in the repository of `tree`, which every worktree
    /// of the repository shares.
    fn set_local_ref(&self, _tree: &Path, _name: &str, _commit: &Commit) -> Result<()> {
        Ok(())
    }
    /// Whether `ancestor` is `descendant` or one of its ancestors.
    fn is_ancestor(&self, ancestor: &Commit, descendant: &Commit) -> Result<bool>;
    /// Whether `history` holds every change under `path` that `version` holds: `version` is in
    /// its history, or reached it as other commits with the same changes, as a rebased copy of
    /// a commit does.
    fn holds_changes(&self, history: &Commit, version: &Commit, path: &str) -> Result<bool>;
    /// Pushes `commit` to the remote `branch` in place of `expected`, whether or not `commit`
    /// contains it; [`Push::Rejected`] if the branch is no longer at `expected`.
    fn replace(
        &self,
        tree: &Path,
        commit: &Commit,
        branch: &str,
        expected: &Commit,
    ) -> Result<Push>;

    /// Rebases the commits of `head` that `tip` does not hold onto `tip`, in the object
    /// database of the repository at `repo`: no working tree, index or ref changes. A commit
    /// that becomes empty is dropped. Each commit is merged with `git merge-tree --write-tree`
    /// against its own parent and written with `git commit-tree`, keeping its author, author
    /// date and message.
    fn replay(&self, repo: &Path, head: &Commit, tip: &Commit) -> Result<Rebase> {
        let _ = (repo, head, tip);
        Err(git_not_supported("replay commits"))
    }

    /// One commit on top of `tip` that undoes `commits` (oldest first), in the object database:
    /// the same three-way merge as [`Git::replay`] with the sides swapped, newest commit first.
    fn revert(
        &self,
        repo: &Path,
        tip: &Commit,
        commits: &[Commit],
        message: &str,
    ) -> Result<RevertOutcome> {
        let _ = (repo, tip, commits, message);
        Err(git_not_supported("revert commits"))
    }

    /// The lines that `commits` (oldest first, one after another on the first-parent line)
    /// added and removed together: the difference between the first commit's parent and the
    /// last commit. Binary files are left out.
    fn line_changes(&self, repo: &Path, commits: &[Commit]) -> Result<LineChanges> {
        let _ = (repo, commits);
        Err(git_not_supported("read the lines commits changed"))
    }

    /// Which of `words` occur as whole words in some text file of the first parent of
    /// `commit`.
    fn words_before(
        &self,
        repo: &Path,
        commit: &Commit,
        words: &[String],
    ) -> Result<BTreeSet<String>> {
        let _ = (repo, commit, words);
        Err(git_not_supported("search a commit's files for words"))
    }

    /// The first line of `commit`'s message.
    fn subject(&self, repo: &Path, commit: &Commit) -> Result<String> {
        let _ = (repo, commit);
        Err(git_not_supported("read a commit's subject"))
    }

    /// The newest commit that both `a` and `b` hold.
    fn merge_base(&self, repo: &Path, a: &Commit, b: &Commit) -> Result<Commit> {
        let _ = (repo, a, b);
        Err(git_not_supported("find a merge base"))
    }

    /// When `commit` was committed (its committer date).
    fn committed_at(&self, repo: &Path, commit: &Commit) -> Result<Timestamp> {
        let _ = (repo, commit);
        Err(git_not_supported("read a commit's date"))
    }

    /// The tree ID a commit of every file on disk in `tree` would have, uncommitted and
    /// untracked files included, without writing a commit or changing the index.
    fn tree_id(&self, tree: &Path) -> Result<String> {
        let _ = tree;
        Err(git_not_supported("compute a tree ID"))
    }
}

/// The error of a [`Git`] method that an implementation does not provide yet.
fn git_not_supported(what: &str) -> Error {
    Error::Invalid(format!("this git client cannot {what} yet"))
}

pub trait Hub: Send + Sync {
    fn lookup(&self, keys: &[ResultKey]) -> Result<Vec<Option<CachedResult>>>;
    fn store(&self, results: &[NewResult]) -> Result<()>;
    fn next(&self, free: &MachineFree) -> Result<Option<Reservation>>;
    /// Gives back an unclaimed reservation without changing the ticket or any claim.
    fn refuse_reservation(&self, _reservation: &Reservation) -> Result<()> {
        Err(Error::Invalid(
            "this hub cannot refuse reservations".to_owned(),
        ))
    }
    /// `POST /next` with `explain` set: a reservation, or nothing with the hub's reason, for
    /// `ignite status`. A hub that gives no reason answers as [`Hub::next`] does.
    fn next_explained(&self, free: &MachineFree) -> Result<crate::protocol::hub::NextReply> {
        use crate::protocol::hub::NextReply;
        Ok(self
            .next(free)?
            .map_or(NextReply::Nothing(None), NextReply::Reserved))
    }
    fn claim(&self, claim: &Claim) -> Result<TicketBrief>;
    fn landed(&self, landed: &Landed) -> Result<LandedReply>;
    fn lease(&self, name: &str, op: LeaseOp) -> Result<LeaseReply>;
    fn feed(&self, since: Seq, wait_s: u32) -> Result<FeedBatch>;
    fn records(&self, batch: &[Record]) -> Result<()>;
    /// Sends records as [`Hub::records`] does and returns the IDs the hub gave them, in order,
    /// so a report can name the record of a run. A hub that does not number records returns
    /// none.
    fn numbered_records(&self, batch: &[Record]) -> Result<Vec<RecordId>> {
        self.records(batch).map(|()| Vec::new())
    }
    /// Sends one machine's new efficiency rows (`POST /metrics/import`).
    fn metrics(&self, import: &MetricsImport) -> Result<()>;
    /// Reports a check that failed, then passed at once on the same inputs (`POST /flaky`).
    fn flaky(&self, report: &FlakyReport) -> Result<()>;
    /// Sends the flakes observed together so upkeep can distinguish a machine fault.
    fn flaky_batch(&self, reports: &[FlakyReport]) -> Result<()> {
        reports.iter().try_for_each(|report| self.flaky(report))
    }
    /// Reports the title a desktop session shows (`POST /session-titles`). A hub that keeps no
    /// titles accepts and drops it.
    fn session_title(&self, _title: &SessionTitle) -> Result<()> {
        Ok(())
    }
    /// Sends digest lines of CLI workers' transcripts (`POST /transcripts/append`). The hub
    /// stores a line it already has once, so sending a line again is harmless. A hub that keeps
    /// no transcripts accepts and drops them.
    fn transcripts(&self, _append: &TranscriptAppend) -> Result<()> {
        Ok(())
    }
    /// One page of the digest of the session `target` names, a session ID or a ticket (the last
    /// session that worked it), with the lines stored after `after`
    /// (`GET /transcripts/<target>`). `None` when the hub knows no such session or ticket. A hub
    /// that keeps no transcripts answers `None`.
    fn transcript_page(&self, _target: &str, _after: i64) -> Result<Option<TranscriptPage>> {
        Ok(None)
    }
    /// Claims one batch of one family's checks at a tip, so two machines never run the same
    /// batch (`POST /tips/claim`).
    fn tip_claim(&self, claim: &TipClaim) -> Result<TipClaimReply>;
    /// Which of one family's checks at a tip no other machine holds or has answered, asked
    /// before a round builds the family (`POST /tips/unclaimed`). A caller treats an error as
    /// "all of them", so a hub that cannot answer never loses a check.
    fn tip_unclaimed(&self, _ask: &TipUnclaimed) -> Result<TipUnclaimedReply> {
        Err(not_supported("list a tip's unclaimed checks"))
    }
    /// Sets a tip's verification state (`POST /tips/verified`).
    fn tip_verified(&self, verified: &TipVerified) -> Result<()>;
    /// Records failures for diagnostics while a tip is still running.
    fn tip_check_failures(&self, failures: &TipCheckFailures) -> Result<()> {
        let _ = failures;
        Ok(())
    }
    /// Stores a release candidate run's verdict for its commit and platform
    /// (`POST /candidates`). Returns false when the hub does not store verdicts yet.
    fn candidate_verdict(&self, _verdict: &CandidateVerdict) -> Result<bool> {
        Err(not_supported("store a candidate verdict"))
    }
    /// The candidate automatic tip rounds share (`GET /tips/candidate`).
    fn tip_candidate(&self) -> Result<Option<TipCandidate>>;
    /// Replaces the candidate if it still matches (`POST /tips/candidate/update`).
    fn update_tip_candidate(&self, update: &TipCandidateUpdate) -> Result<bool>;
    /// The native result keys the platform's verifier put after the budget at this candidate.
    fn tip_budget(
        &self,
        _commit: &Commit,
        _platform: crate::config::Os,
    ) -> Result<Option<TipBudgetPlan>> {
        Ok(None)
    }

    /// Shares the budget decision while the hub still has the same candidate.
    fn put_tip_budget(&self, _plan: &TipBudgetPlan) -> Result<bool> {
        Err(not_supported("share the native tip budget"))
    }

    /// The portable and native budget decisions already fixed for this candidate.
    fn tip_selection(&self, _commit: &Commit) -> Result<Option<TipSelection>> {
        Ok(None)
    }

    /// Adds a budget decision. False means the candidate or decision changed before the
    /// write. An older hub that has no selection endpoint returns None.
    fn update_tip_selection(&self, _update: &TipSelectionUpdate) -> Result<Option<bool>> {
        Ok(None)
    }

    /// The platforms' verification coverage (`GET /tips/coverage`).
    fn tip_coverage(&self) -> Result<TipCoverage> {
        Ok(TipCoverage::default())
    }
    /// Updates coverage, with `false` when another round changed it (`POST /tips/coverage/update`).
    fn update_tip_coverage(&self, _update: &TipCoverageUpdate) -> Result<bool> {
        Err(not_supported("update tip coverage"))
    }
    /// Reports a regression; the hub files or reopens its ticket (`POST /regressions`).
    fn regression(&self, report: &RegressionReport) -> Result<RegressionFiled>;
    /// Records a failure confirmed by a landing and makes its attribution available separately.
    fn landing_regression(&self, failure: &LandingRegression) -> Result<RegressionFiled> {
        self.regression(&failure.report)
    }
    /// The next pending culprit search this machine should run: one it reported itself, or one
    /// a slower machine handed off for which this is the fastest free machine.
    fn next_landing_attribution(&self) -> Result<Option<LandingAttribution>> {
        Ok(None)
    }
    /// The faster machine that should run the culprit search for `check`, which failed here, or
    /// `None` to search here (`GET /regressions/searcher`).
    fn culprit_searcher(&self, _check: &CheckName) -> Result<Option<CulpritSearcher>> {
        Ok(None)
    }
    /// Records a failure whose culprit search a faster machine runs later
    /// (`POST /regressions/handoff`).
    fn handoff_regression(&self, failure: &LandingRegression) -> Result<RegressionFiled> {
        self.regression(&failure.report)
    }
    /// Adds search diagnostics to the original open failure.
    fn attribute_regression(&self, _attribution: &RegressionAttribution) -> Result<()> {
        Err(not_supported("attribute a landing regression"))
    }
    /// Every check with an open regression and the open ticket that holds it, including checks
    /// the hub grouped onto another check's ticket (`GET /regressions/open`).
    fn open_regressions(&self) -> Result<Vec<OpenRegression>> {
        Err(not_supported("list open regressions"))
    }
    /// Landed repairs for the reported result keys at an old tip. An older hub returns none.
    fn regression_repairs(
        &self,
        _failures: &TipCheckFailures,
    ) -> Result<Vec<crate::protocol::hub::RegressionRepair>> {
        Ok(Vec::new())
    }
    /// Reports a cache audit whose rerun disagreed with the cached result (`POST /audits`).
    fn audit(&self, report: &AuditReport) -> Result<ReportFiled>;
    /// Reports a failed exploration check (`POST /finds`).
    fn find(&self, find: &ExplorationFind) -> Result<ReportFiled>;

    /// Which ticket landed each of `commits`, leaving out commits no landing recorded
    /// (`POST /landings/lookup`).
    fn landed_commits(&self, commits: &[Commit]) -> Result<Vec<LandedCommit>> {
        let _ = commits;
        Err(not_supported("look up landings"))
    }

    /// The stored listing of each key, in order, or `None` where the hub has none
    /// (`POST /listings/lookup`).
    fn listings(&self, keys: &[ListingKey]) -> Result<Vec<Option<String>>> {
        let _ = keys;
        Err(not_supported("look up listings"))
    }

    /// Which of the listing keys the hub already has, in the order asked.
    fn listing_presence(&self, keys: &[ListingKey]) -> Result<Vec<bool>> {
        Ok(self.listings(keys)?.iter().map(Option::is_some).collect())
    }

    /// Stores a family's listing for every machine to reuse (`POST /listings/store`).
    fn store_listing(&self, listing: &StoredListing) -> Result<()> {
        let _ = listing;
        Err(not_supported("store a listing"))
    }

    /// Reports a check that stayed incomplete, or a family that cannot be listed; the hub files
    /// one ticket per signature (`POST /incomplete`).
    fn incomplete(&self, report: &IncompleteReport) -> Result<ReportFiled> {
        let _ = report;
        Err(not_supported("report an incomplete check"))
    }

    /// Reports a tip that has waited an hour on another platform's checks; the hub files a
    /// ticket naming each machine that runs it (`POST /tips/waiting`).
    fn tip_waiting(&self, waiting: &TipWaiting) -> Result<TipWaitingFiled> {
        let _ = waiting;
        Err(not_supported("report a waiting tip"))
    }

    /// The check costs and claim length that a round at `request.commit` cuts one family's
    /// batches by, frozen by the hub the first time any machine asks, so every machine cuts the
    /// same batches (`POST /tips/costs`).
    fn tip_costs(&self, request: &TipCostsRequest) -> Result<TipCosts> {
        let _ = request;
        Err(not_supported("give tip costs"))
    }

    /// Records one finished tip verification round. When the round asks for an improvement
    /// ticket, the hub files one or reuses the open one (`POST /tips/rounds`).
    fn tip_round(&self, round: &TipRound) -> Result<TipRoundFiled> {
        let _ = round;
        Err(not_supported("record tip rounds"))
    }

    /// The newest tip verification round any machine recorded (`GET /tips/rounds/last`).
    fn last_tip_round(&self) -> Result<Option<TipRound>> {
        Err(not_supported("give the last tip round"))
    }

    /// Each class's rate of check commands for today, which converts the two budgets from
    /// seconds to instructions (`GET /rates`).
    fn rates(&self) -> Result<crate::budget::ClassRates> {
        Err(not_supported("give the class rates"))
    }

    /// Reports an emergency; the hub files or comments on a justiciar ticket
    /// (`POST /justiciar`).
    fn justiciar(&self, report: &JusticiarReport) -> Result<ReportFiled> {
        let _ = report;
        Err(not_supported("report an emergency"))
    }

    /// Reports recovery from a machine's emergency (`POST /justiciar/cleared`).
    fn justiciar_cleared(&self, report: &JusticiarCleared) -> Result<()> {
        let _ = report;
        Err(not_supported("report recovery from an emergency"))
    }

    /// One ticket with its comments (`GET /tickets/<id>`).
    fn ticket(&self, id: &TicketId) -> Result<TicketDetail> {
        Err(not_supported(&format!("read the ticket {id}")))
    }

    /// The tickets matching `query` (`GET /tickets`).
    fn tickets(&self, query: &TicketQuery) -> Result<Vec<Ticket>> {
        let _ = query;
        Err(not_supported("list tickets"))
    }

    /// Whole tickets with their edges, comments, history and aliases (`GET /export`): when
    /// `ids` is empty, the next page in ID order after `after` (empty at the end); otherwise
    /// each of `ids` that exists, at most 200.
    fn export(&self, after: Option<&TicketId>, ids: &[TicketId]) -> Result<Vec<WholeTicket>> {
        let _ = (after, ids);
        Err(not_supported("export tickets"))
    }

    /// Writes up to 200 whole tickets (`POST /import`).
    fn import(&self, request: &ImportRequest) -> Result<ImportReply> {
        let _ = request;
        Err(not_supported("import tickets"))
    }

    /// Applies every operation or none (`POST /batch`).
    fn batch(&self, request: &BatchRequest) -> Result<BatchReply> {
        let _ = request;
        Err(not_supported("write a batch"))
    }

    /// Pauses or resumes hand-offs to one machine or to all (`POST /pause`).
    fn pause(&self, pause: &Pause) -> Result<()> {
        let _ = pause;
        Err(not_supported("pause hand-offs"))
    }

    /// Orders a machine to shed build tickets at its next heartbeat (`POST /shed`).
    fn shed(&self, order: &crate::protocol::hub::shed::ShedOrder) -> Result<()> {
        let _ = order;
        Err(not_supported("order a machine to shed"))
    }

    /// Gives the hub an `ignite pool stop` order for the machine that holds the ticket, which
    /// gets it at its next heartbeat (`POST /stop`).
    fn stop(&self, order: &crate::protocol::hub::stop::StopOrder) -> Result<()> {
        let _ = order;
        Err(not_supported("order a worker stopped"))
    }

    /// Names a machine at least twice as fast that can take a pool worker's landing now
    /// (`POST /landing/move`, see `crate::protocol::hub::landing_move`).
    fn landing_move(
        &self,
        ask: &crate::protocol::hub::landing_move::LandingMove,
    ) -> Result<crate::protocol::hub::landing_move::LandingMoveReply> {
        let _ = ask;
        Err(not_supported("move a landing"))
    }

    /// The landed commits still waiting for the release ref, oldest first
    /// (`POST /releases/pending`, see `crate::protocol::hub::release_queue`).
    fn pending_releases(
        &self,
        ask: &crate::protocol::hub::release_queue::PendingReleasesAsk,
    ) -> Result<crate::protocol::hub::release_queue::PendingReleases> {
        let _ = ask;
        Err(not_supported("list the release queue"))
    }

    /// Reports how a queued release commit was settled (`POST /releases/settled`).
    fn release_settled(
        &self,
        settled: &crate::protocol::hub::release_queue::ReleaseSettled,
    ) -> Result<()> {
        let _ = settled;
        Err(not_supported("settle a queued release"))
    }

    /// Releases an absent worker's claim with its version as a precondition.
    fn recover_release(&self, release: &crate::protocol::hub::Release) -> Result<()> {
        let _ = release;
        Err(not_supported("recover a claim"))
    }

    /// Records what a machine shed in the fleet's recent changes (`POST /shed/done`).
    fn shed_done(&self, done: &crate::protocol::hub::shed::ShedDone) -> Result<()> {
        let _ = done;
        Err(not_supported("record a shed"))
    }

    /// Edits a registered machine's state through the versioned fleet settings API.
    fn set_fleet_machine_state(
        &self,
        machine: &crate::ids::MachineId,
        state: crate::fleet::MachineState,
        actor: Option<&str>,
    ) -> Result<()> {
        let _ = (machine, state, actor);
        Err(not_supported("change a fleet machine's state"))
    }

    /// Declares, renews or adds to the emergency pause (`POST /emergency`); the reply is the
    /// emergency after the change.
    fn emergency(
        &self,
        change: &crate::protocol::emergency::EmergencyChange,
    ) -> Result<Option<crate::protocol::emergency::Emergency>> {
        let _ = change;
        Err(not_supported("change the emergency"))
    }

    /// The emergency in force at the hub (`GET /emergency`), which a landing asks for just
    /// before it pushes.
    fn emergency_in_force(&self) -> Result<Option<crate::protocol::emergency::Emergency>> {
        Err(not_supported("give the emergency in force"))
    }

    /// The Ignite commit the hub and each registered machine runs (`GET /machines/versions`).
    fn fleet_versions(&self) -> Result<crate::protocol::fleet::FleetVersions> {
        Err(not_supported("give the fleet's versions"))
    }

    /// The verdict stored for `key`, or `None` when no gate has passed for it
    /// (`POST /verdicts/lookup`).
    fn verdict(&self, key: &VerdictKey) -> Result<Option<Verdict>> {
        let _ = key;
        Err(not_supported("look up verdicts"))
    }

    /// Stores a gate that passed with nothing incomplete, for every machine to land by
    /// (`POST /verdicts/store`).
    fn store_verdict(&self, verdict: &Verdict) -> Result<()> {
        let _ = verdict;
        Err(not_supported("store a verdict"))
    }

    /// Reports a landing a tip round reverted because a build check failed with it; the hub
    /// reopens its ticket at P0, or files a new P0 ticket when no landing recorded the commits
    /// (`POST /reverted`).
    fn reverted(&self, reverted: &Reverted) -> Result<RevertFiled> {
        let _ = reverted;
        Err(not_supported("report a reverted landing"))
    }
}

/// The error of a [`Hub`] method that an implementation does not provide yet.
fn not_supported(what: &str) -> Error {
    Error::Invalid(format!("this hub client cannot {what} yet"))
}

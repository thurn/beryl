//! What a landing needs besides the traits in [`Context`]: the machine's build trees
//! ([`LandTrees`]) and the gate ([`LandGate`]), with their real implementations over
//! [`Trees`] and [`Checks`]. Tests replace both with fakes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ignite_core::config::Os;
use ignite_core::ids::{CheckName, Commit, Handle, SessionId, TicketId, TreeId};
use ignite_core::protocol::Outcome;
use ignite_core::protocol::hub::{CheckFix, IncompleteReason, ResultKey, Verdict, VerdictKey};
use ignite_core::time::Timestamp;
use ignite_core::traits::{Error, Result};
use ignite_git::{push, refs, save};

use crate::checks::{Carried, CheckRun, Checks, Excused, Failure, GateRun, RunOptions, Stopwatch};
use crate::server::Context;
use crate::trees::{self, Trees};

/// A ticket tree and who holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketTree {
    pub tree: TreeId,
    pub path: PathBuf,
    pub ticket: TicketId,
    pub session: Option<SessionId>,
    /// The ticket's branch, which the tree must have checked out.
    pub branch: Option<String>,
}

/// The tree a gate runs in: the ticket tree, or a landing tree checked out at the rebased
/// commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateTree {
    pub tree: TreeId,
    pub path: PathBuf,
}

/// The build trees, as a landing uses them.
pub trait LandTrees: Send + Sync {
    /// A current admission reading for a lane successor. `Err` leaves the successor ready for
    /// regular dispatch, while `Ok(None)` preserves the behavior of callers without a daemon.
    fn dispatch_pressure(
        &self,
    ) -> Result<Option<ignite_core::dispatch_pressure::DispatchPressure>> {
        Ok(None)
    }

    /// The ticket tree `tree` and its ticket; `None` when no ticket holds it.
    fn ticket_tree(&self, tree: &TreeId) -> Result<Option<TicketTree>>;
    /// The branch checked out in `path`; `None` for a detached `HEAD`.
    fn branch(&self, path: &Path) -> Result<Option<String>>;
    /// The commit checked out in `path`.
    fn head(&self, path: &Path) -> Result<Commit>;
    /// The files in `path` that are neither committed nor ignored.
    fn uncommitted(&self, path: &Path) -> Result<Vec<String>>;
    /// The commits after `from` up to `to`, oldest first.
    fn commits(&self, path: &Path, from: &Commit, to: &Commit) -> Result<Vec<Commit>>;
    /// First-parent commits since `from` and the paths each changed.
    fn commit_paths(
        &self,
        path: &Path,
        from: &Commit,
        to: &Commit,
    ) -> Result<Vec<ignite_git::changed::CommitPaths>> {
        ignite_git::changed::commits(path, from, to)
    }
    /// The subject lines of the commits after `from` up to `to`, oldest first.
    fn subjects(&self, path: &Path, from: &Commit, to: &Commit) -> Result<Vec<String>>;
    /// Whether `ancestor` is in the history of `descendant`, as `path`'s repository sees it.
    fn is_ancestor(&self, path: &Path, ancestor: &Commit, descendant: &Commit) -> Result<bool>;
    /// Leases a free landing tree checked out at `at`; `None` when every one is busy. Asked
    /// again by a landing that holds a tree, it returns that tree checked out at `at`, so the
    /// landing's next pass builds only what changed since its last.
    fn lease_landing(&self, holder: &str, at: &Commit) -> Result<Option<GateTree>> {
        self.lease_landing_keeping(holder, at, 0)
    }
    /// Leases a landing tree while leaving at least `keep_free` other trees available.
    fn lease_landing_keeping(
        &self,
        holder: &str,
        at: &Commit,
        keep_free: usize,
    ) -> Result<Option<GateTree>>;
    /// Leases a free landing tree checked out at `at` for work that needs `products`, such as a
    /// tip family, preferring the tree that built the most of them nearest `at` (see
    /// [`Trees::lease_landing_for_products`]); `None` when every one is busy.
    fn lease_landing_for_products(
        &self,
        holder: &str,
        at: &Commit,
        _products: &[String],
    ) -> Result<Option<GateTree>> {
        self.lease_landing(holder, at)
    }
    /// [`LandTrees::lease_landing_for_products`] while more than `keep_free` other trees stay
    /// free, so that a landing still finds one.
    fn lease_landing_for_products_keeping(
        &self,
        holder: &str,
        at: &Commit,
        _products: &[String],
        keep_free: usize,
    ) -> Result<Option<GateTree>> {
        self.lease_landing_keeping(holder, at, keep_free)
    }
    /// Copies into the ticket tree `tree`, checked out at `at` for a gate, another tree's build
    /// when it leaves strictly less to compile at `at` than the tree's own, which matches
    /// `built` (see [`Trees::seed_for_gate`]). Returns a line saying what was copied, or `None`
    /// when nothing was.
    fn seed_for_gate(&self, _tree: &TreeId, _built: &Commit, _at: &Commit) -> Option<String> {
        None
    }
    /// The commit the ticket tree `tree`'s builds match, from its recorded builds (see
    /// [`Trees::ticket_built`]); `None` when it has no record.
    fn ticket_built(&self, _tree: &TreeId) -> Result<Option<Commit>> {
        Ok(None)
    }
    /// Frees a landing tree; `built_at` is the commit its builds now match.
    fn release_landing(&self, tree: &TreeId, built_at: Option<&Commit>) -> Result<()>;
    /// Whether a landing that changes `change` builds less at `head` in its ticket tree, whose
    /// build matches `built`, than in any free landing tree (see [`Trees::ticket_builds_less`]).
    /// Never when `built` is unknown.
    fn ticket_builds_less(
        &self,
        _ticket: &TreeId,
        _built: Option<&Commit>,
        _head: &Commit,
        _change: &[String],
    ) -> Result<bool> {
        Ok(false)
    }
    /// Frees a ticket tree after its landing, parked at `park_at`. `caller` is the client's
    /// process, which is spared with its ancestors when the tree's processes are ended.
    fn release_ticket(&self, tree: &TreeId, park_at: &Commit, caller: Option<u32>) -> Result<()>;
    /// Deletes the remote branch that held the ticket's work saved at a release.
    fn delete_saved(&self, ticket: &TicketId) -> Result<()>;
}

/// What one check did in [`LandGate::run_checks`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckVerdict {
    pub check: CheckName,
    pub outcome: Outcome,
    /// The result key of a confirmed failure, including any reads learned during its run.
    pub failed_key: Option<ResultKey>,
    /// The operating system the check's result is keyed to, for a check that is not portable.
    pub platform: Option<Os>,
    /// The paths the check reads, for selecting candidate landings.
    pub inputs: Vec<String>,
    /// What a failure said: where, its message and the end of its output.
    pub output: String,
    /// The check is incomplete because a product it needs failed to build: for a family
    /// declared `builds = true`, the code does not compile.
    pub build_failed: bool,
}

/// The landing gate.
pub trait LandGate: Send + Sync {
    /// Runs the always set and the gate in `tree` as it is, judging again only the families
    /// `carried` does not carry over from an earlier pass that passed, and leaving out the
    /// checks in `excused` as known to fail.
    fn run(
        &self,
        ctx: &Context,
        tree: &GateTree,
        options: &RunOptions,
        carried: Option<&Carried>,
        excused: &Excused,
    ) -> GateRun;
    /// Records that the landing of `options.session` was refused because the results of
    /// `checks` at the tip could not be found or run, so that the daemon can stop starting
    /// tickets into that failure (see `dispatchd_shared`).
    fn tip_unknown(&self, _checks: &[CheckName], _options: &RunOptions) {}
    /// Runs `checks` in `tree` as it is, each from the result cache where it can be, with the
    /// immediate rerun of a failure. A check the manifests no longer declare has no verdict. A
    /// check that could not run because the tree could not be read, or its family could not be
    /// listed, is incomplete, with the reason as its output.
    fn run_checks(
        &self,
        ctx: &Context,
        tree: &GateTree,
        checks: &[CheckName],
        options: &RunOptions,
    ) -> Vec<CheckVerdict>;
    /// [`LandGate::run_checks`] for `checks` and for every check of each of `families`, in one
    /// run. A family this machine does not run gives no verdicts.
    fn run_checks_and_families(
        &self,
        ctx: &Context,
        tree: &GateTree,
        checks: &[CheckName],
        families: &[String],
        options: &RunOptions,
    ) -> Vec<CheckVerdict>;
    /// The families this machine runs that are declared `builds = true`, whose checks fail when
    /// the code does not compile, each with the products it needs.
    fn build_families(&self) -> BTreeMap<String, Vec<String>> {
        BTreeMap::new()
    }
    /// Runs every check of one family in `tree` as it is, each from the result cache where it
    /// can be. A family the manifests do not declare is incomplete.
    fn run_family(
        &self,
        ctx: &Context,
        tree: &GateTree,
        family: &str,
        options: &RunOptions,
    ) -> CheckRun;
    /// The fixes the hub recorded for `check` (`GET /checks/fix-outcomes?check=`): none by
    /// default, and none when the hub cannot be asked.
    fn fixes(&self, check: &CheckName) -> Vec<CheckFix> {
        let _ = check;
        Vec::new()
    }
    /// The verdict stored under `key`: the hub's, or with the default body only the hub's; the
    /// machine's gate also looks in its local database (see [`crate::verdicts::find`]).
    fn verdict(&self, ctx: &Context, key: &VerdictKey) -> Option<Verdict> {
        let found = ctx.hub.verdict(key).ok().flatten();
        found.filter(|verdict| verdict.key == *key)
    }
    /// Stores the verdict that `gated`, a gate that passed in `tree` at `head`, earned under
    /// `key`: at the hub, and for the machine's gate in its local database as well.
    fn remember(
        &self,
        ctx: &Context,
        tree: &GateTree,
        key: VerdictKey,
        head: Commit,
        gated: &GateRun,
    ) -> Result<()> {
        let _ = tree;
        ctx.hub.store_verdict(&Verdict {
            key,
            head,
            machine: ctx.machine.as_str().to_owned(),
            passed_at: ctx.clock.now(),
            families: gated.scoped.clone(),
            left_to_tip: u32::try_from(gated.left).unwrap_or(u32::MAX),
            always_not_run: Vec::new(),
        })
    }
    /// When the landing's handle began. A daemon restart that cuts a landing off runs it again
    /// under the same handle, so this is earlier than the run's own start when one did.
    fn began(&self, handle: &Handle) -> Option<Timestamp> {
        let _ = handle;
        None
    }
}

/// [`LandTrees`] over the machine's [`Trees`] and `git`.
#[derive(Clone, Debug)]
pub struct MachineTrees {
    pub trees: Trees,
}

impl LandTrees for MachineTrees {
    fn ticket_tree(&self, tree: &TreeId) -> Result<Option<TicketTree>> {
        let status = self.trees.status()?;
        let Some(row) = status
            .trees
            .into_iter()
            .find(|row| row.tree == *tree && row.kind == trees::Kind::Ticket)
        else {
            return Ok(None);
        };
        if row.state != "leased" {
            return Ok(None);
        }
        let Some(ticket) = row.ticket else {
            return Ok(None);
        };
        let invalid = |e: ignite_core::ids::IdError| Error::Invalid(e.to_string());
        Ok(Some(TicketTree {
            tree: row.tree,
            path: row.path,
            ticket: TicketId::new(ticket).map_err(invalid)?,
            session: row
                .session
                .map(SessionId::new)
                .transpose()
                .map_err(invalid)?,
            branch: row.branch,
        }))
    }

    fn branch(&self, path: &Path) -> Result<Option<String>> {
        refs::branch(path)
    }

    fn head(&self, path: &Path) -> Result<Commit> {
        refs::head(path)
    }

    fn uncommitted(&self, path: &Path) -> Result<Vec<String>> {
        save::uncommitted(path)
    }

    fn commits(&self, path: &Path, from: &Commit, to: &Commit) -> Result<Vec<Commit>> {
        refs::commits_between(path, from, to)
    }

    fn subjects(&self, path: &Path, from: &Commit, to: &Commit) -> Result<Vec<String>> {
        refs::subjects_between(path, from, to)
    }

    fn is_ancestor(&self, path: &Path, ancestor: &Commit, descendant: &Commit) -> Result<bool> {
        refs::is_ancestor(path, ancestor, descendant)
    }

    /// Leases the tree under the handle of the verb asking, when it has one, so that a restarted
    /// daemon keeps the tree for that verb when it runs it again (see [`Trees::lease_landing_for`]).
    fn lease_landing_keeping(
        &self,
        holder: &str,
        at: &Commit,
        keep_free: usize,
    ) -> Result<Option<GateTree>> {
        let owner = crate::steps::current().and_then(|activity| activity.handle());
        let lease = self
            .trees
            .lease_landing_keeping(holder, owner.as_ref(), at, keep_free)?;
        Ok(lease.map(|lease| GateTree {
            tree: lease.tree,
            path: lease.path,
        }))
    }

    fn lease_landing_for_products(
        &self,
        holder: &str,
        at: &Commit,
        products: &[String],
    ) -> Result<Option<GateTree>> {
        self.lease_landing_for_products_keeping(holder, at, products, 0)
    }

    fn lease_landing_for_products_keeping(
        &self,
        holder: &str,
        at: &Commit,
        products: &[String],
        keep_free: usize,
    ) -> Result<Option<GateTree>> {
        let owner = crate::steps::current().and_then(|activity| activity.handle());
        let lease = self.trees.lease_landing_for_products(
            holder,
            owner.as_ref(),
            at,
            products,
            keep_free,
        )?;
        Ok(lease.map(|lease| GateTree {
            tree: lease.tree,
            path: lease.path,
        }))
    }

    fn release_landing(&self, tree: &TreeId, built_at: Option<&Commit>) -> Result<()> {
        self.trees.release_landing(tree, built_at)
    }

    fn ticket_built(&self, tree: &TreeId) -> Result<Option<Commit>> {
        self.trees.ticket_built(tree)
    }

    fn seed_for_gate(&self, tree: &TreeId, built: &Commit, at: &Commit) -> Option<String> {
        self.trees
            .seed_for_gate(tree, built, at)
            .map(|seeded| seeded.describe(at))
    }

    fn ticket_builds_less(
        &self,
        ticket: &TreeId,
        built: Option<&Commit>,
        head: &Commit,
        change: &[String],
    ) -> Result<bool> {
        match built {
            Some(built) => self.trees.ticket_builds_less(ticket, built, head, change),
            None => Ok(false),
        }
    }

    /// A landed tree has no work left to save (the landing refused stray files), so it is reset
    /// without the save that [`Trees::release`] pushes to the ticket's saved branch.
    fn release_ticket(&self, tree: &TreeId, park_at: &Commit, caller: Option<u32>) -> Result<()> {
        self.trees
            .release_unsaved(tree, park_at, caller)
            .map(|_| ())
    }

    fn delete_saved(&self, ticket: &TicketId) -> Result<()> {
        let config = self.trees.config();
        push::delete(&config.repo, &config.remote, &config.save_branch(ticket))
    }
}

/// [`LandGate`] over the check runner.
pub struct ChecksGate {
    pub checks: Arc<Checks>,
}

impl LandGate for ChecksGate {
    fn run(
        &self,
        ctx: &Context,
        tree: &GateTree,
        options: &RunOptions,
        carried: Option<&Carried>,
        excused: &Excused,
    ) -> GateRun {
        self.checks
            .gate_carrying(ctx, &tree.tree, options, carried, excused)
    }

    fn began(&self, handle: &Handle) -> Option<Timestamp> {
        self.checks.handle_began(handle)
    }

    fn tip_unknown(&self, checks: &[CheckName], options: &RunOptions) {
        self.checks
            .cache()
            .mark_tip_unknown(options.session.as_ref(), checks);
    }

    fn verdict(&self, ctx: &Context, key: &VerdictKey) -> Option<Verdict> {
        crate::checks::find_verdict(ctx, &self.checks, key)
    }

    fn fixes(&self, check: &CheckName) -> Vec<CheckFix> {
        self.checks.fix_outcomes(check.as_str()).unwrap_or_default()
    }

    fn remember(
        &self,
        ctx: &Context,
        tree: &GateTree,
        key: VerdictKey,
        head: Commit,
        gated: &GateRun,
    ) -> Result<()> {
        let (runner, open) = self.checks.open(ctx, &tree.tree)?;
        crate::checks::store_verdict(ctx, &runner, &open, gated, key, head)
    }

    fn run_checks(
        &self,
        ctx: &Context,
        tree: &GateTree,
        checks: &[CheckName],
        options: &RunOptions,
    ) -> Vec<CheckVerdict> {
        self.run_checks_and_families(ctx, tree, checks, &[], options)
    }

    fn build_families(&self) -> BTreeMap<String, Vec<String>> {
        self.checks
            .families()
            .filter(|(_, family)| family.builds)
            .map(|(name, family)| (name.to_owned(), family.needs.clone()))
            .collect()
    }

    fn run_checks_and_families(
        &self,
        ctx: &Context,
        tree: &GateTree,
        checks: &[CheckName],
        whole: &[String],
        options: &RunOptions,
    ) -> Vec<CheckVerdict> {
        let started = Stopwatch::start(ctx);
        let (runner, open) = match self.checks.open(ctx, &tree.tree) {
            Ok(opened) => opened,
            Err(error) => {
                self.checks
                    .record_baseline(ctx, &tree.tree, options, started);
                // A tree whose crate graph cannot be read, such as one whose replay left a
                // `Cargo.toml` with a duplicate key, gives every check this reason, so the
                // refusal says what to fix instead of only that the check did not complete.
                let reason = format!("tree {} could not be read: {error}", tree.tree);
                return checks
                    .iter()
                    .map(|check| unfinished(check, reason.clone()))
                    .collect();
            }
        };
        // A family the tree's manifests do not declare for this machine is left out, as
        // `run_family` leaves it.
        let whole: Vec<&str> = whole
            .iter()
            .map(String::as_str)
            .filter(|family| runner.families().any(|(name, _)| name == *family))
            .collect();
        let mut families: Vec<&str> = checks.iter().map(CheckName::family).collect();
        families.extend(&whole);
        families.sort_unstable();
        families.dedup();
        let mut run = CheckRun::default();
        let mut prepared = runner.prepare(ctx, &open, &families, options, &mut run);
        let mut keyed_checks = BTreeMap::new();
        for listed in &mut prepared {
            listed.keep(
                |check| checks.contains(check) || whole.contains(&check.family()),
                &mut run,
            );
            for keyed in &listed.keyed {
                let inputs: Vec<String> =
                    keyed.inputs.iter().map(|(path, _)| path.clone()).collect();
                keyed_checks.insert(keyed.listed.check.clone(), (keyed.key.platform, inputs));
            }
        }
        runner.run_prepared(ctx, &open, prepared, options, &mut run);
        let mut verdicts: Vec<CheckVerdict> = run
            .outcomes
            .iter()
            .map(|(check, outcome)| {
                let (platform, inputs) = keyed_checks.remove(check).unwrap_or_default();
                let failure = run.failures.iter().find(|failure| failure.check == *check);
                let build_failed = failure
                    .is_some_and(|failure| failure.reason == Some(IncompleteReason::BuildFailed));
                CheckVerdict {
                    check: check.clone(),
                    outcome: *outcome,
                    failed_key: run
                        .failed_keys
                        .iter()
                        .find(|key| &key.check == check)
                        .cloned(),
                    platform,
                    inputs,
                    output: match failure {
                        // The check's own output only says that a build failed; the build's
                        // output says what does not compile.
                        Some(_) if build_failed => build_failure_text(&run),
                        Some(failure) => failure_text(failure),
                        None => String::new(),
                    },
                    build_failed,
                }
            })
            .collect();
        for check in checks {
            if verdicts.iter().any(|verdict| verdict.check == *check) {
                continue;
            }
            if let Some(reason) = family_fault(&run, check.family()) {
                verdicts.push(unfinished(check, reason));
            }
        }
        // A whole family that gave no verdict at all, because its listing or the build its
        // listing needs failed, answers as `<family>:*`.
        for family in whole {
            if verdicts
                .iter()
                .any(|verdict| verdict.check.family() == family)
            {
                continue;
            }
            let check = CheckName::new(format!("{family}:*"));
            if let (Some(reason), Ok(check)) = (family_fault(&run, family), check) {
                verdicts.push(unfinished(&check, reason));
            }
        }
        runner.record_baseline(ctx, &tree.tree, options, started);
        verdicts
    }

    fn run_family(
        &self,
        ctx: &Context,
        tree: &GateTree,
        family: &str,
        options: &RunOptions,
    ) -> CheckRun {
        let mut run = CheckRun::default();
        let (runner, open) = match self.checks.open(ctx, &tree.tree) {
            Ok(opened) => opened,
            Err(error) => {
                run.incomplete_families
                    .push((format!("tree {}: {error}", tree.tree), PathBuf::new()));
                return run;
            }
        };
        // The family is looked up in the tree's manifests, which a landing may change.
        if !runner.families().any(|(name, _)| name == family) {
            run.incomplete_families
                .push((format!("no check family {family}"), PathBuf::new()));
            return run;
        }
        let mut prepared = runner.prepare(ctx, &open, &[family], options, &mut run);
        for listed in &mut prepared {
            listed.keep(|_| true, &mut run);
        }
        runner.run_prepared(ctx, &open, prepared, options, &mut run);
        run
    }
}

/// An incomplete verdict for `check` whose output is `reason`.
fn unfinished(check: &CheckName, reason: String) -> CheckVerdict {
    CheckVerdict {
        check: check.clone(),
        outcome: Outcome::Incomplete,
        failed_key: None,
        platform: None,
        inputs: Vec::new(),
        output: reason,
        build_failed: false,
    }
}

/// Why `family` gave its checks no verdict in `run`: its listing failed, with the end of the
/// listing's output, or the build its listing needs failed. `None` when neither happened, as
/// for a check the tree's manifests no longer declare.
fn family_fault(run: &CheckRun, family: &str) -> Option<String> {
    if let Some((_, output)) = run.incomplete_families.iter().find(|(f, _)| f == family) {
        let mut lines = vec![format!("listing the {family} checks failed")];
        lines.extend(output_tail(output));
        return Some(lines.join("\n"));
    }
    run.listing_build_failures
        .iter()
        .find(|(f, _)| f == family)
        .map(|(_, product)| {
            format!("listing the {family} checks needs {product}, whose build failed")
        })
}

/// The last [`OUTPUT_LINES`] lines of the file at `path`, or none when it cannot be read.
fn output_tail(path: impl AsRef<Path>) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let all: Vec<&str> = text.lines().collect();
    let start = all.len().saturating_sub(OUTPUT_LINES);
    all[start..].iter().map(|line| (*line).to_owned()).collect()
}

/// The lines of a regression ticket's output a failure gives: where it failed, its message,
/// and the end of the file that holds its whole output, when that can be read.
fn failure_text(failure: &Failure) -> String {
    let mut lines: Vec<String> = failure.at.iter().chain(&failure.message).cloned().collect();
    if let Some(path) = &failure.output {
        lines.extend(output_tail(path));
    }
    lines.join("\n")
}

/// The end of each failed build's output in `run`, under the product's name.
fn build_failure_text(run: &CheckRun) -> String {
    let mut lines = Vec::new();
    for (product, output) in &run.build_failures {
        lines.push(format!("the build of {product} failed:"));
        lines.extend(output_tail(output));
    }
    lines.join("\n")
}

/// The lines of a failure's output a regression ticket keeps, as the hub keeps them.
const OUTPUT_LINES: usize = 40;

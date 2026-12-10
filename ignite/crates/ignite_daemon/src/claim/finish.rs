//! Ending a held ticket: `ignite release`, `ignite close`, the stall procedure's release, and
//! freeing the tree afterwards.
//!
//! The hub can stop holding a ticket for its session without the daemon hearing of it: a ticket
//! closed by hand (`ignite ticket close`), a regression that upkeep reopens without an assignee,
//! or a ticket released or reassigned from the dashboard. The hub then refuses the session's
//! release and close. This module frees the tree anyway, after saving its work, when the hub
//! says the session no longer holds the ticket, and [`Claims::tick`] does the same for a session
//! that never tries. Until it did, a reopened regression stayed held by its old tree, and every
//! other worker's `ignite start` of it was refused as held by another session.

use std::sync::Arc;

use ignite_core::ids::{SessionId, TicketId, TreeId};
use ignite_core::protocol::client::{Exit, Reply, Request};
use ignite_core::protocol::hub::{ClaimRecovery, ReleaseCause};
use ignite_core::protocol::returning::awaits_return;
use ignite_core::protocol::tickets::{Status, Ticket};
use ignite_core::traits::{Error, Result};
use ignite_store::local::{shown, trees as tree_rows};

use super::parse::{CloseArgs, ReleaseArgs, failure, parse_close, parse_release};
use super::{Claims, Held, ReleaseRequest, Saved, brief, lock, off_checks};
use crate::server::{Context, Verb};

/// What a release gave back.
pub(super) struct Given {
    pub saved: Saved,
    /// The reset's failure, if any.
    pub reset: Option<Error>,
    /// How the hub took the release.
    pub ended: Ended,
}

/// How the hub took a release or close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ended {
    /// The hub took it.
    Taken,
    /// The ticket had already been closed at the hub, so the hub took nothing.
    AlreadyClosed,
    /// The ticket is open but the hub no longer names the session as its holder, so the hub
    /// took nothing.
    NotHeld,
}

/// What the hub says of a ticket that this machine holds for a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AtHub {
    /// The session holds it there too.
    Held,
    Closed,
    /// It is open and has no assignee, or another session's.
    Lost,
    /// The hub released it from the session because this machine stopped reporting, and
    /// nobody has claimed it since. The machine's next heartbeat gets it back for the session
    /// or reports it lost (see `ignite_core::protocol::returning`), so until then the session
    /// keeps its tree.
    Away,
    /// The hub could not be read, which proves nothing.
    Unknown,
}

/// Formats the hub release note for a session release, appending the saved branch only when
/// work was actually saved.
pub(super) fn release_note(reason: &str, saved: &Saved) -> String {
    if saved.branch.is_empty() {
        reason.to_owned()
    } else {
        format!("{reason} Its work is saved as {}.", saved.branch)
    }
}

/// A snapshot of the ticket and tree a session currently holds, for preflight and hooks.
#[derive(Clone, Debug)]
pub struct HeldInfo {
    pub ticket: TicketId,
    pub session: SessionId,
    pub tree: TreeId,
    pub path: std::path::PathBuf,
    pub detail: Option<Ticket>,
}

impl Claims {
    /// Snapshot of the ticket and tree held by `session`, if any.
    pub fn held_for_session(&self, session: &SessionId) -> Option<HeldInfo> {
        let state = lock(&self.state);
        state
            .held
            .values()
            .find(|h| &h.session == session)
            .map(|h| HeldInfo {
                ticket: h.ticket.clone(),
                session: h.session.clone(),
                tree: h.tree.clone(),
                path: h.path.clone(),
                detail: h.brief.as_ref().map(|b| b.ticket.clone()),
            })
    }

    pub(super) fn release(&self, ctx: &Context, req: &Request) -> Reply {
        let ReleaseArgs {
            note,
            needs,
            cause,
            hold,
        } = match parse_release(req) {
            Ok(parsed) => parsed,
            Err(reply) => return reply,
        };
        let needs = match resolve_needs(&ctx.config, needs) {
            Ok(needs) => needs,
            Err(reply) => return reply,
        };
        let held = match self.held_for(req) {
            Ok(held) => held,
            Err(reply) => return reply,
        };
        let title = brief::title_of(held.brief.as_ref(), &held.ticket);
        let given = self
            .prepare_release(ctx, &held, |_| note, needs, cause)
            .and_then(|release| {
                let release = ReleaseRequest { hold, ..release };
                self.give_back(&held, release, req.pid)
            });
        match given {
            Ok(Given {
                ended: Ended::AlreadyClosed,
                reset,
                ..
            }) => brief::already_closed(&held.ticket, &held.tree, &title, reset),
            Ok(Given {
                ended: Ended::NotHeld,
                saved,
                reset,
            }) => brief::not_held(&held.ticket, &held.tree, &saved, &title, reset),
            Ok(Given {
                ended: Ended::Taken,
                saved,
                reset,
            }) => brief::released(&held.ticket, &held.tree, &saved, &title, reset),
            Err(error) => failure(&error, &format!("{} is still yours", held.ticket)),
        }
    }

    /// Gives back `session`'s ticket without saving its tree's work, and resets the tree, for
    /// `ignite pool stop --discard`. The release names no saved branch.
    pub fn release_session_unsaved(
        &self,
        ctx: &Context,
        session: &SessionId,
        ticket: &TicketId,
        reason: &str,
        cause: ReleaseCause,
    ) -> Result<()> {
        let held = lock(&self.state)
            .held
            .values()
            .find(|h| &h.session == session && &h.ticket == ticket)
            .cloned()
            .ok_or_else(|| Error::NotFound(format!("{session} holds no tree for {ticket}")))?;
        let release = ReleaseRequest {
            ticket: held.ticket.clone(),
            machine: ctx.machine.clone(),
            session: held.session.clone(),
            note: reason.to_owned(),
            needs: None,
            saved: Saved::default(),
            cause,
            recovery: None,
            hold: None,
        };
        let given = self.give_back(&held, release, None)?;
        if let Some(error) = given.reset {
            eprintln!(
                "ignite: released {ticket} without its work, but {} not reset: {error}",
                held.tree
            );
        }
        Ok(())
    }

    /// Saves the work before preparing the request to return its lease.
    pub(super) fn prepare_release(
        &self,
        ctx: &Context,
        held: &Held,
        note: impl FnOnce(&Saved) -> String,
        needs: Option<String>,
        cause: ReleaseCause,
    ) -> Result<ReleaseRequest> {
        let saved = self.trees.save(&held.tree, &held.ticket)?;
        Ok(ReleaseRequest {
            ticket: held.ticket.clone(),
            machine: ctx.machine.clone(),
            session: held.session.clone(),
            note: note(&saved),
            needs,
            saved,
            cause: self.release_cause(held, cause)?,
            recovery: None,
            hold: None,
        })
    }

    fn release_cause(&self, held: &Held, cause: ReleaseCause) -> Result<ReleaseCause> {
        let row = tree_rows::get(&lock(&self.db), held.tree.as_str())
            .map_err(|e| Error::Io(e.to_string()))?;
        let refused = row.is_some_and(|row| {
            row.landing_refused_by_freeze
                && row.state == tree_rows::State::Leased.as_str()
                && row.ticket.as_deref() == Some(held.ticket.as_str())
                && row.session.as_deref() == Some(held.session.as_str())
        });
        Ok(if refused && cause != ReleaseCause::AwaitTip {
            ReleaseCause::LandingFreeze
        } else {
            cause
        })
    }

    /// Returns an absent worker's claim after saving its tree. The local supervisor and
    /// handle checks apply only to a lease held here. The hub compares the ticket version
    /// in the release transaction so a later claim, even by the same session, stays held.
    pub(crate) fn recover_session(
        &self,
        ctx: &Context,
        session: &SessionId,
        ticket: &TicketId,
        reason: &str,
        still_orphaned: &dyn Fn() -> bool,
    ) -> Result<bool> {
        let held = lock(&self.state)
            .held
            .values()
            .find(|held| &held.session == session && &held.ticket == ticket)
            .cloned();
        let Some(held) = held.filter(|_| still_orphaned()) else {
            return Ok(false);
        };
        if super::is_placeholder(ticket) {
            return self.release_session_if(
                ctx,
                session,
                ticket,
                reason,
                ReleaseCause::WorkerGone,
                still_orphaned,
            );
        }
        let current = self.desk.detail(ticket)?.ticket;
        if current.status != Status::InProgress
            || current.assignee.as_deref() != Some(session.as_str())
            || current.machine.as_ref() != Some(&ctx.machine)
            || current.tree.as_ref() != Some(&held.tree)
        {
            return Ok(false);
        }
        let Some(saved) = self
            .trees
            .save_for_recovery(&held.tree, ticket, session, &|| {
                Ok(still_orphaned() && self.desk.detail(ticket)?.ticket.version == current.version)
            })?
        else {
            return Ok(false);
        };
        if !still_orphaned() {
            return Ok(false);
        }
        self.desk.release(&ReleaseRequest {
            ticket: ticket.clone(),
            machine: ctx.machine.clone(),
            session: session.clone(),
            note: format!("{reason} Its work is saved as {}.", saved.branch),
            needs: None,
            saved,
            cause: self.release_cause(&held, ReleaseCause::WorkerGone)?,
            recovery: Some(ClaimRecovery {
                tree: held.tree.clone(),
                version: current.version,
            }),
            hold: None,
        })?;
        if let Some(error) = self.free(&held, None) {
            eprintln!(
                "ignite: recovered {ticket}, but {} not reset: {error}",
                held.tree
            );
        }
        Ok(true)
    }

    /// Returns the lease at the hub, then frees the tree. A refusal that proves the hub
    /// has already closed or taken back the ticket also frees the tree.
    pub(super) fn give_back(
        &self,
        held: &Held,
        release: ReleaseRequest,
        caller: Option<u32>,
    ) -> Result<Given> {
        let released = self.desk.release(&release);
        let ended = match released {
            Ok(()) => Ended::Taken,
            Err(error) => self.refused_as_not_held(held, &error).ok_or(error)?,
        };
        Ok(Given {
            saved: release.saved,
            reset: self.free(held, caller),
            ended,
        })
    }

    pub(super) fn close(&self, ctx: &Context, req: &Request) -> Reply {
        let CloseArgs {
            reason,
            allow_off,
            discard,
        } = match parse_close(req) {
            Ok(parsed) => parsed,
            Err(reply) => return reply,
        };
        let held = match self.held_for(req) {
            Ok(held) => held,
            Err(reply) => return reply,
        };
        if !discard && let Some(refused) = self.refuse_unlanded(&held) {
            return refused;
        }
        if !allow_off {
            let off = off_checks::on_ticket(ctx, &held.ticket);
            if let Some(refused) = off_checks::refusal("close", &held.ticket, &off) {
                return refused;
            }
        }
        let title = brief::title_of(held.brief.as_ref(), &held.ticket);
        let closed = self
            .desk
            .close(&held.ticket, &ctx.machine, &held.session, &reason);
        let ended = match closed {
            Ok(()) => Ended::Taken,
            Err(error) => match self.refused_as_not_held(&held, &error) {
                Some(ended) => ended,
                None => return failure(&error, &format!("{} is still open", held.ticket)),
            },
        };
        match ended {
            Ended::Taken => {
                let dropped = self.trees.drop_saved(&held.ticket).err();
                let reset = self.free(&held, req.pid);
                brief::closed(&held.ticket, &held.tree, &reason, &title, dropped, reset)
            }
            Ended::AlreadyClosed => {
                let dropped = self.trees.drop_saved(&held.ticket).err();
                let reset = self.free(&held, req.pid);
                if let Some(error) = dropped {
                    eprintln!(
                        "ignite: the saved branch of {} remains: {error}",
                        held.ticket
                    );
                }
                brief::already_closed(&held.ticket, &held.tree, &title, reset)
            }
            // The ticket stays open for whoever works it next, so its work is saved, not
            // dropped.
            Ended::NotHeld => match self.trees.save(&held.tree, &held.ticket) {
                Ok(saved) => {
                    let reset = self.free(&held, req.pid);
                    brief::not_held(&held.ticket, &held.tree, &saved, &title, reset)
                }
                Err(error) => failure(&error, &format!("{} not saved", held.tree)),
            },
        }
    }

    /// The refusal of a close whose tree holds commits the integration branch lacks. A close
    /// resets the tree and deletes the ticket's saved branch, so it would delete them.
    ///
    /// On 2026-12-10 a worker resumed a regression ticket whose saved branch held an earlier
    /// worker's fix. Its checks passed in the tree, so it closed the ticket as "already fixed by"
    /// that commit, which had never landed. The close deleted the fix, the next tip failed the
    /// same checks, and the stall lasted until another worker landed the fix again.
    ///
    /// When the commits cannot be read, the close goes ahead as it did before this check.
    fn refuse_unlanded(&self, held: &Held) -> Option<Reply> {
        let commits = self.trees.unlanded(&held.tree).ok()?;
        if commits.is_empty() {
            return None;
        }
        let ticket = &held.ticket;
        Some(Reply::text(
            Exit::Conflict,
            format!(
                "refused  {} holds {} commit(s) that the integration branch lacks: {}. Closing \
                 {ticket} would delete them. If they fix {ticket}, run `ignite land`; if they are \
                 not needed, run `ignite close -m \"<reason>\" --discard`.",
                held.tree,
                commits.len(),
                commits.join("; ")
            ),
        ))
    }

    /// What the hub's refusal of a release or close means, when it only means that the hub no
    /// longer holds the ticket for the session. Any other refusal is `None`, and the session
    /// keeps the ticket.
    fn refused_as_not_held(&self, held: &Held, error: &Error) -> Option<Ended> {
        if !matches!(error, Error::Conflict(_)) {
            return None;
        }
        match self.at_hub(&held.ticket, &held.session) {
            AtHub::Closed => Some(Ended::AlreadyClosed),
            AtHub::Lost => Some(Ended::NotHeld),
            AtHub::Held | AtHub::Away | AtHub::Unknown => None,
        }
    }

    /// What the hub says of `ticket`, which this machine holds for `session`.
    pub(super) fn at_hub(&self, ticket: &TicketId, session: &SessionId) -> AtHub {
        match self.desk.detail(ticket) {
            Err(_) => AtHub::Unknown,
            Ok(detail) if detail.ticket.status == Status::Closed => AtHub::Closed,
            Ok(detail) if detail.ticket.assignee.as_deref() == Some(session.as_str()) => {
                AtHub::Held
            }
            Ok(detail) if awaits_return(&detail.ticket, session) => AtHub::Away,
            Ok(_) => AtHub::Lost,
        }
    }

    /// Frees the trees of held tickets that the hub no longer holds for their session: closed
    /// by hand (`ignite ticket close`), or reopened or reassigned at the hub, none of which tells
    /// the daemon. A tree that a previous daemon leased (`at` unknown) is freed only when its
    /// ticket is closed, because it may be a waiting `ignite start`'s tree that the session has
    /// not claimed yet. The tree's work is saved first, like a release; if the save fails the
    /// ticket stays held and the next tick tries again.
    pub(super) fn free_lost_tickets(&self) {
        let held: Vec<Held> = lock(&self.state).held.values().cloned().collect();
        for held in held {
            let gone = match self.at_hub(&held.ticket, &held.session) {
                AtHub::Closed => "closed",
                AtHub::Lost if held.at.is_some() => "no longer held",
                AtHub::Lost | AtHub::Held | AtHub::Away | AtHub::Unknown => continue,
            };
            if let Err(error) = self.free_saved(&held) {
                eprintln!("ignite: {} is {gone} but {error}", held.ticket);
            }
        }
    }

    /// Saves the work of `session`'s tree for `ticket` and frees the tree, for a ticket the hub
    /// gave to someone else, closed or saw changed while this machine was away (see
    /// `ignite_core::protocol::returning`). Returns the saved branch, or `None` when the session
    /// holds no tree for the ticket. A failed save keeps the tree, and is the error.
    pub fn free_lost(&self, session: &SessionId, ticket: &TicketId) -> Result<Option<String>> {
        self.forget_released();
        let held = {
            let state = lock(&self.state);
            let found = state
                .held
                .values()
                .find(|h| &h.session == session && &h.ticket == ticket);
            found.cloned()
        };
        let Some(held) = held else {
            return Ok(None);
        };
        let saved = self.trees.save(&held.tree, &held.ticket)?;
        if let Some(error) = self.free(&held, None) {
            eprintln!("ignite: {} not reset: {error}", held.tree);
        }
        Ok(Some(saved.branch))
    }

    /// Saves a tree's work and frees it, for a ticket nobody on this machine holds any more.
    /// A failed save keeps the ticket held.
    pub(super) fn free_saved(&self, held: &Held) -> std::result::Result<(), String> {
        if let Err(error) = self.trees.save(&held.tree, &held.ticket) {
            return Err(format!("{} not saved: {error}", held.tree));
        }
        match self.free(held, None) {
            Some(error) => Err(format!("{} not reset: {error}", held.tree)),
            None => Ok(()),
        }
    }

    /// Forgets a held ticket and resets its tree; returns the reset's failure, if any.
    pub(super) fn free(&self, held: &Held, caller: Option<u32>) -> Option<Error> {
        {
            let mut state = lock(&self.state);
            state.held.remove(&held.tree);
            state.dirty.remove(&held.ticket);
        }
        let _ = shown::clear(&lock(&self.db), held.tree.as_str());
        self.forget_activity(&held.tree);
        self.reset_tree(&held.tree, caller).err()
    }

    /// Resets and frees a tree. A failure is remembered so that [`Claims::tick`] retries it:
    /// the tree is then leased to a ticket that nothing on this machine holds any more.
    pub(super) fn reset_tree(&self, tree: &TreeId, caller: Option<u32>) -> Result<()> {
        let result = self.trees.reset(tree, caller);
        let mut state = lock(&self.state);
        if result.is_err() {
            state.reset_failed.insert(tree.clone());
        } else {
            state.reset_failed.remove(tree);
        }
        result
    }

    /// Retries the reset of every tree whose reset failed earlier.
    pub(super) fn retry_failed_resets(&self) {
        let failed: Vec<TreeId> = lock(&self.state).reset_failed.iter().cloned().collect();
        for tree in failed {
            let still_held = lock(&self.state).held.contains_key(&tree);
            if still_held {
                lock(&self.state).reset_failed.remove(&tree);
            } else if let Err(error) = self.reset_tree(&tree, None) {
                eprintln!("ignite: tree {tree} is still not reset: {error}");
            }
        }
    }

    /// Drops the held tickets whose tree is no longer leased to the same session. A landing
    /// frees its ticket's tree through the build trees, not through this module, so the entry
    /// would otherwise outlive the lease: it would still answer for the tree's path, and the
    /// stall check would try to release a ticket that is already closed.
    pub(super) fn forget_released(&self) {
        let trees: Vec<(TreeId, SessionId)> = lock(&self.state)
            .held
            .values()
            .map(|h| (h.tree.clone(), h.session.clone()))
            .collect();
        for (tree, session) in trees {
            let row = tree_rows::get(&lock(&self.db), tree.as_str());
            // A row that cannot be read, or that does not exist, proves nothing, so the entry
            // stays.
            let Ok(Some(row)) = row else { continue };
            let leased = row.state == tree_rows::State::Leased.as_str()
                && row.session.as_deref() == Some(session.as_str());
            if !leased {
                let mut state = lock(&self.state);
                if let Some(held) = state.held.remove(&tree) {
                    state.dirty.remove(&held.ticket);
                }
                drop(state);
                let _ = shown::clear(&lock(&self.db), tree.as_str());
                self.forget_activity(&tree);
            }
        }
    }
}

/// `ignite release`: saves the tree's work, gives the ticket back and frees its tree.
pub struct ReleaseVerb(pub Arc<Claims>);

impl Verb for ReleaseVerb {
    fn name(&self) -> &'static str {
        "release"
    }

    fn run(&self, ctx: &Context, req: &Request) -> Reply {
        self.0.release(ctx, req)
    }
}

/// `ignite close`: closes a ticket that needs no landing and frees its tree.
pub struct CloseVerb(pub Arc<Claims>);

impl Verb for CloseVerb {
    fn name(&self) -> &'static str {
        "close"
    }

    fn run(&self, ctx: &Context, req: &Request) -> Reply {
        self.0.close(ctx, req)
    }
}

/// Turns the `--needs` value of `ignite release` into what the hub records. A name in
/// `[capabilities]` becomes its `needs:<name>` label, so the ticket is never offered to a
/// machine that lacks the capability. `person`, an operating system and a configured machine's
/// name pass through unchanged. Any other name is refused with the known capabilities, because
/// the hub would otherwise pin the ticket to a machine that does not exist.
fn resolve_needs(
    config: &ignite_core::config::Config,
    needs: Option<String>,
) -> std::result::Result<Option<String>, Reply> {
    let Some(raw) = needs else { return Ok(None) };
    let name = raw.trim();
    if config.capabilities.declares(name) {
        return Ok(Some(ignite_core::needs::Capability::new(name).label()));
    }
    let is_os = serde_json::from_value::<ignite_core::config::Os>(serde_json::Value::String(
        name.to_owned(),
    ))
    .is_ok();
    if name == super::NEEDS_PERSON || is_os || config.machine.contains_key(name) {
        return Ok(Some(raw));
    }
    let known: Vec<&str> = config
        .capabilities
        .names
        .keys()
        .map(String::as_str)
        .collect();
    Err(super::parse::usage(&format!(
        "--needs {name} is not a capability, an operating system or a machine; \
         the capabilities are: {}",
        known.join(", ")
    )))
}

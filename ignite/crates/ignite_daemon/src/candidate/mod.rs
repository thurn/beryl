//! `ignite candidate <commit>`: has every regression check passed at this commit on this
//! machine's platform?
//!
//! `ignite test` and `ignite check` run in a ticket's tree and choose checks by score, and a tip
//! round runs only the checks whose inputs changed, as part of moving `master`. A release needs
//! a plain answer for one commit, so this verb fetches the commit, then lists and runs every
//! regression family that applies to the platform there with the tip round's machinery (see
//! `crate::tip::run_whole`): leased landing trees, batches cut by recorded cost and claimed from
//! the hub, and stored results reused. Its builds and runs ask for cores in the `batch` class.
//! Each lease it takes leaves more landing trees free than a tip round's does (see
//! `CheckTipWork::candidate_keep_free`), and waits for one without a time limit, so that it
//! never keeps a tip round from leasing the tree it needs to move `master`.
//!
//! It runs in a verb process of its own, like a tip round, so a restart of the daemon does not
//! cut it off (see `crate::verbproc`). It ends with one [`CandidateVerdict`], which it prints
//! and sends to the hub. A hub that does not store verdicts yet answers 404, and the verdict is
//! then only printed.
//!
//! The exit code says the outcome: 0 for a pass, 2 for a failed check or an incomplete run,
//! and 4 when the hub cannot be reached.

mod run;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use ignite_core::ids::Commit;
use ignite_core::protocol::Class;
use ignite_core::protocol::client::{Reply, Request};
use ignite_core::traits::{Error, Result};

use crate::server::{Context, Verb, error_reply};
use crate::tip::TipWork;

pub use run::{Sent, run};

/// The verb's name, as the client sends it.
pub const NAME: &str = "candidate";

/// The `candidate` verb, over landing trees as a tip round leases them.
pub struct CandidateVerb {
    /// Lists and runs the checks; its class is `batch`.
    pub work: Arc<dyn TipWork>,
    /// This machine's name in `ignite.toml`, which says its platform.
    pub host: String,
}

impl CandidateVerb {
    /// The commit the request names: a commit ID, or else a branch of the remote, read at its
    /// newest commit.
    fn commit(ctx: &Context, req: &Request) -> Result<Commit> {
        let [named] = req.args.as_slice() else {
            return Err(Error::Invalid(format!("`{NAME}` takes one commit")));
        };
        match Commit::new(named) {
            Ok(commit) => Ok(commit),
            Err(_) => ctx.git.tip(named),
        }
    }
}

impl Verb for CandidateVerb {
    fn name(&self) -> &str {
        NAME
    }

    fn run(&self, ctx: &Context, req: &Request) -> Reply {
        crate::steps::set_class(Class::Batch);
        let commit = match Self::commit(ctx, req) {
            Ok(commit) => commit,
            Err(error) => return error_reply(&error),
        };
        match run(ctx, &self.work, &self.host, &commit) {
            Ok((verdict, sent)) => run::reply(&verdict, &sent),
            Err(error) => error_reply(&error),
        }
    }

    /// It leases landing trees of its own and acts on no session's tree.
    fn needs_the_tree_lease(&self) -> bool {
        false
    }

    fn waits_for_a_held_tree(&self) -> bool {
        false
    }
}

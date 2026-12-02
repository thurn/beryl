//! Pushing the work in a git bundle file to a remote ref, for a worker that cannot push the
//! ref itself and sends its saved work as a bundle instead.
//!
//! The bundle must hold exactly one head, and every commit it needs but does not carry (its
//! prerequisites) must already be in the repository. Its objects are added to the repository
//! with `git bundle unbundle`, which changes no ref there, and its head is then pushed, forced,
//! to the remote ref: the ref holds one ticket's saved work, which a rebase may have rewritten.

use std::path::Path;

use ignite_core::ids::Commit;
use ignite_core::refname;
use ignite_core::traits::{Error, Result};

use crate::cmd;

/// Adds the objects of `bundle` to `repo` and pushes its one head to `branch` on `remote`,
/// replacing what the branch held, and returns the commit pushed. A bundle git cannot read,
/// one whose prerequisites `repo` lacks or one with other than one head is [`Error::Invalid`];
/// a push the remote refuses is [`Error::Conflict`]; a remote that cannot be reached is
/// [`Error::Unreachable`].
pub fn push(repo: &Path, bundle: &Path, remote: &str, branch: &str) -> Result<Commit> {
    let bundle = bundle.as_os_str();
    let mut verify = cmd::git(repo, ["bundle", "verify", "--quiet"]);
    verify.arg(bundle);
    let out = cmd::output(&mut verify)?;
    if !out.status.success() {
        return Err(Error::Invalid(cmd::failure(&verify, &out)));
    }
    let mut list = cmd::git(repo, ["bundle", "list-heads"]);
    list.arg(bundle);
    let heads = cmd::checked(&mut list)?;
    let mut commits: Vec<&str> = heads
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    commits.dedup();
    let [head] = commits[..] else {
        return Err(Error::Invalid(format!(
            "the bundle must hold one head, not {}",
            commits.len()
        )));
    };
    let commit = cmd::commit(head)?;
    let mut unbundle = cmd::git(repo, ["bundle", "unbundle"]);
    unbundle.arg(bundle);
    cmd::checked(&mut unbundle)?;
    let target = refname::remote_ref(branch);
    let refspec = format!("+{commit}:{target}");
    let mut push = cmd::git(repo, ["push", "--porcelain", remote, &refspec]);
    let out = cmd::output(&mut push)?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let line = stdout.lines().find(|line| {
        line.split('\t')
            .nth(1)
            .and_then(|refs| refs.split_once(':'))
            .is_some_and(|(_, to)| to == target)
    });
    match line {
        Some(line) if line.starts_with('!') => Err(Error::Conflict(format!(
            "the remote refused {branch}: {}",
            line.split('\t').nth(2).unwrap_or(line)
        ))),
        Some(_) if out.status.success() => Ok(commit),
        _ => Err(Error::Unreachable(cmd::failure(&push, &out))),
    }
}

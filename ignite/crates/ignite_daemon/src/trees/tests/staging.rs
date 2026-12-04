//! Commits that other landings put on the integration branch, for tests of a landing over real
//! git.

use ignite_core::ids::Commit;

use super::{Fixture, commit_all, git, write};

impl Fixture {
    /// Lands `changes` on the remote's `main` as another landing would, fetches them into the
    /// main checkout, and returns the new tip. `tip()` answers it from then on.
    pub(crate) fn land_other(&mut self, changes: &[(&str, &str)], message: &str) -> Commit {
        for (path, text) in changes {
            write(&self.seed, path, text);
        }
        let commit = commit_all(&self.seed, message);
        git(&self.seed, &["push", "--quiet", "origin", "main"]);
        git(&self.repo, &["fetch", "--quiet", "origin"]);
        self.commits.push(commit.clone());
        commit
    }
}

impl Fixture {
    /// Commits `changes` in the tree at `path`, on the branch it has checked out, and returns
    /// the new commit.
    pub(crate) fn edit(path: &std::path::Path, changes: &[(&str, &str)], message: &str) -> Commit {
        for (file, text) in changes {
            write(path, file, text);
        }
        commit_all(path, message)
    }
}

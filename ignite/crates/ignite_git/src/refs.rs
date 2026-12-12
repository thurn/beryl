//! Reading and fetching refs: a remote branch's tip, a tree's HEAD, commits between two points.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::Stdio;

use ignite_core::ids::Commit;
use ignite_core::refname;
use ignite_core::traits::{Error, Result};

use crate::cmd;

/// The web URL of the GitHub repository this remote pushes to, if it has one.
pub fn github_repository(repo: &Path, remote: &str) -> Option<String> {
    let url = cmd::run(repo, ["remote", "get-url", "--push", "--", remote]).ok()?;
    github_web_url(url.trim())
}

fn github_web_url(url: &str) -> Option<String> {
    let path = if let Some((scheme, rest)) = url.split_once("://") {
        if !matches!(scheme, "https" | "http" | "ssh" | "git") {
            return None;
        }
        let (authority, path) = rest.split_once('/')?;
        let host = authority.rsplit('@').next()?;
        if !(host.eq_ignore_ascii_case("github.com")
            || scheme == "ssh" && host.eq_ignore_ascii_case("ssh.github.com:443"))
        {
            return None;
        }
        path
    } else {
        let (host, path) = url.split_once(':')?;
        if !host.eq_ignore_ascii_case("git@github.com") {
            return None;
        }
        path
    };
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    let valid = |part: &str| {
        !part.is_empty()
            && part != "."
            && part != ".."
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    };
    (valid(owner) && valid(name)).then(|| format!("https://github.com/{path}"))
}

/// Fetches `branch` from `remote` and returns its newest commit. `branch` is a branch name or a
/// full ref name such as `refs/ignite/staging` ([`refname`]).
///
/// The fetch updates the remote-tracking ref ([`refname::tracking_ref`]), so the commit's
/// objects are present for a later rebase or checkout. A ref the remote does not have is
/// [`Error::NotFound`]; any other failed fetch is [`Error::Unreachable`].
pub fn remote_tip(repo: &Path, remote: &str, branch: &str) -> Result<Commit> {
    let tracking = refname::tracking_ref(remote, branch);
    let refspec = format!("+{}:{tracking}", refname::remote_ref(branch));
    let mut attempt = 0;
    loop {
        let mut fetch = cmd::git(repo, ["fetch", "--quiet", "--no-tags", remote, &refspec]);
        let out = cmd::output(&mut fetch)?;
        if out.status.success() {
            break;
        }
        let message = cmd::failure(&fetch, &out);
        let stderr = String::from_utf8_lossy(&out.stderr);
        if stderr.contains("couldn't find remote ref") {
            return Err(Error::NotFound(message));
        }
        if is_lock_contention(&stderr) {
            // Another fetch in this checkout holds a ref or `FETCH_HEAD` lock. It is not a
            // network failure, and it clears in moments, so wait and try again.
            attempt += 1;
            if attempt >= LOCK_TRIES {
                return Err(Error::Io(message));
            }
            std::thread::sleep(LOCK_PAUSE * attempt);
            continue;
        }
        return Err(Error::Unreachable(message));
    }
    cached_tip(repo, remote, branch)
}

/// Makes `commit`'s objects present in `repo`: nothing when they already are, else a fetch of
/// the commit itself from `remote`. A commit the remote does not have, or a failed fetch, is
/// [`Error::Unreachable`].
pub fn fetch_commit(repo: &Path, remote: &str, commit: &Commit) -> Result<()> {
    let mut exists = cmd::git(repo, ["cat-file", "-e", &format!("{commit}^{{commit}}")]);
    if cmd::output(&mut exists)?.status.success() {
        return Ok(());
    }
    let mut fetch = cmd::git(
        repo,
        ["fetch", "--quiet", "--no-tags", remote, commit.as_str()],
    );
    let out = cmd::output(&mut fetch)?;
    if out.status.success() {
        Ok(())
    } else {
        Err(Error::Unreachable(cmd::failure(&fetch, &out)))
    }
}

/// How many times a fetch that hit a lock held by another git process is tried, and how long
/// the first pause is (each further pause is one pause longer).
const LOCK_TRIES: u32 = 6;
const LOCK_PAUSE: std::time::Duration = std::time::Duration::from_millis(150);

/// Whether a failed git command's error output says another git process holds a lock:
/// `cannot lock ref '...'` or `Unable to create '....lock': File exists`.
fn is_lock_contention(stderr: &str) -> bool {
    stderr.contains("cannot lock ref")
        || (stderr.contains("Unable to create") && stderr.contains(".lock"))
}

/// The newest commit of `branch` as of the last fetch, without contacting the remote: what its
/// remote-tracking ref ([`refname::tracking_ref`]) holds. A ref never fetched is
/// [`Error::NotFound`].
pub fn cached_tip(repo: &Path, remote: &str, branch: &str) -> Result<Commit> {
    let tracking = refname::tracking_ref(remote, branch);
    let mut parse = cmd::git(
        repo,
        ["rev-parse", "--verify", &format!("{tracking}^{{commit}}")],
    );
    let out = cmd::output(&mut parse)?;
    if !out.status.success() {
        return Err(Error::NotFound(format!("{tracking} was never fetched")));
    }
    cmd::commit(String::from_utf8_lossy(&out.stdout).trim())
}

/// The commit the local ref `name` points at, or `None` when there is no such ref.
pub fn local_ref(repo: &Path, name: &str) -> Result<Option<Commit>> {
    let mut parse = cmd::git(
        repo,
        [
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{name}^{{commit}}"),
        ],
    );
    let out = cmd::output(&mut parse)?;
    if !out.status.success() {
        return Ok(None);
    }
    cmd::commit(String::from_utf8_lossy(&out.stdout).trim()).map(Some)
}

/// Points the local ref `name` at `commit`, in the repository `tree` belongs to.
pub fn set_local_ref(tree: &Path, name: &str, commit: &Commit) -> Result<()> {
    cmd::run(tree, ["update-ref", name, commit.as_str()]).map(|_| ())
}

/// The commit a tree has checked out.
pub fn head(tree: &Path) -> Result<Commit> {
    cmd::commit(&cmd::run(tree, ["rev-parse", "--verify", "HEAD^{commit}"])?)
}

/// The branch a tree has checked out, or `None` for a detached `HEAD`.
pub fn branch(tree: &Path) -> Result<Option<String>> {
    let mut command = cmd::git(tree, ["symbolic-ref", "--quiet", "--short", "HEAD"]);
    let out = cmd::output(&mut command)?;
    if out.status.success() {
        Ok(Some(String::from_utf8_lossy(&out.stdout).trim().to_owned()))
    } else {
        Ok(None)
    }
}

/// The `(remote, merge)` upstream configured for `local_branch`, or `None` when either
/// `branch.<local_branch>.remote` or `branch.<local_branch>.merge` is unset.
pub fn branch_upstream(repo: &Path, local_branch: &str) -> Result<Option<(String, String)>> {
    let Some(remote) = config_get(repo, &format!("branch.{local_branch}.remote"))? else {
        return Ok(None);
    };
    let Some(merge) = config_get(repo, &format!("branch.{local_branch}.merge"))? else {
        return Ok(None);
    };
    Ok(Some((remote, merge)))
}

/// Reads one git config key, returning `Ok(None)` when the key is absent (exit status 1).
pub(crate) fn config_get(repo: &Path, key: &str) -> Result<Option<String>> {
    let mut command = cmd::git(repo, ["config", "--get", key]);
    let out = cmd::output(&mut command)?;
    match out.status.code() {
        Some(0) => Ok(Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())),
        Some(1) => Ok(None),
        _ => Err(Error::Io(cmd::failure(&command, &out))),
    }
}

/// `commit` and its first-parent ancestors, newest first, at most `count` of them. A shallow
/// clone gives only the ones it holds.
pub fn first_parents(repo: &Path, commit: &Commit, count: usize) -> Result<Vec<Commit>> {
    let count = format!("--max-count={count}");
    cmd::run(
        repo,
        ["rev-list", "--first-parent", &count, commit.as_str()],
    )?
    .lines()
    .map(cmd::commit)
    .collect()
}

/// The commits after `from` up to and including `to`, oldest first.
pub fn commits_between(repo: &Path, from: &Commit, to: &Commit) -> Result<Vec<Commit>> {
    let range = format!("{from}..{to}");
    cmd::run(repo, ["rev-list", "--reverse", &range])?
        .lines()
        .map(cmd::commit)
        .collect()
}

/// The stable patch IDs of the commits after `base` up to and including `head`: `git log -p`
/// of the range piped into `git patch-id --stable`, which prints one `<patch id> <commit>` line
/// for each commit that changes something.
pub fn patch_ids(repo: &Path, base: &Commit, head: &Commit) -> Result<BTreeSet<String>> {
    let range = format!("{base}..{head}");
    let log = cmd::run(
        repo,
        [
            "log",
            "--no-color",
            "--no-ext-diff",
            "--patch",
            "--format=commit %H",
            &range,
        ],
    )?;
    let mut command = cmd::git(repo, ["patch-id", "--stable"]);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| Error::Io(format!("cannot run git: {error}")))?;
    let mut stdin = child.stdin.take();
    // Write from another thread so that git's output never fills its pipe while it waits for
    // more input.
    let writer = std::thread::spawn(move || {
        stdin
            .as_mut()
            .map_or(Ok(()), |stdin| stdin.write_all(log.as_bytes()))
    });
    let out = child
        .wait_with_output()
        .map_err(|error| Error::Io(format!("cannot run git: {error}")))?;
    let written = writer
        .join()
        .unwrap_or_else(|_| Err(std::io::Error::other("the writer panicked")));
    if !out.status.success() {
        return Err(Error::Io(cmd::failure(&command, &out)));
    }
    written.map_err(|error| Error::Io(format!("cannot write to git patch-id: {error}")))?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
        .collect())
}

/// How many commits either of `a` and `b` has that the other lacks (`git rev-list a...b`).
/// A build at `a` reused at `b` recompiles what those commits changed, in whichever direction.
pub fn commits_apart(repo: &Path, a: &Commit, b: &Commit) -> Result<usize> {
    let range = format!("{a}...{b}");
    let out = cmd::run(repo, ["rev-list", "--count", &range])?;
    out.trim()
        .parse()
        .map_err(|_| Error::Io(format!("git rev-list --count {range} printed {out:?}")))
}

/// The commits the checkout at `tree` holds that `base` (a ref such as the integration branch's
/// remote-tracking ref) lacks, oldest first, each as its short hash and subject line.
pub fn unlanded(tree: &Path, base: &str) -> Result<Vec<String>> {
    let range = format!("{base}..HEAD");
    Ok(
        cmd::run(tree, ["log", "--reverse", "--format=%h %s", &range])?
            .lines()
            .map(str::to_owned)
            .collect(),
    )
}

/// The subject lines of the commits after `from` up to and including `to`, oldest first.
pub fn subjects_between(repo: &Path, from: &Commit, to: &Commit) -> Result<Vec<String>> {
    let range = format!("{from}..{to}");
    Ok(cmd::run(repo, ["log", "--reverse", "--format=%s", &range])?
        .lines()
        .map(str::to_owned)
        .collect())
}

/// The commits among `tip` and its last `limit` ancestors whose message contains `needle`,
/// oldest first, each with its subject line.
pub fn commits_matching(
    repo: &Path,
    tip: &Commit,
    limit: usize,
    needle: &str,
) -> Result<Vec<(Commit, String)>> {
    let max_count = format!("--max-count={limit}");
    let grep = format!("--grep={needle}");
    let out = cmd::run(
        repo,
        [
            "log",
            "--reverse",
            &max_count,
            "--fixed-strings",
            &grep,
            "--format=%H%x00%s",
            tip.as_str(),
        ],
    )?;
    let mut commits = Vec::new();
    for line in out.lines() {
        let Some((hash, subject)) = line.split_once('\0') else {
            continue;
        };
        commits.push((cmd::commit(hash)?, subject.to_owned()));
    }
    Ok(commits)
}

/// The first line of `commit`'s message.
pub fn subject(repo: &Path, commit: &Commit) -> Result<String> {
    Ok(
        cmd::run(repo, ["log", "-1", "--format=%s", commit.as_str()])?
            .trim_end()
            .to_owned(),
    )
}

/// Whether `ancestor` is `descendant` or one of its ancestors (`git merge-base --is-ancestor`).
///
/// Exit status 0 means yes and 1 means no. A commit this repository does
/// not have cannot be in the history of one it has fetched, so an unknown `ancestor` is "no".
/// Any other failure is an error.
pub fn is_ancestor(repo: &Path, ancestor: &Commit, descendant: &Commit) -> Result<bool> {
    let mut command = cmd::git(
        repo,
        [
            "merge-base",
            "--is-ancestor",
            ancestor.as_str(),
            descendant.as_str(),
        ],
    );
    let out = cmd::output(&mut command)?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ if String::from_utf8_lossy(&out.stderr).contains("Not a valid commit name") => Ok(false),
        _ => Err(Error::Io(cmd::failure(&command, &out))),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::process::Command;

    use super::*;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    #[test]
    fn github_repository_uses_the_push_url_without_credentials() {
        let dir = ignite_core::test_files::temp_dir();
        git(&dir, &["init"]);
        git(
            &dir,
            &["remote", "add", "origin", "https://example.com/mirror"],
        );
        assert_eq!(github_repository(&dir, "origin"), None);
        for url in [
            "https://user:token@github.com/octocat/project.git",
            "git@github.com:octocat/project.git",
            "ssh://git@ssh.github.com:443/octocat/project.git",
        ] {
            git(&dir, &["remote", "set-url", "--push", "origin", url]);
            assert_eq!(
                github_repository(&dir, "origin").as_deref(),
                Some("https://github.com/octocat/project"),
            );
        }
    }

    #[test]
    fn lock_errors_are_told_from_network_errors() {
        assert!(is_lock_contention(
            "error: cannot lock ref 'refs/remotes/origin/staging': is at abc but expected def"
        ));
        assert!(is_lock_contention(
            "fatal: Unable to create '/r/.git/FETCH_HEAD.lock': File exists."
        ));
        assert!(!is_lock_contention(
            "fatal: unable to access 'https://x/': Could not resolve host"
        ));
    }

    #[test]
    fn an_ancestor_is_found_and_a_side_branch_or_unknown_commit_is_not() {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-git-ancestor-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "--quiet", "-b", "main"]);
        git(&dir, &["commit", "--quiet", "--allow-empty", "-m", "one"]);
        let one = Commit::new(git(&dir, &["rev-parse", "HEAD"])).unwrap();
        git(&dir, &["commit", "--quiet", "--allow-empty", "-m", "two"]);
        let two = Commit::new(git(&dir, &["rev-parse", "HEAD"])).unwrap();
        git(&dir, &["switch", "--quiet", "-c", "side", one.as_str()]);
        git(&dir, &["commit", "--quiet", "--allow-empty", "-m", "side"]);
        let side = Commit::new(git(&dir, &["rev-parse", "HEAD"])).unwrap();
        let unknown = Commit::new("1234567890abcdef1234567890abcdef12345678").unwrap();

        assert!(is_ancestor(&dir, &one, &two).unwrap());
        assert!(is_ancestor(&dir, &two, &two).unwrap());
        assert!(!is_ancestor(&dir, &two, &one).unwrap());
        assert!(!is_ancestor(&dir, &side, &two).unwrap());
        assert!(!is_ancestor(&dir, &unknown, &two).unwrap());
        assert_eq!(branch_upstream(&dir, "main").unwrap(), None);
        git(&dir, &["config", "branch.main.remote", "origin"]);
        git(&dir, &["config", "branch.main.merge", "refs/heads/main"]);
        assert_eq!(
            branch_upstream(&dir, "main").unwrap(),
            Some(("origin".to_owned(), "refs/heads/main".to_owned()))
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn commits_matching_returns_matched_commits_oldest_first() {
        let dir = ignite_core::test_files::temp_dir()
            .join(format!("ignite-git-matching-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "--quiet", "-b", "main"]);
        git(
            &dir,
            &[
                "commit",
                "--quiet",
                "--allow-empty",
                "-m",
                "first\n\nTrailer: a",
            ],
        );
        let first = Commit::new(git(&dir, &["rev-parse", "HEAD"])).unwrap();
        git(
            &dir,
            &[
                "commit",
                "--quiet",
                "--allow-empty",
                "-m",
                "other\n\nTrailer: b",
            ],
        );
        git(
            &dir,
            &[
                "commit",
                "--quiet",
                "--allow-empty",
                "-m",
                "second\n\nTrailer: a",
            ],
        );
        let second = Commit::new(git(&dir, &["rev-parse", "HEAD"])).unwrap();

        let matched = commits_matching(&dir, &second, 10, "Trailer: a").unwrap();
        assert_eq!(
            matched,
            vec![(first, "first".to_owned()), (second, "second".to_owned())]
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

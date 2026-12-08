//! Finds cloud build packs by checking nearby commits and the mirror's recent publications.

use std::collections::HashSet;
use std::path::Path;
use std::process::{Command, Stdio};

use ignite_core::ids::Commit;
use ignite_git::refs;

/// How many first-parent ancestors of the leased commit are tried for a pack after the commit
/// itself: the fleet machine packs a green commit about every 10 minutes, so a pack this many
/// commits back still leaves little to build.
pub(super) const ANCESTORS: usize = 30;

/// A pack the mirror holds.
#[derive(Debug)]
pub(super) struct Found {
    pub(super) commit: Commit,
    /// How many first-parent commits before the commit searched from it is.
    pub(super) behind: usize,
    /// Each part's object name and size, in order.
    pub(super) parts: Vec<(String, u64)>,
}

/// The pack name of `commit`.
pub(super) fn name(commit: &Commit) -> String {
    format!("cloud-target-{commit}.tar.zst")
}

/// Reads one address of the mirror, `None` when it has nothing there: [`fetch`] in the daemon,
/// a fake mirror in a test.
pub(super) type Fetch<'a> = dyn Fn(&str) -> Option<String> + 'a;

/// The pack of `from` or of its nearest first-parent ancestor, at most [`ANCESTORS`] back, that
/// the mirror at `url` holds. The search stops before `until`, so a pack found is newer than it.
pub(super) fn find(
    url: &str,
    checkout: &Path,
    from: &Commit,
    until: Option<&Commit>,
    fetch: &Fetch<'_>,
) -> Result<Option<Found>, String> {
    let commits = refs::first_parents(checkout, from, ANCESTORS + 1).map_err(|e| e.to_string())?;
    for (behind, commit) in commits.into_iter().enumerate() {
        if Some(&commit) == until {
            break;
        }
        if let Some(found) = read_pack(url, commit, behind, fetch)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// The mirror's optional list of recent target packs, with one full commit hash per line.
pub(super) const RECENT: &str = "cloud-target-recent-v1.txt";

/// Keep the checkout walk and the number of individual pack lookups bounded independently.
const HISTORY: usize = 1024;
const RECENT_PACKS: usize = 16;

/// Packs beyond the nearby search window, ordered by their distance along `from`'s first
/// parents. The published list is only a hint. Missing entries and invalid part lists are
/// skipped, and entries off the first-parent line never trigger a pack request.
pub(super) fn recent<'a>(
    url: &'a str,
    checkout: &Path,
    from: &Commit,
    until: Option<&Commit>,
    fetch: &'a Fetch<'a>,
) -> impl Iterator<Item = Found> + 'a {
    let mut commits = refs::first_parents(checkout, from, HISTORY + 1).unwrap_or_default();
    if let Some(stop) = commits.iter().position(|commit| Some(commit) == until) {
        commits.truncate(stop);
    }
    let published: HashSet<Commit> = if commits.len() > ANCESTORS + 1 {
        fetch(&format!("{url}/{RECENT}"))
            .unwrap_or_default()
            .lines()
            .take(RECENT_PACKS)
            .filter_map(|line| Commit::new(line).ok())
            .collect()
    } else {
        HashSet::new()
    };
    commits
        .into_iter()
        .enumerate()
        .skip(ANCESTORS + 1)
        .filter_map(move |(behind, commit)| {
            if !published.contains(&commit) {
                return None;
            }
            read_pack(url, commit, behind, fetch).ok().flatten()
        })
}

fn read_pack(
    url: &str,
    commit: Commit,
    behind: usize,
    fetch: &Fetch<'_>,
) -> Result<Option<Found>, String> {
    let name = name(&commit);
    let Some(index) = fetch(&format!("{url}/{name}.parts")) else {
        return Ok(None);
    };
    let parts = parse_index(&name, &index)?;
    Ok(Some(Found {
        commit,
        behind,
        parts,
    }))
}

/// The text at `url`, or `None` when `curl` cannot fetch it.
pub fn fetch(url: &str) -> Option<String> {
    let out = Command::new("curl")
        .args(["-fsS", "--retry", "2", url])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The parts that the index of the pack `name` lists, each `<object name> <bytes>`.
fn parse_index(name: &str, index: &str) -> Result<Vec<(String, u64)>, String> {
    let prefix = format!("{name}.part-");
    let parts: Vec<(String, u64)> = index
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (part, bytes) = line
                .trim()
                .split_once(' ')
                .ok_or_else(|| format!("the index of {name} has the line {line:?}"))?;
            let ok = part.strip_prefix(&prefix).is_some_and(|rest| {
                !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric())
            });
            if !ok {
                return Err(format!("the index of {name} names the part {part:?}"));
            }
            let bytes = bytes
                .trim()
                .parse()
                .map_err(|_| format!("the index of {name} gives {part} the size {bytes:?}"))?;
            Ok((part.to_owned(), bytes))
        })
        .collect::<Result<_, _>>()?;
    if parts.is_empty() {
        return Err(format!("the index of {name} lists no parts"));
    }
    Ok(parts)
}

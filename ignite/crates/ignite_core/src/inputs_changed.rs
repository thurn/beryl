//! [`ChangedPaths`]: the paths a change touches, indexed once so that a pattern can be tested
//! against all of them without visiting each one.
//!
//! The gate once tested every listed check's name and own inputs, and every family's patterns,
//! against the whole list of changed paths, one path at a time, so its planning grew with the
//! number of checks times the number of changed files. For the project's rename (3,443 files)
//! against the 156,838 listed interface checks, that took 2.1 s of a single thread on a fast
//! machine for the check names alone. With the paths indexed, a literal path or directory costs a
//! binary search, and a glob is tested only against the changed paths below its literal leading
//! directories or holding its rarest literal segment.

use std::collections::{BTreeSet, HashMap};
use std::sync::Mutex;

use super::{count_matches, glob, has_wildcard};

/// The paths of a change, sorted, with the paths that hold each path segment.
#[derive(Debug, Default)]
pub struct ChangedPaths {
    /// Sorted and deduplicated.
    sorted: Vec<String>,
    /// For each segment of any path, the indexes in `sorted` of the paths that hold it.
    by_segment: HashMap<String, Vec<u32>>,
    /// Each glob already tested, with whether it named a changed path. Checks often share a
    /// glob, such as one fixture directory's `*.json`.
    globs: Mutex<HashMap<String, bool>>,
}

impl ChangedPaths {
    pub fn new(paths: &[String]) -> Self {
        let sorted: Vec<String> = paths
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let mut by_segment: HashMap<String, Vec<u32>> = HashMap::new();
        for (index, path) in sorted.iter().enumerate() {
            let segments: BTreeSet<&str> = path.split('/').collect();
            for segment in segments {
                let index = u32::try_from(index).unwrap_or(u32::MAX);
                by_segment
                    .entry(segment.to_owned())
                    .or_default()
                    .push(index);
            }
        }
        Self {
            sorted,
            by_segment,
            globs: Mutex::new(HashMap::new()),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.sorted.is_empty()
    }

    /// Whether `path` is one of the changed paths.
    pub fn contains(&self, path: &str) -> bool {
        self.sorted
            .binary_search_by(|p| p.as_str().cmp(path))
            .is_ok()
    }

    /// The changed paths below the directory `dir` (not `dir` itself), in order: every path
    /// for an empty `dir`, which names the checkout's root.
    pub fn below(&self, dir: &str) -> &[String] {
        if dir.is_empty() {
            return &self.sorted;
        }
        // The paths that start with `dir/` sort together, before those that start with `dir0`,
        // since `0` follows `/`.
        let first = self.sorted.partition_point(|p| p.as_str() < dir);
        let rest = &self.sorted[first..];
        let start = rest
            .partition_point(|p| p.starts_with(dir) && p.as_bytes().get(dir.len()) < Some(&b'/'));
        let rest = &rest[start..];
        let end = rest
            .partition_point(|p| p.starts_with(dir) && p.as_bytes().get(dir.len()) == Some(&b'/'));
        &rest[..end]
    }

    /// Whether `pattern` names a changed path or a directory that holds one: the same answer as
    /// `paths.iter().any(|p| path_matches(pattern, p))`.
    pub fn any_matches(&self, pattern: &str) -> bool {
        if let Some(dir) = pattern.strip_suffix("/**")
            && !has_wildcard(dir)
        {
            return self.holds_within(dir);
        }
        if !has_wildcard(pattern) {
            return self.holds_within(pattern.trim_end_matches('/'));
        }
        if let Some(&known) = self.globs.lock().unwrap().get(pattern) {
            return known;
        }
        let found = self.glob_matches(pattern);
        self.globs.lock().unwrap().insert(pattern.to_owned(), found);
        found
    }

    /// Whether any changed path is `name` itself or the part of `name` before a `:` or `/`, as
    /// in a check named after the file that holds it, such as `unit:src/a.py::test_one`.
    pub fn holds_prefix_of(&self, name: &str) -> bool {
        let ends = name
            .char_indices()
            .filter(|&(_, c)| c == ':' || c == '/')
            .map(|(at, _)| at)
            .chain([name.len()]);
        ends.filter(|&end| end > 0).any(|end| {
            count_matches(1);
            self.contains(&name[..end])
        })
    }

    /// Whether some changed path is `dir` or lies below it.
    fn holds_within(&self, dir: &str) -> bool {
        count_matches(1);
        if dir.is_empty() {
            return !self.is_empty();
        }
        self.contains(dir) || !self.below(dir).is_empty()
    }

    /// Tests the glob `pattern` against the fewest changed paths that could match it: those
    /// below its literal leading directories, or those holding its rarest literal segment.
    fn glob_matches(&self, pattern: &str) -> bool {
        let segments: Vec<&str> = pattern.split('/').collect();
        let lead: Vec<&str> = segments
            .iter()
            .copied()
            .take_while(|s| !has_wildcard(s))
            .collect();
        let lead = lead.join("/");
        let rarest = segments
            .iter()
            .filter(|s| !has_wildcard(s))
            .map(|s| self.by_segment.get(*s).map_or(&[][..], Vec::as_slice))
            .min_by_key(|holders| holders.len());
        let matches = |path: &str| {
            count_matches(1);
            let parts: Vec<&str> = path.split('/').collect();
            // A glob that names a directory covers every file below it.
            (1..=parts.len()).any(|n| glob(&segments, &parts[..n]))
        };
        // Only `lead` itself and the paths below it can match. A pattern such as `a/**/**`
        // names `a` too.
        if !lead.is_empty() && self.contains(&lead) && matches(&lead) {
            return true;
        }
        let below = self.below(&lead);
        match rarest {
            Some(holders) if holders.len() < below.len() => holders
                .iter()
                .any(|&index| matches(&self.sorted[index as usize])),
            _ => below.iter().any(|path| matches(path)),
        }
    }
}

#[cfg(test)]
#[path = "inputs_changed_tests.rs"]
mod tests;

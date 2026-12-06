//! Choosing which of a build pack's folders to unpack when the disk cannot hold them all.
//!
//! A pack holds every Cargo target directory a cloud worker might use, over 30 GB unpacked, and
//! a Codex Cloud container's disk is 32 GiB. The manifest gives each folder's unpacked size
//! (`sizes`), so before extracting, the unpack compares their total, plus [`MARGIN`] for
//! Cargo's own writes, with the free space on the staging volume. When it does not fit, target
//! directories are left out of the extraction, largest first, until it does. A target directory
//! left out stays as the checkout had it, and Cargo builds into it on demand.
//!
//! A target directory whose workspace the configured paths name is never left out: those are
//! `[pool.cloud] repack_paths`, the paths whose change makes a cloud build slow, so their
//! workspace's build is the one the pack exists for. When even those do not fit, nothing is
//! unpacked.

use std::fmt;

/// Free space kept beyond the unpacked folders, for what Cargo writes while it builds.
pub(super) const MARGIN: u64 = 4_000_000_000;

/// What did not fit, as an unpack reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortfall {
    /// The folders left out, relative to the pack's root, with their unpacked bytes.
    pub left_out: Vec<(String, u64)>,
    /// Free bytes on the staging volume before the extraction.
    pub free: u64,
    /// Bytes the whole pack needed: every folder's unpacked size plus [`MARGIN`].
    pub needed: u64,
}

impl fmt::Display for Shortfall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let left_out: Vec<String> = self
            .left_out
            .iter()
            .map(|(dir, bytes)| format!("{dir} ({})", gb(*bytes)))
            .collect();
        write!(
            f,
            "left out {} for lack of space: {} free, {} needed",
            left_out.join(", "),
            gb(self.free),
            gb(self.needed)
        )
    }
}

/// `bytes` in gigabytes, to one decimal.
pub(super) fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

/// What fits.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Fit {
    /// Everything fits, or the free space or the sizes are unknown.
    All,
    /// Everything fits once these folders are left out.
    Without(Shortfall),
    /// Not even the folders that are never left out fit, for the reason given.
    Nothing(String),
}

/// Which of the pack's folders to leave out. `sizes` are the manifest's (folder and unpacked
/// bytes), `targets` the checkout's target directories that may be left out unless `required`
/// names their workspace, and `free` the staging volume's free bytes, `None` when unknown.
pub(super) fn fit(
    sizes: &[(String, u64)],
    targets: &[String],
    required: &[String],
    free: Option<u64>,
) -> Fit {
    let Some(free) = free else {
        return Fit::All;
    };
    if sizes.is_empty() {
        return Fit::All;
    }
    let needed = sizes
        .iter()
        .map(|(_, bytes)| *bytes)
        .sum::<u64>()
        .saturating_add(MARGIN);
    if needed <= free {
        return Fit::All;
    }
    let mut droppable: Vec<&(String, u64)> = sizes
        .iter()
        .filter(|(dir, _)| targets.contains(dir) && !is_required(dir, required))
        .collect();
    droppable.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut left = needed;
    let mut left_out = Vec::new();
    for (dir, bytes) in droppable {
        if left <= free {
            break;
        }
        left -= bytes;
        left_out.push((dir.clone(), *bytes));
    }
    if left > free {
        return Fit::Nothing(format!(
            "even without {}, the pack needs {}, and the disk has {} free ({} for the whole \
             pack, with a margin of {})",
            if left_out.is_empty() {
                "any folder".to_owned()
            } else {
                left_out
                    .iter()
                    .map(|(dir, _)| dir.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            },
            gb(left),
            gb(free),
            gb(needed),
            gb(MARGIN)
        ));
    }
    Fit::Without(Shortfall {
        left_out,
        free,
        needed,
    })
}

/// Whether a pattern of `required` lies in the workspace of the target directory `dir`, which
/// is the directory holding it.
fn is_required(dir: &str, required: &[String]) -> bool {
    let workspace = dir.rsplit_once('/').map_or("", |(parent, _)| parent);
    required
        .iter()
        .any(|pattern| workspace.is_empty() || pattern.starts_with(&format!("{workspace}/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_is_required_when_a_pattern_lies_in_its_workspace() {
        let required = ["engine/crates/**".to_owned()];
        assert!(is_required("engine/target", &required));
        assert!(!is_required("client/target", &required));
        assert!(!is_required("engine/target", &[]));
    }
}

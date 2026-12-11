//! Choosing which of a build pack's folders to unpack when the disk cannot hold them all.
//!
//! A pack holds every Cargo target directory a cloud worker might use, over 30 GB unpacked, and
//! a Codex Cloud container's disk is 32 GiB. The manifest gives each folder's unpacked size
//! (`sizes`), so before extracting, the unpack compares their total, plus [`MARGIN`] for
//! Cargo's own writes, with the free space on the staging volume. When it does not fit, target
//! directories are left out of the extraction, largest first, until it does. A target directory
//! left out stays as the checkout had it, and Cargo builds into it on demand.
//!
//! A target directory whose workspace the configured paths name is left out only after every
//! other folder: those are `[pool.cloud] repack_paths`, the paths whose change makes a cloud
//! build slow, so their workspace's build is the one the pack exists for. When even those do not
//! fit, the workspace of the last pattern listed may be left out too, then the one before it, so
//! a small disk still takes the first-listed workspace's build ([`fit_required`]). When not even
//! the first-listed workspace's build fits, nothing is unpacked.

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
/// bytes), `droppable` the folders that may be left out when the disk is short, and `free` the
/// staging volume's free bytes, `None` when unknown.
pub(super) fn fit(sizes: &[(String, u64)], droppable: &[String], free: Option<u64>) -> Fit {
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
    let mut candidates: Vec<&(String, u64)> = sizes
        .iter()
        .filter(|(dir, _)| droppable.contains(dir))
        .collect();
    candidates.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut left = needed;
    let mut left_out = Vec::new();
    for (dir, bytes) in candidates {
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

/// [`fit`] where `droppable` is every folder of `sizes` except the target directories in
/// `targets` whose workspace `required` names ([`is_required`]). When those do not fit, the
/// patterns at the end of `required` are given up one at a time, so their workspaces' target
/// directories may be left out too, and the first pattern's workspace is the last one kept.
pub(super) fn fit_required(
    sizes: &[(String, u64)],
    targets: &[String],
    required: &[String],
    free: Option<u64>,
) -> Fit {
    let mut kept = required.len();
    loop {
        let droppable: Vec<String> = sizes
            .iter()
            .filter(|(dir, _)| !(targets.contains(dir) && is_required(dir, &required[..kept])))
            .map(|(dir, _)| dir.clone())
            .collect();
        match fit(sizes, &droppable, free) {
            Fit::Nothing(_) if kept > 1 => kept -= 1,
            result => return result,
        }
    }
}

/// Whether a pattern of `required` lies in the workspace of the target directory `dir`, which
/// is the directory holding it.
pub(super) fn is_required(dir: &str, required: &[String]) -> bool {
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

    fn sizes(gb: &[(&str, u64)]) -> Vec<(String, u64)> {
        gb.iter()
            .map(|(dir, n)| ((*dir).to_owned(), n * 1_000_000_000))
            .collect()
    }

    #[test]
    fn a_disk_short_for_every_required_target_keeps_the_first_listed_workspace() {
        let sizes = sizes(&[("engine/target", 10), ("client/target", 10), ("gate", 2)]);
        let targets = ["engine/target".to_owned(), "client/target".to_owned()];
        let required = ["engine/crates/**".to_owned(), "client/crates/**".to_owned()];
        // Both targets need 24 GB with the margin; the engine's alone, 14 GB.
        let Fit::Without(shortfall) =
            fit_required(&sizes, &targets, &required, Some(15_000_000_000))
        else {
            panic!("expected the engine's target to fit");
        };
        let left: Vec<&str> = shortfall.left_out.iter().map(|(d, _)| d.as_str()).collect();
        assert_eq!(left, ["client/target", "gate"]);
        // With room for both, the client's target is not given up for the gate.
        let Fit::Without(shortfall) =
            fit_required(&sizes, &targets, &required, Some(24_000_000_000))
        else {
            panic!("expected both targets to fit");
        };
        assert_eq!(shortfall.left_out, [("gate".to_owned(), 2_000_000_000)]);
        assert!(matches!(
            fit_required(&sizes, &targets, &required, Some(13_000_000_000)),
            Fit::Nothing(_)
        ));
    }
}

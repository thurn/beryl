//! Counts of the open (not done) bug reports about spec moments.

use std::path::Path;

use super::SpecMoment;

/// The open reports (not done) about spec moments, counted by card slug.
pub fn open_by_card(dir: &Path) -> std::collections::BTreeMap<String, usize> {
    let mut counts = std::collections::BTreeMap::new();
    for (moment, count) in open_by_moment(dir) {
        if let Some(spec) = SpecMoment::parse(&moment) {
            *counts.entry(spec.card).or_default() += count;
        }
    }
    counts
}

/// Open report counts by stable card/moment/seat, across viewer reloads.
pub fn open_by_moment(dir: &Path) -> std::collections::BTreeMap<String, usize> {
    let mut counts = std::collections::BTreeMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return counts;
    };
    for entry in entries.flatten() {
        if entry.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path().join("report.md")) else {
            continue;
        };
        let field = |key: &str| {
            text.lines()
                .skip(1)
                .take_while(|l| *l != "---")
                .find_map(|l| l.strip_prefix(key)?.strip_prefix(':').map(str::trim))
        };
        if field("status") == Some("done") {
            continue;
        }
        if let Some(spec) = field("spec").and_then(SpecMoment::parse) {
            *counts.entry(spec.to_string()).or_default() += 1;
        }
    }
    counts
}

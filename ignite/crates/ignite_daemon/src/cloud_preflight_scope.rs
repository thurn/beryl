//! Which calibrated families a cloud preflight probes for one ticket.
//!
//! The runtime probe of a calibrated family runs the family's `list` command, which observes the
//! machine's measuring tools and may first install them. On 2026-12-11 a cloud session for a
//! ticket about the client's New Game screen was released within minutes with "counts: runtime
//! probe hung": the `counts` listing installs the pinned Gungraun runner when the container's
//! snapshot lacks it, and that `cargo install`, under the probe's grant of one core, outlasted
//! the probe's 300-second limit. The ticket named no file of the `counts` family.
//!
//! A landing gate does not need such a family's measurement for that change: when a family's
//! listing gives no calibration digest and the change edits none of its `dispatch_paths` (the
//! benchmarks, the limits and the measuring tools), the gate leaves the family to tip
//! verification on a machine that can measure it (`checks::unmeasured`). Preflight follows the
//! same rule before it spends a probe: it skips a family that declares `dispatch_paths` when the
//! ticket names none of those files, its saved branch changes none, and it does not require the
//! family by a `check:` label or a regression. A ticket with no detail, or a family with no
//! `dispatch_paths`, is still probed, because nothing says the gate could leave it.

use std::collections::BTreeSet;

use ignite_core::inputs;
use ignite_core::manifest::Family;
use ignite_core::protocol::tickets::Ticket;
use serde_json::Value;

/// Metadata key where a release records the files changed on a ticket's saved branch.
const SAVED_FILES_KEY: &str = "ignite_saved_files";

/// The files and check families a ticket says it touches, as preflight reads them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TicketScope {
    /// Repository files named in the ticket's body or acceptance text.
    pub named: Vec<String>,
    /// Files changed on the ticket's saved branch, from an earlier session's release.
    pub saved: Vec<String>,
    /// Families the ticket requires explicitly (a `check:` label or a regression it fixes).
    pub required: BTreeSet<String>,
}

impl TicketScope {
    /// Reads `ticket`'s named files (only under a top directory in `tracked`, as dispatch
    /// does), its saved branch's files and its explicitly required families.
    pub fn of(ticket: &Ticket, tracked: &[String]) -> Self {
        let named = ignite_hub::routes::dispatch::named_files_in_repository(
            &format!("{}\n{}", ticket.body, ticket.acceptance),
            tracked,
        );
        let saved = ticket
            .metadata
            .get(SAVED_FILES_KEY)
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        Self {
            named,
            saved,
            required: ignite_hub::routes::dispatch::explicit_check_families(ticket),
        }
    }

    /// Whether the landing gate would leave `family` to tip verification if this container
    /// could not measure it, so that preflight need not probe it.
    pub fn leaves_unprobed(&self, name: &str, family: &Family) -> bool {
        let Some(own) = &family.dispatch_paths else {
            return false;
        };
        !self.required.contains(name)
            && !self.named.iter().chain(&self.saved).any(|path| {
                own.iter()
                    .any(|pattern| inputs::path_matches(pattern, path))
            })
    }
}

#[cfg(test)]
#[path = "cloud_preflight_scope_tests.rs"]
mod tests;

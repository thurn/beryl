//! Families the landing gate leaves to tip verification because this machine cannot be measured
//! for them.
//!
//! A `machine_relative` family's listing prints a calibration digest for each check, a digest of
//! this machine's measurement setup. When the machine has no setup for the family (such as a
//! count gate file with no limits recorded for it, or no benchmark guest), the listing prints no
//! digest, and each check is refused as having none (`NO_CALIBRATION_DIGEST`). That refusal
//! made the check incomplete, and an incomplete check refuses a landing, so every landing whose
//! change reached the family's inputs failed on that machine until someone recorded its setup.
//! On 2026-12-10 every landing on one machine was refused this way for an hour, including the fix
//! for the regression that held `master` back, and dispatch kept giving that ticket to sessions
//! on the same machine.
//!
//! The refusal depends on the machine, not on the change, when the change edits none of the
//! family's own files (its `dispatch_paths`: the benchmarks, the limits and the tools that
//! measure) and does not fix one of its checks' regressions. The gate then leaves the family to
//! tip verification on the machines that can measure it, as it does a family this machine's
//! `families` list leaves out. A change that edits those files, or a family that declares none,
//! still refuses the landing, since the change may be what broke the setup. A machine whose
//! listing prints a digest runs the family's checks as before.

use std::collections::BTreeSet;

use ignite_core::inputs;
use ignite_core::protocol::hub::NO_CALIBRATION_DIGEST;

use super::{CheckRun, Checks, Prepared};

impl Checks {
    /// Removes from `prepared` each family whose listing refused a check for having no
    /// calibration digest, when the change to `changed` edits none of the family's
    /// `dispatch_paths` and `required` does not name it, and names it in `run.unmeasured`.
    pub(super) fn leave_unmeasured(
        &self,
        prepared: &mut Vec<Prepared>,
        changed: &[String],
        required: &BTreeSet<&str>,
        run: &mut CheckRun,
    ) {
        prepared.retain(|listed| {
            let unmeasured = listed.broken.iter().any(|failure| {
                failure
                    .message
                    .as_deref()
                    .is_some_and(|message| message.ends_with(NO_CALIBRATION_DIGEST))
            });
            let leave = unmeasured
                && !required.contains(listed.family.as_str())
                && self.families().any(|(name, family)| {
                    name == listed.family
                        && family.dispatch_paths.as_ref().is_some_and(|own| {
                            !changed.iter().any(|path| {
                                own.iter()
                                    .any(|pattern| inputs::path_matches(pattern, path))
                            })
                        })
                });
            if leave {
                run.unmeasured.push(listed.family.clone());
            }
            !leave
        });
    }
}

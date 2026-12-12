//! Families that tie ordinary work to one operating system.
//!
//! Dispatch offers a ticket only to machines whose system runs every regression family the
//! ticket's files require, and a family's files are its `dispatch_paths`, or its `inputs`,
//! `package_inputs` and `digest_inputs` when it names none. A family that lists macOS or Linux
//! but not both, and whose files come from those inputs, therefore keeps every ticket that
//! touches them off machines of the other system, though that system's landing gate would leave
//! the family to tip verification. Seen on 2026-12-11: client tickets that changed a desktop
//! profile waited hours for a busy Mac while 36 Linux workers were idle.
//!
//! A family that really needs one system's host, such as an Apple SDK or the iOS Simulator,
//! names the files that need it in `dispatch_paths` and keeps its system.

use crate::config::Os;

use super::{Family, Kind, Manifest, Stage};

/// The systems tickets land on.
const LANDING: [Os; 2] = [Os::Macos, Os::Linux];

impl Family {
    /// The landing system whose machines this family keeps from tickets that touch its ordinary
    /// inputs, if any. Mirrors which families dispatch requires from a ticket's files.
    pub fn ties_ordinary_work_from(&self) -> Option<Os> {
        let required_by_inputs = self.kind == Kind::Regression
            && self.stage != Stage::AfterMaster
            && self.dispatch_paths.is_none()
            && !self.platforms.is_any()
            && !self.required_platforms().is_empty();
        if !required_by_inputs {
            return None;
        }
        let listed = LANDING.map(|os| self.platforms.supports(os));
        match listed {
            [true, false] => Some(Os::Linux),
            [false, true] => Some(Os::Macos),
            _ => None,
        }
    }
}

impl Manifest {
    /// Each family that ties ordinary work to one system, with what to do about it, for
    /// `ignite manifest lint`.
    pub fn system_ties(&self) -> Vec<String> {
        self.families
            .iter()
            .filter_map(|(name, declared)| {
                let excluded = declared.family.ties_ordinary_work_from()?;
                Some(format!(
                    "family {name} ties ordinary work to one system: a ticket that touches its \
                     inputs is never offered to a {excluded} machine. List every system it can \
                     run on in `platforms`, or move the paths that need this system's host into \
                     `dispatch_paths`",
                    excluded = excluded.as_str()
                ))
            })
            .collect()
    }
}

//! Wording for conditions about who controls a permanent.

use crate::{Filter, Objects, Zone};

use super::super::filters::Kind;
use super::{Ctx, without_you};

impl Ctx {
    /// "you control a Wizard", "you control an artifact": at least one permanent you control.
    pub(super) fn controls_one(&mut self, objects: Objects) -> Option<String> {
        let Objects::All {
            zone: Zone::Battlefield,
            filter,
        } = objects
        else {
            return None;
        };
        if let Some(rest) = without_you(filter) {
            let noun = self.noun(rest, Kind::Permanent).indefinite(Kind::Permanent);
            Some(format!("you control {noun}"))
        } else if matches!(filter, Filter::ColorWords(_)) {
            let noun = self
                .noun(filter, Kind::Permanent)
                .indefinite(Kind::Permanent);
            Some(format!("any player controls {noun}"))
        } else {
            None
        }
    }
}

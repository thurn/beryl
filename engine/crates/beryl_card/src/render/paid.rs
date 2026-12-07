//! Conditions on the costs paid for a spell: "if it was kicked", "if it escaped".

use super::Ctx;
use super::words::mana_text;
use crate::cost::{CastingKind, CastingOption};

impl Ctx {
    /// "It was kicked", "its impending cost was paid" (CR 702.33d).
    pub(super) fn paid_condition(&mut self, kind: CastingKind, paid: bool) -> String {
        let it = if self.this_is_it || self.trigger.is_some() {
            "it".to_owned()
        } else {
            self.this.clone()
        };
        let name = match kind {
            CastingKind::Kicker | CastingKind::SecondKicker => {
                let mut kickers = self
                    .face
                    .into_iter()
                    .flat_map(|f| f.casting)
                    .filter_map(|&o| {
                        if let CastingOption::Kicker { cost, .. } = o {
                            Some(cost)
                        } else {
                            None
                        }
                    });
                let verb = if paid { "was" } else { "wasn't" };
                if let (Some(first), Some(second)) = (kickers.next(), kickers.next()) {
                    let cost = if matches!(kind, CastingKind::Kicker) {
                        first
                    } else {
                        second
                    };
                    return format!("{it} {verb} kicked with its {} kicker", mana_text(cost));
                }
                return format!("{it} {verb} kicked");
            }
            CastingKind::Offspring => "offspring",
            CastingKind::Impending => "impending",
            CastingKind::Overload => "overload",
            CastingKind::Evoke => "evoke",
            CastingKind::Dash => "dash",
            CastingKind::Warp => "warp",
            CastingKind::Miracle => "miracle",
            CastingKind::Alternative => "alternative",
            CastingKind::Mutate => "mutate",
            CastingKind::Flashback => "flashback",
            CastingKind::Escape => {
                return if paid {
                    format!("{it} escaped")
                } else {
                    format!("{it} didn't escape")
                };
            }
        };
        let whose = if it == "it" {
            "its".to_owned()
        } else {
            format!("{it}'s")
        };
        format!(
            "{whose} {name} cost {} paid",
            if paid { "was" } else { "wasn't" }
        )
    }
}

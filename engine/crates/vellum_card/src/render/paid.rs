//! Conditions on the costs paid for a spell: "if it was kicked", "if it escaped", "if the
//! gift was promised".

use super::Ctx;
use super::words::mana_text;
use crate::CounterKind;
use crate::cost::{CastingKind, CastingOption, CostAction};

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
            CastingKind::Replicate => "replicate",
            CastingKind::Impending => "impending",
            CastingKind::Overload => "overload",
            CastingKind::Evoke => "evoke",
            CastingKind::Dash => "dash",
            CastingKind::Warp => "warp",
            CastingKind::Miracle => "miracle",
            CastingKind::Alternative => "alternative",
            CastingKind::Mutate => "mutate",
            CastingKind::Flashback => "flashback",
            CastingKind::Madness => "madness",
            CastingKind::Blitz => "blitz",
            CastingKind::Foretell | CastingKind::Bargain => {
                let verb = if paid { "was" } else { "wasn't" };
                let participle = if matches!(kind, CastingKind::Foretell) {
                    "foretold"
                } else {
                    "bargained"
                };
                return format!("{it} {verb} {participle}");
            }
            CastingKind::Gift => {
                return if paid {
                    "the gift was promised".to_owned()
                } else {
                    "the gift wasn't promised".to_owned()
                };
            }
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

/// What a cost did it to, such as "the sacrificed permanent" or "the discarded card"
/// ([CR 608.2k](https://yawgatog.com/resources/magic-rules/#R6082k)).
pub(super) fn paid_object(action: CostAction) -> &'static str {
    match action {
        CostAction::Tap => "the tapped permanent",
        CostAction::Sacrifice => "the sacrificed permanent",
        CostAction::ReturnToHand => "the returned permanent",
        CostAction::Discard => "the discarded card",
        CostAction::Exile => "the exiled card",
        CostAction::Reveal => "the revealed card",
        CostAction::RemoveCounter(_) | CostAction::RemoveCounters(..) => "it",
        // CR 701.68c: "This phrase refers to the object that the player who was instructed to
        // blight chose to put -1/-1 counters on when blighting."
        CostAction::PutCounters(CounterKind::MinusOne, _) => "the blighted creature",
        CostAction::PutCounters(..) => "the chosen creature",
    }
}

impl super::Ctx {
    /// What a cost took, named by the noun of the part of the ability's cost that took it:
    /// "the sacrificed creature", "the tapped creature" (see CR 608.2k). A cost with no such
    /// part, or one that takes any permanent, says "the sacrificed permanent".
    pub(super) fn paid_noun(&mut self, action: CostAction) -> String {
        let base = paid_object(action);
        let filter = self.ability.and_then(|ability| {
            ability.cost().parts().iter().find_map(|part| {
                if let crate::cost::CostPart::Chosen(taken, chosen) = part
                    && *taken == action
                {
                    Some(chosen.filter)
                } else {
                    None
                }
            })
        });
        match (base.strip_suffix(" permanent"), filter) {
            (Some(verb), Some(filter)) if filter != crate::filter::Filter::Any => {
                let kind = super::filters::Kind::Permanent;
                format!("{verb} {}", self.noun(filter, kind).singular(kind))
            }
            _ => base.to_owned(),
        }
    }
}

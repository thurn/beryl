//! Craft's keyword line ([CR 702.167a]): "Craft with creature {4}{B}", with the reminder text
//! Oracle prints after it.
//!
//! [CR 702.167a]: https://yawgatog.com/resources/magic-rules/#R702167a

use super::{Ability, Ctx, Kind, Measure, capitalized, mana_text};
use crate::render::words::{counted, number};

impl Ctx {
    pub(super) fn craft_line(&mut self, ability: &Ability, reminder: bool) -> Option<String> {
        let materials = ability.craft_materials()?;
        let kind = Kind::Permanent;
        let noun = self.noun(materials.filter, kind);
        let named = match materials.measure {
            Measure::Count(1) => noun.singular(kind),
            Measure::Count(n) => counted(n, &noun.singular(kind), &noun.plural(kind)),
            Measure::AtLeast(n) => format!("{} or more {}", number(n), noun.plural(kind)),
            Measure::TotalPower(_)
            | Measure::ForGeneric(_)
            | Measure::ForMana
            | Measure::CardTypes(_) => return None,
        };
        let cost = ability.cost();
        let mana = mana_text(cost.mana);
        let keyword = format!("Craft with {named} {mana}");
        if !reminder {
            return Some(keyword);
        }
        let parts: Vec<String> = self
            .cost_actions(*cost)
            .iter()
            .map(|part| capitalized(part))
            .collect();
        Some(format!(
            "{keyword} ({mana}, {}: Return this card transformed under its owner's control. \
             Craft only as a sorcery.)",
            parts.join(", ")
        ))
    }
}

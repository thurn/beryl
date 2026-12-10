//! Wording for a static ability whose condition compares a devotion (CR 700.5).

use crate::{Amount, Comparison, Condition, LayerSpec, Modification, Objects, Types};

use super::Ctx;
use super::words::number;

impl Ctx {
    /// A Theros God's "As long as your devotion to red is less than five, Purphoros isn't a
    /// creature." ([`crate::not_creature_below_devotion`]), or `None` for another static
    /// ability.
    pub(super) fn below_devotion(&mut self, layer: &LayerSpec) -> Option<String> {
        let LayerSpec {
            affected: Objects::This,
            condition:
                Some(Condition::Compare(
                    Amount::Devotion { players, colors },
                    Comparison::LessThan,
                    Amount::Fixed(n),
                )),
            modifications: &[Modification::RemoveTypes(types)],
        } = *layer
        else {
            return None;
        };
        if types != Types::CREATURE {
            return None;
        }
        let devotion = self.devotion(players, colors);
        Some(format!(
            "as long as {devotion} is less than {}, {} isn't a creature",
            number(n),
            self.this
        ))
    }
}

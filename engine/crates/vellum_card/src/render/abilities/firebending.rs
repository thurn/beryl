//! The keyword line of firebending ([`Ability::firebending`]), with Oracle's reminder text.

use super::{Ability, Amount, Behavior, Ctx, Effect};
use crate::render::words::symbol;

impl Ctx {
    /// "Firebending 3 (Whenever this creature attacks, add {R}{R}{R}. This mana lasts until end
    /// of combat.)", or for an amount that is no number, "Firebending X, where X is this
    /// creature's power. (Whenever this creature attacks, add X {R}. ...)"; `None` for any
    /// other ability.
    pub(super) fn firebending_line(&mut self, ability: &Ability, reminder: bool) -> Option<String> {
        if !ability.is_firebending() {
            return None;
        }
        let Behavior::Data(&Effect::AddManaUntilEndOfCombat { color, amount, .. }) = ability.body()
        else {
            return None;
        };
        let (keyword, mana) = if let Amount::Fixed(n) = amount {
            (
                format!("Firebending {n}"),
                symbol(color).repeat(usize::from(n)),
            )
        } else {
            (
                format!("Firebending X, where X is {}.", self.amount(amount)),
                format!("X {}", symbol(color)),
            )
        };
        if !reminder {
            return Some(keyword);
        }
        Some(format!(
            "{keyword} (Whenever this creature attacks, add {mana}. This mana lasts until end of \
             combat.)"
        ))
    }
}

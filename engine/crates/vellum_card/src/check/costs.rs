//! Whether a cost has no mana, and whether a rule change is one a definition may hold.

use crate::Cost;

/// Whether a cost asks for no mana. [`crate::ManaCost::is_zero`] is not for a `const fn`.
pub(super) const fn no_mana(cost: &Cost) -> bool {
    let mana = &cost.mana;
    let mut symbols = 0;
    let mut i = 0;
    while i < mana.symbols.len() {
        symbols += mana.symbols[i] as u16;
        i += 1;
    }
    mana.generic == 0 && mana.x == 0 && symbols == 0 && mana.hybrid.is_empty()
}

/// Zone prohibitions need a source zone and a prohibition timing.
pub(super) const fn valid_rule(rule: Option<&crate::RuleChange>) -> bool {
    if let Some(rule) = rule
        && let crate::Governed::CastFromZone { zones, .. }
        | crate::Governed::EnterFromZone { from: zones, .. } = rule.what
    {
        matches!(rule.when, crate::When::Never)
            && !zones.is_empty()
            && crate::ZoneSet::ALL.includes(zones)
    } else {
        true
    }
}

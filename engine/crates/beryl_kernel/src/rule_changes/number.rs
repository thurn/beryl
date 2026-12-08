//! Numbering the rule changes named by a card and its mana riders.

use beryl_card::{CardDef, RuleChange};

use crate::event::Replaces;

use super::{RuleChanges, RuleKind, Unchecked, named_by};

/// Numbers the rule changes the abilities of a card's faces name, or of the abilities they
/// grant, and gives [`Replaces::PLAYER_RULE_CHANGE`] if a static ability of it makes one for
/// players. Or the first of them the rules cannot check.
pub(crate) fn number(def: &CardDef, rules: &mut RuleChanges) -> Result<Replaces, Unchecked> {
    let mut mask = Replaces::NONE;
    for face in def.faces {
        for ability in face.abilities.iter().chain(face.grants) {
            mask |= named_by(ability, rules)?;
            if let Some(rider) = ability.spend().and_then(|restriction| restriction.rider) {
                number_rider(rider, rules)?;
            }
        }
    }
    Ok(mask)
}

/// Numbers the rider of a mana ability's restriction, a rule change the mana starts on the
/// spell it is spent on (see [CR 106.6]): "Some spells or abilities that produce mana ... have an
/// additional effect that affects the spell or ability that mana is spent on". So it is one
/// asked of an object.
///
/// [CR 106.6]: https://yawgatog.com/resources/magic-rules/#R1066
fn number_rider(rider: &'static RuleChange, rules: &mut RuleChanges) -> Result<(), Unchecked> {
    if RuleKind::of(rider)?.of_players() {
        return Err(Unchecked::Rule);
    }
    rules.number(rider)?;
    Ok(())
}

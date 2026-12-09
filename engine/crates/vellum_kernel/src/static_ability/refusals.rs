//! What the abilities of a card may not say in an effect, apart from what the layers can
//! apply of one static ability ([`super::applied`]).
//!
//! Implements: none. Checks card definitions for the card table.

use vellum_card::{
    Ability, AbilityKind, Behavior, CardDef, Effect, Modification, Objects, Protection,
};

use super::Unapplied;

/// Whether an instruction, or one inside it, sets a power to an amount.
pub(super) fn sets_power(effect: &Effect) -> bool {
    effect.any(&|effect| {
        effect
            .modifications()
            .iter()
            .any(|m| matches!(m, Modification::SetPower(_) | Modification::SetPt(..)))
    })
}

/// Refuses protection from a class of source ([`Protection::From`]) said by anything but a
/// static ability of a face that gives it to the permanent with that face, with no "as long
/// as": by a resolving spell or ability, by an ability a permanent grants, by an emblem, or
/// by an effect on other permanents. The rules read a class of protection from the
/// permanent's own face, since the layer results have no room for it
/// (`vellum_rules`' `replacement::protection`).
pub(super) fn class_protection(def: &CardDef) -> Result<(), Unapplied> {
    let printed = |ability: &Ability| {
        ability.layer().is_some_and(|spec| {
            ability.kind() == AbilityKind::Static
                && matches!(spec.affected, Objects::This)
                && spec.condition.is_none()
        })
    };
    let refused = def.faces.iter().any(|face| {
        let own = face.abilities.iter().filter(|a| !printed(a));
        own.chain(face.grants).any(gives_class_protection)
    });
    if refused {
        Err(Unapplied::ClassProtection)
    } else {
        Ok(())
    }
}

/// Whether `ability` gives protection from a class of source, in a continuous effect it
/// makes or in one of its instructions.
fn gives_class_protection(ability: &Ability) -> bool {
    let gives = |modifications: &[Modification]| {
        modifications
            .iter()
            .any(|m| matches!(m, Modification::AddProtection(Protection::From(_))))
    };
    ability
        .layer()
        .is_some_and(|spec| gives(spec.modifications))
        || matches!(ability.body(), Behavior::Data(effect)
            if effect.any(&|effect| gives(effect.modifications())))
}

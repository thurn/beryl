//! Which static abilities of an emblem the layers apply.
//!
//! Implements: none. Checks the static abilities of emblems for the card table.

use vellum_card::{AbilityKind, CardDef, Modification, Objects, Zone};

use super::Unapplied;

/// The first reason the layers cannot apply a static ability of `emblem`, a card some card
/// of the game gives a player as an emblem (see [CR 114.4]): "Abilities of emblems function
/// in the command zone."
///
/// The layers list an emblem's static abilities with those of the permanents
/// (`vellum_rules`' `layers`), with what they affect found by their filter, "you" read as
/// the emblem's holder. An emblem has no timestamp, so within a layer its effect applies
/// before every permanent's. That is right for a change that adds to power and toughness
/// or adds a keyword, protection or supertype, which is what every static ability of an emblem
/// printed so far does: a change that sets a value would come out differently in another
/// order, and is refused until a card needs one.
///
/// [CR 114.4]: https://yawgatog.com/resources/magic-rules/#R1144
pub(crate) fn check_emblem(emblem: &CardDef) -> Result<(), Unapplied> {
    let abilities = emblem.faces.iter().flat_map(|face| face.abilities);
    // Only an emblem's triggered abilities (`vellum_rules`' trigger matching), its layer
    // effects and its rules for players are read from the command zone: anything else, such
    // as a replacement effect, would do nothing, so it is refused.
    if abilities.clone().any(|ability| match ability.kind() {
        AbilityKind::Triggered => false,
        AbilityKind::Static => ability.layer().is_none() && ability.rule().is_none(),
        AbilityKind::Spell
        | AbilityKind::Activated
        | AbilityKind::Mana
        | AbilityKind::Replacement
        | AbilityKind::ManaChange => true,
    }) {
        return Err(Unapplied::EmblemAbility);
    }
    for spec in abilities
        .filter(|ability| ability.kind() == AbilityKind::Static)
        .filter_map(vellum_card::Ability::layer)
    {
        if !matches!(
            spec.affected,
            Objects::All {
                zone: Zone::Battlefield,
                ..
            }
        ) {
            return Err(Unapplied::EmblemAffected);
        }
        if spec.condition.is_some() {
            return Err(Unapplied::EmblemCondition);
        }
        if spec.modifications.len() != 1 {
            return Err(Unapplied::EmblemParts);
        }
        if !spec.modifications.iter().all(|&m| {
            matches!(
                m,
                Modification::ModifyPt(..)
                    | Modification::AddKeywords(_)
                    | Modification::AddProtection(_)
                    | Modification::AddSupertypes(_)
            )
        }) {
            return Err(Unapplied::EmblemModification);
        }
    }
    for rule in emblem
        .faces
        .iter()
        .flat_map(|face| face.abilities)
        .filter(|ability| ability.kind() == AbilityKind::Static)
        .filter_map(vellum_card::Ability::rule)
    {
        // A rule for players, or one about the creatures a filter accepts that the combat
        // declarations read from the emblems (the Ring's "Your Ring-bearer ... can't be blocked
        // by creatures with greater power").
        let about_creatures = matches!(
            rule.what,
            vellum_card::Governed::NotBlockedByGreaterPower(Objects::All {
                zone: Zone::Battlefield,
                ..
            })
        );
        if !about_creatures
            && !crate::rule_changes::RuleKind::of(rule)
                .is_ok_and(crate::rule_changes::RuleKind::of_players)
        {
            return Err(Unapplied::EmblemAbility);
        }
    }
    Ok(())
}

/// Whether `emblem` has a static ability: a continuous effect or a rule change for players,
/// which the layers and the player rules read from the emblems of each player.
pub(crate) fn has_static(emblem: &CardDef) -> bool {
    (emblem.faces.iter().flat_map(|face| face.abilities)).any(|ability| {
        ability.kind() == AbilityKind::Static
            && (ability.layer().is_some() || ability.rule().is_some())
    })
}

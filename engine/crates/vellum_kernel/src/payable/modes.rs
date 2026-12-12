//! The modal spells and activated abilities whose modes the casting steps can choose.
//!
//! Implements: none. Checks whether the engine supports a card definition's modes.

use vellum_card::{Ability, AbilityKind};

use super::Unpayable;

/// Whether the ability is a kind the casting steps choose modes for: an instant's or a
/// sorcery's spell ability, or an activated ability with neither mode costs nor more modes on
/// a condition, nor an X to announce (see CR 700.2a).
fn modal_kind_supported(
    face: &vellum_card::Face,
    ability: &Ability,
    modal: &vellum_card::Modal,
) -> bool {
    match ability.kind() {
        AbilityKind::Spell => face.is_instant_or_sorcery(),
        AbilityKind::Activated => {
            !modal.tiered
                && !modal.spree
                && !modal.has_mode_costs()
                && modal.extra.is_none()
                && ability.cost().mana.x == 0
        }
        AbilityKind::Mana
        | AbilityKind::Triggered
        | AbilityKind::Static
        | AbilityKind::Replacement
        | AbilityKind::ManaChange => false,
    }
}

/// A modal spell must fit the packed mode picks and the stack entry's target list.
pub(super) fn check_modes(
    face: &vellum_card::Face,
    ability: &Ability,
    modal: &vellum_card::Modal,
) -> Result<(), Unpayable> {
    use vellum_card::ModePicks;
    let max_choose = modal.extra.map_or(modal.choose, |extra| extra.max);
    if (modal.tiered && (modal.choose != 1 || modal.repeat || modal.extra.is_some()))
        // The casting steps announce X and Phyrexian life from the face's costs.
        // A mode currently supplies only fixed mana that needs no separate announcement.
        || (modal.has_mode_costs()
            && (face.cost.x != 0
                || face.cost.phyrexian() != 0
                || face.casting.iter().any(|option| {
                    option.cost().x != 0 || option.cost().phyrexian() != 0
                        || matches!(option, vellum_card::CastingOption::Replicate(_))
                })))
        || !modal_kind_supported(face, ability, modal)
        || !ability.targets().is_empty()
        || !(2..=ModePicks::MAX_MODES).contains(&modal.modes.len())
        || !(1..=ModePicks::MAX_PICKS).contains(&modal.choose)
        || (!modal.repeat && usize::from(modal.choose) > modal.modes.len())
        || modal.extra.is_some_and(|extra| {
            extra.max < modal.choose
                || extra.max > ModePicks::MAX_PICKS
                || (!modal.repeat && usize::from(extra.max) > modal.modes.len())
        })
    {
        return Err(Unpayable::Modes);
    }
    let mut counts = [0; ModePicks::MAX_MODES];
    for (mode, count) in modal.modes.iter().zip(&mut counts) {
        // A target spec must have room for its choices. Forbidding empty specs also
        // bounds the number of specs by the number of targets.
        // A mode that starts a rule change starts the ability's own, which only an activated
        // ability's one such mode can be (`Ability::activated_modal`).
        let foreign_rule = mode.effect.starts().is_some_and(|rule| {
            ability.kind() != AbilityKind::Activated
                || !ability.rule().is_some_and(|own| std::ptr::eq(own, rule))
                || modal
                    .modes
                    .iter()
                    .filter(|m| m.effect.starts().is_some())
                    .count()
                    > 1
        });
        if mode.targets.iter().any(|spec| spec.count == 0)
            || foreign_rule
            || mode.cost.x != 0
            || mode.cost.phyrexian() != 0
        {
            return Err(Unpayable::Modes);
        }
        *count = mode
            .targets
            .iter()
            .map(|spec| usize::from(spec.count))
            .sum();
    }
    counts.sort_unstable_by(|a, b| b.cmp(a));
    let choose = usize::from(max_choose);
    let max_targets = if modal.repeat {
        choose * counts[0]
    } else {
        counts[..choose].iter().sum()
    };
    if max_targets > crate::stack::TARGETS {
        return Err(Unpayable::Modes);
    }
    Ok(())
}

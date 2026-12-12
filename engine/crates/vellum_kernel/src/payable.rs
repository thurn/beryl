//! Which costs the engine has code to pay, so that a card table refuses a definition with any
//! other ([`crate::table::TableError::Cost`]). The rules' casting steps then pay every part
//! of every cost in a game, and none is skipped
//! (see [CR 601.2h](https://yawgatog.com/resources/magic-rules/#R6012h)): "The player pays the
//! total cost. ... Partial payments are not allowed. Unpayable costs can't be paid."
//!
//! The vocabulary says more than this ([`CostPart`]): a part the engine does not pay is a
//! rule not yet implemented, and a card whose cost has one cannot be played.
//!
//! Implements: none. Checks whether the engine supports the costs in a card definition.

use vellum_card::{
    Ability, AbilityKind, CardDef, Chosen, CostAction, CostPart, Measure, Zone, ZoneSet,
};

use crate::table::{
    is_hand_mana, is_sacrificed, is_tap_for_mana, is_tap_with_mana_price, removed_counter,
};

/// Why the engine cannot play a card for one of its costs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unpayable {
    /// A part of a cost that no code pays.
    Part(CostPart),
    /// A mana ability whose cost is outside the supported forms: {T} with optional mana
    /// other than {X}, sacrificing its source with optional {T}, choosing one battlefield
    /// permanent to sacrifice or tap with optional {T}, removing a counter from its source with
    /// optional {T}, or exiling its card from its owner's hand.
    ManaAbility,
    /// An effect or an intervening "if" names what a cost took
    /// ([`vellum_card::Objects::Paid`]) where the engine does not keep it: the engine keeps
    /// the one object of an activated ability's cost whose only chosen part takes exactly
    /// one object, with the action the effect names ([`keeps_paid_object`]), and nothing a
    /// spell's, a mana ability's or a triggered ability's cost took.
    Named,
    /// A face with improvise and another keyword that pays for mana with objects. The
    /// casting steps only combine delve and convoke when sharing out the total cost.
    Substitutes,
    /// A modal spell outside the limits of the casting steps and target list.
    Modes,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CostContext {
    Spell,
    Activation,
}

/// Which printed cost parts the shared casting and activation steps can pay. Mana
/// abilities paid by their own paths are checked separately.
fn supports(part: &CostPart, context: CostContext) -> bool {
    match *part {
        CostPart::Life(_)
        | CostPart::PayCounters(..)
        | CostPart::Chosen(
            CostAction::Discard,
            Chosen {
                zone: Zone::Hand,
                measure: Measure::Count(_),
                ..
            },
        )
        | CostPart::Chosen(
            CostAction::Exile,
            Chosen {
                zone: Zone::Graveyard,
                measure: Measure::Count(_),
                ..
            },
        )
        | CostPart::Chosen(
            CostAction::Sacrifice,
            Chosen {
                zone: Zone::Battlefield,
                measure: Measure::Count(_),
                ..
            },
        )
        // Ninjutsu's "Return an unblocked attacking creature you control to its owner's hand"
        // is an activation's (see CR 702.49a).
        | CostPart::Chosen(
            CostAction::ReturnToHand,
            Chosen {
                zone: Zone::Battlefield,
                measure: Measure::Count(_),
                ..
            },
        )
        // Blight (see CR 701.68a), and "put a +1/+1 counter on a creature you control": all
        // the counters on one chosen permanent.
        | CostPart::Chosen(
            CostAction::PutCounters(..),
            Chosen {
                zone: Zone::Battlefield,
                measure: Measure::Count(1),
                ..
            },
        ) => true,
        CostPart::This(
            CostAction::Tap
            | CostAction::Sacrifice
            | CostAction::Discard
            | CostAction::Reveal
            | CostAction::RemoveCounter(_)
            | CostAction::RemoveCounters(..),
        )
        | CostPart::Loyalty(_)
        // Craft's materials, exactly as many as it says (see CR 702.167a).
        | CostPart::Materials(Chosen { measure: Measure::Count(_), .. })
        | CostPart::Chosen(
            CostAction::Tap,
            Chosen {
                zone: Zone::Battlefield,
                // Station's "Tap another untapped creature you control" takes a count.
                measure: Measure::TotalPower(_) | Measure::ForGeneric(_) | Measure::Count(_),
                ..
            },
        ) => context != CostContext::Spell,
        CostPart::Chosen(
            CostAction::Exile,
            Chosen {
                zone: Zone::Hand,
                measure: Measure::Count(_),
                ..
            }
            // Nethergoyf's escape: "Exile any number of other cards from your graveyard with
            // four or more card types among them".
            | Chosen {
                zone: Zone::Graveyard,
                measure: Measure::CardTypes(_),
                ..
            },
        ) => context == CostContext::Spell,
        CostPart::OneOf(costs) => one_of_supported(costs, context),
        CostPart::This(_)
        | CostPart::Chosen(..)
        | CostPart::DiscardHand
        | CostPart::Materials(_) => false,
    }
}

/// Whether the casting steps pay a choice among `costs`: two or more, each of mana with no X
/// and no Phyrexian symbol, and at most one part, which they pay as they pay such a part
/// alone. No alternative is itself a choice.
fn one_of_supported(costs: &[vellum_card::Cost], context: CostContext) -> bool {
    costs.len() >= 2
        && u8::try_from(costs.len()).is_ok()
        && costs.iter().all(|cost| {
            cost.mana.x == 0
                && cost.mana.phyrexian() == 0
                && match cost.parts() {
                    [] => true,
                    [CostPart::OneOf(_)] => false,
                    [CostPart::Chosen(_, chosen)]
                        if !matches!(chosen.measure, Measure::Count(_)) =>
                    {
                        false
                    }
                    [part] => supports(part, context),
                    _ => false,
                }
        })
}

/// Whether `parts` has at most one choice of costs, the one the casting steps keep.
fn one_choice(parts: &[CostPart]) -> Result<(), Unpayable> {
    match parts
        .iter()
        .filter(|part| matches!(part, CostPart::OneOf(_)))
        .nth(1)
    {
        Some(part) => Err(Unpayable::Part(*part)),
        None => Ok(()),
    }
}

/// Whether the engine pays the cost of this ability. A mana ability is paid by the mana
/// solver, which taps its source, sacrifices it with optional {T}, pays a mana price
/// without {X} and taps it, optionally sacrificing it too, removes a counter from it with
/// optional {T} ([`removed_counter`]), or exiles its card from its owner's hand
/// ([`is_hand_mana`]). It may also be activated at priority as an instant-only mana
/// ability ([`is_instant_mana`]) or an outlet ([`is_outlet_mana`]).
fn ability(a: &Ability) -> Result<(), Unpayable> {
    if is_instant_mana(a) || is_hand_mana(a) {
        return Ok(());
    }
    if is_outlet_mana(a) {
        return if a.names_paid() {
            Err(Unpayable::Named)
        } else {
            Ok(())
        };
    }
    if a.kind() == AbilityKind::Mana
        && !is_tap_for_mana(a)
        && !is_sacrificed(a)
        && !is_tap_with_mana_price(a)
        && removed_counter(a).is_none()
    {
        return Err(Unpayable::ManaAbility);
    }
    let cost = a.cost();
    // "Exile this card from your graveyard", as encore says (see CR 702.141a): the steps exile
    // the card of an ability that works only in a graveyard, and craft's permanent.
    let exiles_from_graveyard = |part: &&CostPart| {
        matches!(part, CostPart::This(CostAction::Exile))
            && (a.zones() == ZoneSet::GRAVEYARD || a.is_craft())
    };
    if let Some(part) = cost
        .parts()
        .iter()
        .find(|part| !supports(part, CostContext::Activation) && !exiles_from_graveyard(part))
    {
        return Err(Unpayable::Part(*part));
    }
    one_choice(cost.parts())?;
    // The sacrifice follows mana payment. A second chosen part could spend the same
    // permanent and needs joint planning before either part can be offered.
    if a.cost().chosen_sacrifice().is_some()
        && let Some(conflict) = a
            .cost()
            .parts()
            .iter()
            .find(|part| {
                matches!(
                    part,
                    CostPart::Chosen(action, _) if *action != CostAction::Sacrifice
                ) || matches!(part, CostPart::This(CostAction::Sacrifice))
            })
            .or_else(|| {
                a.cost()
                    .parts()
                    .iter()
                    .filter(|part| matches!(part, CostPart::Chosen(CostAction::Sacrifice, _)))
                    .nth(1)
            })
    {
        return Err(Unpayable::Part(*conflict));
    }
    // At most one part is paid rather than generic mana: the casting steps keep one count.
    let substitutes = |part: &&CostPart| matches!(part, CostPart::Chosen(_, chosen) if matches!(chosen.measure, Measure::ForGeneric(_)));
    if let Some(part) = a.cost().parts().iter().filter(substitutes).nth(1) {
        return Err(Unpayable::Part(*part));
    }
    if a.names_paid() && !keeps_paid_object(a) {
        return Err(Unpayable::Named);
    }
    Ok(())
}

/// Whether the engine keeps what `a`'s cost took for its effect to read
/// ([`vellum_card::Objects::Paid`]): `a` is an activated ability whose cost has one chosen
/// part, which takes exactly one object (station's "Tap another untapped creature you
/// control", "Sacrifice a creature"), and every reference to what the cost took names that
/// part's action. The casting steps record that object on the ability's stack entry.
pub fn keeps_paid_object(a: &Ability) -> bool {
    if a.kind() != AbilityKind::Activated {
        return false;
    }
    let mut chosen = a.cost().parts().iter().filter_map(|part| match *part {
        CostPart::Chosen(
            action,
            Chosen {
                measure: Measure::Count(1),
                ..
            },
        ) => Some(Some(action)),
        CostPart::Chosen(..) | CostPart::Materials(_) => Some(None),
        CostPart::This(_)
        | CostPart::Loyalty(_)
        | CostPart::Life(_)
        | CostPart::PayCounters(..)
        | CostPart::OneOf(_)
        | CostPart::DiscardHand => None,
    });
    let (Some(Some(action)), None) = (chosen.next(), chosen.next()) else {
        return false;
    };
    let mut named = true;
    a.walk(&mut |node| {
        if let vellum_card::Node::Objects(vellum_card::Objects::Paid(paid)) = node {
            named &= *paid == action;
        }
    });
    named
}

/// Whether the casting steps can pay for `face` with objects as its keywords say. Delve
/// can be followed by convoke, but improvise still needs a separate payment plan.
fn substitutes(face: &vellum_card::Face) -> Result<(), Unpayable> {
    use vellum_card::Keywords;
    let k = face.keywords;
    if k.contains(Keywords::IMPROVISE) && k.intersects(Keywords::DELVE.union(Keywords::CONVOKE)) {
        return Err(Unpayable::Substitutes);
    }
    Ok(())
}

/// The first cost of a card's faces the engine cannot pay, among the abilities each face has
/// and grants and the costs it is cast with.
pub(crate) fn check(def: &CardDef) -> Result<(), Unpayable> {
    for face in def.faces {
        substitutes(face)?;
        for a in face.abilities.iter().chain(face.grants) {
            ability(a)?;
            if let Some(modal) = a.modes() {
                check_modes(face, a, modal)?;
            }
        }
        let options = face.casting.iter().flat_map(|option| {
            if let vellum_card::CastingOption::Morph(cost) = option {
                cost.parts()
            } else {
                option.parts()
            }
        });
        if let Some(part) = face
            .additional_cost
            .iter()
            .chain(options)
            .find(|part| !supports(part, CostContext::Spell))
        {
            return Err(Unpayable::Part(*part));
        }
        // A choice of costs is an additional cost the face prints, not a casting option's.
        one_choice(face.additional_cost)?;
        if let Some(part) = face
            .casting
            .iter()
            .flat_map(|option| option.parts())
            .find(|part| matches!(part, CostPart::OneOf(_)))
        {
            return Err(Unpayable::Part(*part));
        }
    }
    Ok(())
}

/// A modal spell must fit the packed mode picks and the stack entry's target list.
fn check_modes(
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
        || !face.is_instant_or_sorcery()
        || ability.kind() != AbilityKind::Spell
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
        if mode.targets.iter().any(|spec| spec.count == 0)
            || mode.effect.starts().is_some()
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

/// Whether an ability is a mana ability activated only while its controller has priority
/// ([`Timing::AsInstant`](vellum_card::Timing::AsInstant)), with no mana in its cost and parts
/// the engine pays as it activates it: tapping or sacrificing its source and discarding the
/// hand, as "Discard your hand, Sacrifice this artifact: Add three mana of any one color.
/// Activate only as an instant." It makes one kind of mana, or any one color, which its
/// controller chooses as they activate it. The mana solver never activates one: priority
/// offers it as an activation of its own.
#[inline]
pub fn is_instant_mana(a: &Ability) -> bool {
    let kinds = a.produces().colors;
    a.kind() == AbilityKind::Mana
        && a.timing() == vellum_card::Timing::AsInstant
        && (kinds.is_power_of_two() || kinds == ANY_COLOR)
        && a.cost().mana.is_zero()
        && a.cost().parts().iter().all(|part| {
            matches!(
                part,
                CostPart::This(CostAction::Tap | CostAction::Sacrifice) | CostPart::DiscardHand
            )
        })
}

/// The battlefield permanent cost part of an outlet mana ability: a mana ability with no mana
/// in its cost whose cost is one [`CostPart::Chosen`] part that sacrifices or taps one
/// permanent on the battlefield, with or without `{T}`, and that produces one kind of mana or
/// any one color.
#[inline]
pub fn outlet_part(a: &Ability) -> Option<(CostAction, Chosen)> {
    if a.kind() != AbilityKind::Mana || !a.cost().mana.is_zero() {
        return None;
    }
    let chosen = match a.cost().parts() {
        [CostPart::Chosen(action, chosen)]
        | [
            CostPart::This(CostAction::Tap),
            CostPart::Chosen(action, chosen),
        ]
        | [
            CostPart::Chosen(action, chosen),
            CostPart::This(CostAction::Tap),
        ] => (*action, *chosen),
        _ => return None,
    };
    let (action, spec) = chosen;
    let valid_part = matches!(action, CostAction::Sacrifice | CostAction::Tap)
        && spec.zone == Zone::Battlefield
        && spec.measure == Measure::Count(1);
    let kinds = a.produces().colors;
    let valid_product = kinds.is_power_of_two() || kinds == ANY_COLOR;
    (valid_part && valid_product).then_some(chosen)
}

/// Whether `a` is an outlet mana ability ([`outlet_part`]).
#[inline]
pub fn is_outlet_mana(a: &Ability) -> bool {
    outlet_part(a).is_some()
}

/// The five colors as a [`vellum_card::ManaSet`]'s bits: "any color" (no colorless).
pub const ANY_COLOR: u8 = 0b1_1111;

#[cfg(test)]
mod tests;

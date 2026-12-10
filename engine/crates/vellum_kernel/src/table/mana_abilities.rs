//! What the mana solver reads of a mana ability: whether it taps for mana alone, sacrifices its
//! source, or has a price, and whether a face has another ability that tapping it would cost.
//! Also validates which mana-changing effects the game table supports.
//!
//! Implements: none. Classifies mana abilities for the mana solver.

use vellum_card::{
    Ability, AbilityKind, Behavior, CardDef, CostAction, CostPart, CounterKind, Effect, Face, Limit,
};

/// Whether a face has an ability other than those the solver taps for, which tapping it for
/// mana would cost. Abilities that work only from a hand, such as cycling, don't count. A mana
/// ability that does more than add mana ([`is_costly`]) counts too: its source is a class of its
/// own, never interchangeable with a source that only adds the same mana.
pub fn has_other_ability(face: &Face) -> bool {
    face.abilities.iter().any(|a| {
        matches!(a.kind(), AbilityKind::Activated | AbilityKind::Mana)
            && (!is_simple(a) || is_costly(a))
            && !a.cost().does(CostAction::Discard)
            && !is_hand_mana(a)
    })
}

/// Whether a mana ability does more than add its mana ([`Ability::mana_then`]), as "{T}: Add
/// {C}{C}. This land deals 2 damage to you." does: the mana solver taps its source only when
/// the other sources cannot pay.
#[inline]
pub fn is_costly(a: &Ability) -> bool {
    !a.after_mana().is_empty()
}

/// Whether an ability is a mana ability of a card in its owner's hand whose whole cost is
/// exiling that card, as "Exile this card from your hand: Add {R}." is. Its mana is one fixed
/// [`vellum_card::ManaSet`] that may be spent on anything. The mana solver counts such a card
/// in the payer's hand as a source it consumes (`vellum_rules`' `mana::hand`).
#[inline]
pub fn is_hand_mana(a: &Ability) -> bool {
    a.kind() == AbilityKind::Mana
        && a.zones() == vellum_card::ZoneSet::HAND
        && a.cost().mana.is_zero()
        && matches!(a.cost().parts(), [CostPart::This(CostAction::Exile)])
        && a.spend().is_none()
        && a.condition().is_none()
        && a.only_if_you_control().is_none()
        && a.timing() != vellum_card::Timing::AsInstant
        && a.produces().colors != 0
}

/// Whether an ability is one the solver taps for: a mana ability whose whole cost is {T}, and
/// whose mana may be spent on anything. A face with an exhaust mana ability, which can be
/// activated only once, is planned in sequence instead ([`is_planned`]), which reads whether it
/// was used.
#[inline]
pub fn is_simple(a: &Ability) -> bool {
    is_tap_for_mana(a) && a.spend().is_none()
}

/// Whether `a` taps for one unrestricted mana with kinds read from the game state.
#[inline]
pub fn has_dynamic_kinds(a: &Ability) -> bool {
    is_simple(a)
        && matches!(
            a.product(),
            [vellum_card::Term {
                kinds: vellum_card::Kinds::CouldProduce(_)
                    | vellum_card::Kinds::ColorsOfExiledWithThis
                    | vellum_card::Kinds::CommanderIdentity,
                amount: vellum_card::Amount::Fixed(1),
                ..
            }]
        )
}

/// Whether an ability is a mana ability whose whole cost is {T}: [`is_simple`], or one whose
/// mana is restricted, which the solver taps only for a payment the restriction accepts.
#[inline]
pub fn is_tap_for_mana(a: &Ability) -> bool {
    a.kind() == AbilityKind::Mana
        && a.cost().mana.is_zero()
        && matches!(a.cost().parts(), [CostPart::This(CostAction::Tap)])
}

/// Whether an ability is a priced mana ability: one whose cost has a mana part, as "{1}, {T}:
/// Add {W}{U}." does, a part that chooses what pays it ([`CostPart::Chosen`]), as
/// "Sacrifice an artifact: Add {C}{C}." does, or a part that removes a counter from its source
/// ([`removed_counter`]). Paying such a cost may take the mana or the permanents of other
/// sources, or may be possible only as many times as the source has counters, so the plain
/// solver, which taps each source once for nothing more, plans none: they are planned in
/// sequence (see [CR 605.3a]): "A player may activate an activated mana ability whenever they
/// have priority, whenever they are casting a spell or activating an ability that requires a
/// mana payment, or whenever a rule or effect asks for a mana payment".
///
/// [CR 605.3a]: https://yawgatog.com/resources/magic-rules/#R6053a
#[inline]
pub fn is_priced(a: &Ability) -> bool {
    a.kind() == AbilityKind::Mana
        && (!a.cost().mana.is_zero()
            || a.cost()
                .parts()
                .iter()
                .any(|part| matches!(part, CostPart::Chosen(..)))
            || removed_counter(a).is_some())
}

/// The kind of counter a mana ability removes from its source, for one with no mana in its cost
/// whose whole cost is removing one counter of that kind from its source, with or without {T}:
/// "Remove a charge counter from this artifact: Add one mana of any color." or "{T}, Remove a
/// mining counter from this land: Add one mana of any color." Such an ability is an ordinary
/// mana ability (see [CR 605.1a]): "it doesn't require a target ..., it could add mana to a
/// player's mana pool when it resolves, it's not a loyalty ability ..., and its cost and
/// effect don't move any card to or from a library." Its source can pay its cost only
/// while it has a counter of that kind (see [CR 118.3]): "A player can't pay a cost without
/// having the necessary resources to pay it fully." Without {T}, it can be activated once for
/// each such counter.
///
/// [CR 605.1a]: https://yawgatog.com/resources/magic-rules/#R6051a
/// [CR 118.3]: https://yawgatog.com/resources/magic-rules/#R1183
#[inline]
pub fn removed_counter(a: &Ability) -> Option<CounterKind> {
    if a.kind() != AbilityKind::Mana || !a.cost().mana.is_zero() {
        return None;
    }
    match *a.cost().parts() {
        [CostPart::This(CostAction::RemoveCounter(kind))]
        | [
            CostPart::TAP,
            CostPart::This(CostAction::RemoveCounter(kind)),
        ]
        | [
            CostPart::This(CostAction::RemoveCounter(kind)),
            CostPart::TAP,
        ] => Some(kind),
        _ => None,
    }
}

/// Whether only the mana solver's path for planned sequences (`vellum_rules`' `mana::rich`)
/// plans an ability: a priced mana ability ([`is_priced`]), one whose product no one
/// [`vellum_card::ManaSet`] says and whose kinds are not read from the game
/// ([`has_dynamic_kinds`]), or one with a condition ("Activate only if you control three or
/// more artifacts") or an activation limit (exhaust), which the plan reads before it activates
/// the ability.
pub fn is_planned(a: &Ability) -> bool {
    is_priced(a)
        || (a.kind() == AbilityKind::Mana
            && ((a.produces() == vellum_card::ManaSet::NONE && !has_dynamic_kinds(a))
                || a.condition().is_some()
                || a.limit() != Limit::None))
}

/// Whether a mana ability costs a fixed mana price and {T}, with an optional sacrifice of
/// its source. The rich solver pays the price before tapping or sacrificing the source.
pub fn is_tap_with_mana_price(a: &Ability) -> bool {
    a.kind() == AbilityKind::Mana
        && !a.cost().mana.is_zero()
        && a.cost().mana.x == 0
        && (matches!(a.cost().parts(), [CostPart::TAP])
            || (a.cost().does(CostAction::Tap) && has_self_sacrifice_parts(a)))
}

/// Whether a mana ability's whole cost is sacrificing its source, with an optional {T}.
/// A Treasure pays both (see [CR 111.10a]): "{T}, Sacrifice this token: Add one mana of any
/// color." A payment plan consumes the source in either case.
///
/// [CR 111.10a]: https://yawgatog.com/resources/magic-rules/#R11110a
#[inline]
pub fn is_sacrificed(a: &Ability) -> bool {
    a.kind() == AbilityKind::Mana && a.cost().mana.is_zero() && has_self_sacrifice_parts(a)
}

fn has_self_sacrifice_parts(a: &Ability) -> bool {
    matches!(
        a.cost().parts(),
        [CostPart::TAP, CostPart::SACRIFICE]
            | [CostPart::SACRIFICE, CostPart::TAP]
            | [CostPart::SACRIFICE]
    )
}

/// Whether a mana ability sacrifices its source without tapping it.
pub(super) fn is_sacrifice_only(a: &Ability) -> bool {
    is_sacrificed(a) && !a.cost().does(CostAction::Tap)
}

/// Refuses any [`vellum_card::ManaChange`] variant that the engine does not implement yet.
pub(super) fn check_mana_changes(def: &CardDef) -> Result<(), super::TableError> {
    use vellum_card::{Added, ManaChange, Tapped};
    let supported_added = |added: Added| match added {
        Added::Of(mana) => mana.amount > 0 && mana.colors.is_power_of_two(),
        Added::TypeProduced => true,
    };
    let supported_replacement = |change: ManaChange| {
        matches!(change, ManaChange::ReplaceIfAtLeast { min_amount, replacement, .. }
            if min_amount >= 2 && supported_added(Added::Of(replacement)))
    };
    for face in def.faces {
        for ability in face.abilities.iter().chain(face.grants) {
            if let Some(change) = ability.changes_mana() {
                let ok = matches!(
                    *change,
                    ManaChange::Adds {
                        tapped: Tapped::A(_) | Tapped::Your(_) | Tapped::AttachedTo,
                        added,
                    } if supported_added(added)
                ) || matches!(*change, ManaChange::Multiplies { by, .. } if by >= 2)
                    || supported_replacement(*change);
                if !ok {
                    return Err(super::TableError::ManaChange { card: def.name });
                }
            }
            if let Behavior::Data(effect) = ability.body()
                && effect.any(&|instruction| {
                    matches!(
                        instruction,
                        Effect::ChangeMana { change, .. }
                            if !(matches!(
                                **change,
                                ManaChange::Adds {
                                    tapped: Tapped::A(_) | Tapped::Your(_),
                                    added,
                                } if supported_added(added)
                            ) || matches!(**change, ManaChange::Multiplies { by, .. } if by >= 2)
                                || supported_replacement(**change))
                    )
                })
            {
                return Err(super::TableError::ManaChange { card: def.name });
            }
        }
    }
    Ok(())
}

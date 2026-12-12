//! Reference mana production after replacements and triggered additions.
//!
//! Implements: none. Enumerates the mana outcomes for the independent payment reference.

use crate::card::{Amount, CostAction, CostPart, ManaCost, Types};
use crate::filter::Evaluate;
use crate::layout::Layout;
use crate::state::{Payload, State};
use crate::table::GameTable;
use vellum_card::{Added, Behavior, ManaChange, ManaSet, Tapped, Words};

use super::Activation;
use super::production::{reference_could_produce, reference_exiled_colors};

#[derive(Default)]
pub(in crate::reference) struct ReferenceChanges {
    terms: Vec<(u8, u8, bool)>,
    type_produced: u8,
    replacements: Vec<ReferenceReplacement>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReferenceReplacement {
    Multiply(u8),
    Replace(u8, ManaSet),
}

/// Reads fixed additions, same-type additions, multipliers, and replacements independently
/// of the engine's solver. Counts beyond the reference's byte representation are skipped.
#[allow(
    clippy::disallowed_methods,
    clippy::too_many_lines,
    reason = "reads the source card's printed face to look up the ChangeMana instruction data"
)]
pub(in crate::reference) fn live_mana_changes<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Option<ReferenceChanges> {
    let mut terms = Vec::new();
    let mut type_produced = 0u8;
    let mut replacements = Vec::new();
    let is_land = s.derived(slot).types.intersects(Types::LAND);
    let tapped_controller = s.controller(slot);
    let mut record = |added: Added| {
        match added {
            Added::Of(mana) => terms.push((mana.colors, mana.amount, false)),
            Added::TypeProduced => type_produced = type_produced.checked_add(1)?,
        }
        Some(())
    };
    for entry in s.effects() {
        let Payload::Mana(effect) = entry.payload else {
            continue;
        };
        let face = t.def(entry.source).face(effect.face);
        let ability = &face.abilities[effect.ability.index()];
        let Behavior::Data(root) = ability.body() else {
            continue;
        };
        let Some(change) = root.mana_change_at(effect.part) else {
            continue;
        };
        let words = Words::of_changes(effect.colors, effect.lands);
        match *change {
            ManaChange::Adds {
                tapped: Tapped::A(filter),
                added,
            } if filter.matches(s, t, slot, effect.controller, &words) => record(added)?,
            ManaChange::Adds {
                tapped: Tapped::Your(filter),
                added,
            } if tapped_controller == effect.controller
                && filter.matches(s, t, slot, effect.controller, &words) =>
            {
                record(added)?;
            }
            ManaChange::Multiplies { tapped, by }
                if tapped_controller == effect.controller
                    && tapped.matches(s, t, slot, effect.controller, &words) =>
            {
                replacements.push(ReferenceReplacement::Multiply(by));
            }
            ManaChange::ReplaceIfAtLeast {
                tapped,
                min_amount,
                replacement,
            } if is_land && tapped.matches(s, t, slot, effect.controller, &words) => {
                replacements.push(ReferenceReplacement::Replace(min_amount, replacement));
            }
            ManaChange::Adds { .. }
            | ManaChange::Multiplies { .. }
            | ManaChange::ReplaceIfAtLeast { .. } => {}
        }
    }
    for &source_slot in s.battlefield() {
        let source_controller = s.controller(source_slot);
        for (_, a) in s.abilities(t, source_slot) {
            let Some(change) = a.changes_mana() else {
                continue;
            };
            match *change {
                ManaChange::Adds { tapped, added } => {
                    let matches = match tapped {
                        Tapped::A(filter) => {
                            let words = s.words_of(source_slot);
                            filter.matches(s, t, slot, source_controller, &words)
                        }
                        Tapped::Your(filter) => {
                            tapped_controller == source_controller && {
                                let words = s.words_of(source_slot);
                                filter.matches(s, t, slot, source_controller, &words)
                            }
                        }
                        Tapped::AttachedTo => s.object(source_slot).attached_to() == Some(slot),
                    };
                    if matches {
                        record(added)?;
                    }
                }
                ManaChange::ReplaceIfAtLeast {
                    tapped,
                    min_amount,
                    replacement,
                } => {
                    let words = s.words_of(source_slot);
                    if is_land && tapped.matches(s, t, slot, source_controller, &words) {
                        replacements.push(ReferenceReplacement::Replace(min_amount, replacement));
                    }
                }
                ManaChange::Multiplies { tapped, by } => {
                    let words = s.words_of(source_slot);
                    if tapped_controller == source_controller
                        && tapped.matches(s, t, slot, source_controller, &words)
                    {
                        replacements.push(ReferenceReplacement::Multiply(by));
                    }
                }
            }
        }
    }
    Some(ReferenceChanges {
        terms,
        type_produced,
        replacements,
    })
}

pub(in crate::reference) fn intrinsic_activations(
    kinds: u8,
    changes: &ReferenceChanges,
) -> Option<Vec<Activation>> {
    (0..6)
        .map(|k| 1u8 << k)
        .filter(|k| kinds & k != 0)
        .map(|k| changed_activation(ManaCost::NONE, &[(k, 1, false)], false, changes))
        .collect()
}

/// Reads an activation with only a tap or self-sacrifice cost.
pub(in crate::reference) fn activation_on<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    a: &crate::card::Ability,
    changes: &ReferenceChanges,
    words: Words,
) -> Option<Activation> {
    let tapped = a.cost().does(CostAction::Tap);
    let payable = (tapped || a.cost().mana.is_zero())
        && !a.cost().parts().is_empty()
        && a.cost().parts().iter().all(|part| {
            matches!(
                part,
                CostPart::This(
                    CostAction::Tap | CostAction::Sacrifice | CostAction::RemoveCounter(_)
                )
            )
        });
    if !payable {
        return None;
    }
    let mut terms = Vec::new();
    for term in a.product() {
        let n = if let Amount::Fixed(n) = term.amount {
            n
        } else {
            crate::interpret::amount_through(s, t, slot, term.amount, Some(words)).ok()?
        };
        let kinds = match term.kinds {
            vellum_card::Kinds::Fixed(bits) => bits,
            vellum_card::Kinds::CouldProduce(filter) => {
                reference_could_produce(s, t, s.controller(slot), filter, &words)
            }
            vellum_card::Kinds::ColorsOfExiledWithThis => reference_exiled_colors(s, t, slot),
            vellum_card::Kinds::CommanderIdentity => t.commander_identity(s.controller(slot)),
        };
        if kinds != 0 && n != 0 {
            terms.push((kinds, n, term.uniform));
        }
    }
    let mut price =
        crate::continuous::ability_cost::reduced_mana(s, t, s.controller(slot), slot, a);
    if crate::reference::reference_spends_as_any_color(s, t, s.controller(slot), slot) {
        price = price.as_any_color();
    }
    let unchanged = ReferenceChanges::default();
    changed_activation(
        price,
        &terms,
        a.spend().is_some(),
        if tapped { changes } else { &unchanged },
    )
}

/// Enumerates the reference products directly by rewriting the list of mana terms.
pub(in crate::reference) fn changed_activation(
    price: ManaCost,
    terms: &[(u8, u8, bool)],
    restricted: bool,
    changes: &ReferenceChanges,
) -> Option<Activation> {
    if terms.is_empty() {
        return Some(Activation::of(price, &[]));
    }
    let mut result = Activation {
        price,
        makes: Vec::new(),
    };
    let mut frontier = vec![(terms.to_vec(), changes.replacements.clone())];
    let mut seen = Vec::new();
    while let Some((terms, unused)) = frontier.pop() {
        let total: usize = terms
            .iter()
            .map(|&(_, amount, _)| usize::from(amount))
            .sum();
        let mut next_found = false;
        for (i, &effect) in unused.iter().enumerate() {
            if unused[..i].contains(&effect) || total == 0 {
                continue;
            }
            let next = match effect {
                ReferenceReplacement::Replace(min, mana) if total >= usize::from(min) => {
                    vec![(mana.colors, mana.amount, false)]
                }
                ReferenceReplacement::Replace(..) => continue,
                ReferenceReplacement::Multiply(by) => {
                    let mut next = Vec::new();
                    for &(kinds, amount, uniform) in &terms {
                        if kinds.is_power_of_two() || uniform {
                            next.push((kinds, amount.checked_mul(by)?, uniform));
                        } else {
                            next.extend(std::iter::repeat_n(
                                (kinds, by, true),
                                usize::from(amount),
                            ));
                        }
                    }
                    next
                }
            };
            next_found = true;
            let mut left = unused.clone();
            left.remove(i);
            let state = (next, left);
            if !seen.contains(&state) {
                if seen.len() >= 512 {
                    return None;
                }
                seen.push(state.clone());
                frontier.push(state);
            }
        }
        if !next_found {
            let activation = with_additions(price, &terms, restricted, changes);
            for made in activation.makes {
                if !result.makes.contains(&made) {
                    result.makes.push(made);
                }
            }
        }
    }
    Some(result)
}

fn with_additions(
    price: ManaCost,
    own_terms: &[(u8, u8, bool)],
    restricted: bool,
    changes: &ReferenceChanges,
) -> Activation {
    let extra_terms = changes.terms.as_slice();
    let type_produced = changes.type_produced;
    if type_produced == 0 {
        return Activation::of_split(price, own_terms, extra_terms, restricted);
    }
    // Expand the product to concrete colors before adding triggered mana.
    let mut makes: Vec<Vec<u8>> = vec![Vec::new()];
    for &(kinds, amount, uniform) in own_terms {
        let single_kinds: Vec<u8> = (0..6)
            .map(|k| 1u8 << k)
            .filter(|k| kinds & k != 0)
            .collect();
        if uniform || amount == 1 || single_kinds.len() == 1 {
            makes = makes
                .iter()
                .flat_map(|made| {
                    single_kinds.iter().map(move |&kind| {
                        let mut more = made.clone();
                        more.extend(std::iter::repeat_n(kind, usize::from(amount)));
                        more
                    })
                })
                .collect();
        } else {
            for _ in 0..amount {
                makes = makes
                    .iter()
                    .flat_map(|made| {
                        single_kinds.iter().map(move |&kind| {
                            let mut more = made.clone();
                            more.push(kind);
                            more
                        })
                    })
                    .collect();
            }
        }
    }
    let mut result_makes = Vec::with_capacity(makes.len());
    for made in makes {
        let produced_mask = made.iter().copied().fold(0u8, |acc, k| acc | k);
        let (mut unres, res) = if restricted {
            (Vec::new(), made)
        } else {
            (made, Vec::new())
        };
        for &(kinds, amount, _) in extra_terms {
            unres.extend(std::iter::repeat_n(kinds, usize::from(amount)));
        }
        unres.extend(std::iter::repeat_n(
            produced_mask,
            usize::from(type_produced),
        ));
        let pair = (unres, res);
        if !result_makes.contains(&pair) {
            result_makes.push(pair);
        }
    }
    Activation {
        price,
        makes: result_makes,
    }
}

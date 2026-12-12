//! The abilities each permanent was granted and their wording, checked against the static
//! abilities on the battlefield and the Effects store without using [`State::grant_rows`].
//!
//! Implements: none. Checks the layers' table of grants against a reference calculation.

use vellum_card::{Lends, LentFrom, Words, Zone};

use crate::card::{AbilityKind, Modification, ObjectAbility, Objects};
use crate::filter::Evaluate;
use crate::ids::{CardId, SlotId};
use crate::invariants::{At, Violation};
use crate::layout::{Layout, Queue};
use crate::state::{Characteristics, Flag, GrantRef, LayerChange, LinkKind, Permanents, State};
use crate::table::{Capability, GameTable};

use super::check;

/// The grants and wording each permanent has, against those [`reference_grants`] finds for it.
/// A removal makes the order of layer 6 matter, which a multiset does not see. Text changes
/// finish first (see [CR 613.1c]): "Layer 3: Text-changing effects are applied."
/// The check can therefore read the final words of each grantor.
///
/// [CR 613.1c]: https://yawgatog.com/resources/magic-rules/#R6131c
pub(super) fn check_grants<L: Layout>(s: &State<L>, t: &GameTable) -> Result<(), Violation> {
    if !t.can(Capability::Grants)
        || s.any_abilities_lost()
        || t.can(Capability::Merges)
        || t.can(Capability::GrantsLayerEffect)
    {
        return Ok(());
    }
    for &slot in s.battlefield() {
        let Some((mut expected, mut expected_lent)) = reference_grants(s, t, slot) else {
            continue;
        };
        let mut found = Vec::new();
        let mut found_lent: Vec<(usize, u8, usize)> = Vec::new();
        for (ability, _) in s.abilities(t, slot) {
            match ability {
                ObjectAbility::Granted(k) => {
                    if let Some(g) = s.granted_ability(slot, k) {
                        found.push((g, s.ability_words(slot, ability)));
                    }
                }
                ObjectAbility::Lent(..) => {
                    if let Some((card, face, index, _)) = s.lent_ability(t, slot, ability) {
                        found_lent.push((card.index(), face.get(), index.index()));
                    }
                }
                ObjectAbility::Own(_) | ObjectAbility::Merged(..) => {}
            }
        }
        let grants_match = found.len() == expected.len()
            && found.iter().all(|grant| {
                if let Some(index) = expected.iter().position(|candidate| candidate == grant) {
                    expected.swap_remove(index);
                    true
                } else {
                    false
                }
            });
        check(
            grants_match,
            "granted abilities or their wording differ from the effects that grant them",
            Some(At::Slot(slot.index())),
        )?;
        expected_lent.sort_unstable();
        found_lent.sort_unstable();
        check(
            found_lent == expected_lent,
            "lent abilities differ from the static abilities that lend them",
            Some(At::Slot(slot.index())),
        )?;
    }
    Ok(())
}

/// One lent ability's identity: its lending card index, face index and ability index.
type LentKey = (usize, u8, usize);

/// Identical grants can have different text when their sources have different wording.
type Grants<L> = Vec<(GrantRef<L>, Words)>;

/// The abilities granted and lent to the permanent in `slot`, in no order: those the exceptions
/// of a copy effect give it, those of each static ability of a permanent on the battlefield that
/// affects it, and those of each effect of a resolved spell or ability on it. `None` where
/// the reference cannot say: a static ability with a condition, one that affects permanents
/// in a way it does not read, or one whose filter reads power, toughness or abilities, which
/// the layers read as layer 6 applies and not as they finally are.
fn reference_grants<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> Option<(Grants<L>, Vec<LentKey>)> {
    let mut grants = Grants::new();
    if s.object(slot).flags().has(Flag::Copy) {
        for grant in s.copy_grants(t, slot) {
            grants.push((grant, s.words_of(slot)));
        }
    }
    let mut lent: Vec<LentKey> = Vec::new();
    let late = Characteristics::PT
        .union(Characteristics::ADDS_ABILITIES)
        .union(Characteristics::REMOVES_ABILITIES);
    for &from in s.battlefield() {
        let card = s.definition(from).record(t).0;
        for (_, ability) in s.abilities(t, from) {
            let Some(spec) = ability.layer() else {
                continue;
            };
            let has_grant_or_lend = spec
                .modifications
                .iter()
                .any(|m| matches!(m, Modification::Grant(_) | Modification::Lend(_)));
            if !has_grant_or_lend {
                continue;
            }
            if spec.condition.is_some() {
                return None;
            }
            let you = s.controller(from);
            let words = s.words_of(from);
            let affects = match spec.affected {
                Objects::This => from == slot,
                Objects::AttachedTo => s.object(from).attached_to() == Some(slot),
                Objects::All { filter, .. } | Objects::Everywhere(filter) => {
                    if crate::continuous::layers::filter_reads(filter).intersects(late) {
                        return None;
                    }
                    filter.matches(s, t, slot, you, &words)
                }
                Objects::Other(&Objects::All { filter, .. }) => {
                    if crate::continuous::layers::filter_reads(filter).intersects(late) {
                        return None;
                    }
                    from != slot && filter.matches(s, t, slot, you, &words)
                }
                Objects::Target(_)
                | Objects::Those
                | Objects::Each
                | Objects::LastOfThose
                | Objects::TriggeredOn
                | Objects::TriggeredOnIn(_)
                | Objects::ExiledWithThis
                | Objects::Pair
                | Objects::LibraryTop { .. }
                | Objects::Matching(..)
                | Objects::ExceptThose(_)
                | Objects::PutOntoBattlefieldWithThis
                | Objects::Convoked
                | Objects::DrawnThisTurn(_)
                | Objects::Carried
                | Objects::CarriedYouControl
                | Objects::InZoneOf { .. }
                | Objects::CardsIn { .. }
                | Objects::Paid(_)
                | Objects::Other(_) => return None,
            };
            if affects {
                for &m in spec.modifications {
                    if let Modification::Grant(grant) = m {
                        grants.push((GrantRef { card, grant }, words));
                    } else if let Modification::Lend(spec) = m {
                        collect_lent(s, t, from, you, &words, spec, &mut lent)?;
                    }
                }
            }
        }
    }
    for (e, on, change) in s.layer_effects() {
        let LayerChange::Grant(grant, words) = change else {
            continue;
        };
        let affects = match on {
            Permanents::One(object) => object.slot == slot && s.is_current(object),
            Permanents::Set(set) => s.locked_in(set).contains(slot),
        };
        if affects {
            let grant = GrantRef {
                card: e.source,
                grant,
            };
            grants.push((grant, words));
        }
    }
    Some((grants, lent))
}

/// Appends each ability lent by `spec` from `from` to `out`.
fn collect_lent<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    from: L::Slot,
    you: crate::ids::Seat,
    words: &vellum_card::Words,
    spec: &vellum_card::Lent,
    out: &mut Vec<LentKey>,
) -> Option<()> {
    let (pool, filter) = match spec.from {
        LentFrom::ExiledWithThis(f) => (s.linked(LinkKind::ExiledWith, s.object_ref(from)), f),
        LentFrom::Graveyards(f) => (s.in_zone(Zone::Graveyard), f),
    };
    let matching = pool.filter(|c| filter.matches(s, t, c, you, words));
    let ordered = s.in_game_order(t, matching).ok()?;
    for &c in ordered.as_slice() {
        let (l_card, l_face) = s.definition(c).record(t);
        for (ability, a) in s.abilities(t, c) {
            let ObjectAbility::Own(i) = ability else {
                continue;
            };
            let matches_kind = match spec.which {
                Lends::Activated => matches!(a.kind(), AbilityKind::Activated | AbilityKind::Mana),
            };
            if matches_kind {
                out.push((l_card.index(), l_face.get(), i.index()));
            }
        }
    }
    Some(())
}

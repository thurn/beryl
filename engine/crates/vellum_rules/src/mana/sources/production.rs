//! Mana that fits in the plain solver's source classes.
//!
//! Implements: none. Classifies the production of available mana abilities.

use crate::card::{AbilityIx, CostAction, Face, ManaSet, ObjectAbility, Timing};
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::{AbilityMask as _, Derived, State};
use crate::table::{
    Capability, FaceFacts, GameTable, ManaFace, has_other_ability, is_sacrificed, is_simple,
};

use super::super::changes;
use super::{allowed, can_tap};

/// What a source `player` controls makes, if the permanent in `slot`, whose derived
/// characteristics are `d`, is one: the kinds of mana, how much, whether it has another
/// ability, and whether making it sacrifices the source.
#[inline]
pub(in crate::mana) fn source<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    d: &Derived<L>,
) -> Option<(u8, u8, bool, bool)> {
    source_unless_changed(s, t, player, slot, d, |mana| {
        s.has_mana_changes()
            && needs_change_scan(s, t, slot, d, mana)
            && changes::matches_any(s, t, slot)
    })
}

/// A threshold greater than one cannot affect printed single-mana abilities when the game
/// has no other way to change how much mana their tap produces.
#[inline]
pub(in crate::mana) fn needs_change_scan<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    d: &Derived<L>,
    facts: FaceFacts,
) -> bool {
    t.can(Capability::ManaChangesOne)
        || (d.types.intersects(vellum_card::Types::LAND)
            && (facts.taps_for_multiple() || !s.makes_card_mana_with(slot, d)))
}

/// Lets the payment's source scan reuse the changes it found when it collects rich activations.
#[allow(
    clippy::inline_always,
    reason = "shares the candidate checks with the source scan"
)]
#[inline(always)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads a permanent's face up, which the table's facts describe"
)]
pub(in crate::mana) fn source_unless_changed<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    d: &Derived<L>,
    changes_mana: impl FnOnce(FaceFacts) -> bool,
) -> Option<(u8, u8, bool, bool)> {
    // Looked up only past the table's facts, which most permanents stop at.
    let face = || s.definition(slot).face(t);
    let facts = s.definition(slot).facts(t);
    let mana = facts.mana;
    // The table's facts stand in for reading the face, for a permanent that makes its card's
    // mana: they must say what reading it would. One that lost an ability, or whose land
    // types an effect changed, is read ability by ability (see CR 613.1f, see CR 305.7), as is a
    // merged permanent, which has the abilities of the cards under it too (see CR 702.140e).
    let card_mana = || s.makes_card_mana_with(slot, d);
    debug_assert!(
        mana != ManaFace::Not
            || !card_mana()
            || read_source(s, t, player, slot, face(), mana).is_none(),
        "a face the table calls no source makes mana"
    );
    if mana == ManaFace::Not && card_mana() {
        return None;
    }
    if !can_tap(s, player, slot, d) {
        return if t.can(Capability::SacrificeAlternative) && d.controller == player {
            sacrifice_without_tap(s, t, player, slot)
                .map(|(_, made)| (made.colors, made.amount, false, true))
        } else {
            None
        };
    }
    if changes_mana(facts) {
        return None;
    }
    if mana == ManaFace::Not
        && !t.can_either(Capability::PricedMana, Capability::ManaChanges)
        && !merged(s, t, slot)
        && let Some(kinds) = s.fixed_mana_granted(d)
    {
        let plain = Some((kinds, 1, has_other_ability(face()), false));
        debug_assert_eq!(plain, read_source(s, t, player, slot, face(), mana));
        return plain;
    }
    if let ManaFace::Plain {
        kinds,
        amount,
        other,
    } = mana
        && card_mana()
    {
        let plain = Some((kinds, amount, other, false));
        debug_assert_eq!(
            plain,
            read_source(s, t, player, slot, face(), mana),
            "a plain source's mana, as the table has it"
        );
        return plain;
    }
    // Past the plain faces, which most sources are: the rich path plans a priced face.
    if mana == ManaFace::Priced && card_mana() {
        return None;
    }
    if let Some(plain) = with_added_land_mana(s, t, player, slot, d, face, mana) {
        return Some(plain);
    }
    if s.any_abilities_lost() && { d.lost } == L::AbilityMask::ALL {
        return lost_every_ability(s, t, player, slot, face(), mana);
    }
    read_source(s, t, player, slot, face(), mana)
}

/// What [`read_source`] would find of a land whose mana differs from its card's only by the
/// mana abilities of basic land types an effect added, as every land under Yavimaya, Cradle
/// of Growth makes {G} too ([`State::added_land_mana`]): the table's facts with those kinds,
/// for a face that makes one mana at a time or none. `None` for any other permanent, which is
/// read ability by ability.
#[inline]
fn with_added_land_mana<'t, L: Layout>(
    s: &State<L>,
    t: &'t GameTable,
    player: Seat,
    slot: L::Slot,
    d: &Derived<L>,
    face: impl Fn() -> &'t Face,
    mana: ManaFace,
) -> Option<(u8, u8, bool, bool)> {
    let plain = match mana {
        ManaFace::Plain {
            kinds,
            amount: 1,
            other,
        } => (kinds | s.added_land_mana(slot, d)?, 1, other, false),
        // A face that makes no mana of its own makes only the added types' mana.
        ManaFace::Not => match s.added_land_mana(slot, d)? {
            0 => return None,
            added => (added, 1, has_other_ability(face()), false),
        },
        ManaFace::Plain { .. } | ManaFace::Read { .. } | ManaFace::Priced => return None,
    };
    debug_assert_eq!(
        Some(plain),
        read_source(s, t, player, slot, face(), mana),
        "a land's mana with its added basic land types'"
    );
    Some(plain)
}

/// [`read_source`] for a permanent that has lost every ability of its face, as a nonbasic
/// land under Blood Moon has. A land whose land types an effect set loses "all abilities
/// generated from its rules text" and gains "the appropriate mana ability for each new basic
/// land type" (see [CR 305.7]). In a game where no card grants or lends an ability, no object has
/// the abilities of another face and no mana ability is priced or changed, those intrinsic
/// mana abilities are all it has, so its mana is read without walking its face's abilities.
///
/// Out of line: only a game with an effect that removes every ability comes here.
///
/// [CR 305.7]: https://yawgatog.com/resources/magic-rules/#R3057
#[cold]
#[inline(never)]
fn lost_every_ability<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: &Face,
    facts: ManaFace,
) -> Option<(u8, u8, bool, bool)> {
    let kinds = s.intrinsic_mana(t, slot);
    if kinds == 0
        || t.can_either(Capability::Grants, Capability::OtherFaceAbilities)
        || t.can_either(Capability::GrantsMana, Capability::PricedMana)
        || t.can(Capability::ManaChanges)
    {
        return read_source(s, t, player, slot, face, facts);
    }
    // A merged permanent's other cards may have other abilities: it is a class of its own,
    // as `read_source` makes it.
    let other = facts.other().unwrap_or_else(|| has_other_ability(face)) || merged(s, t, slot);
    let intrinsic = Some((kinds, 1, other, false));
    debug_assert_eq!(intrinsic, read_source(s, t, player, slot, face, facts));
    intrinsic
}

/// Whether the permanent in `slot` is a merged permanent with the abilities of the cards
/// under it ([`ObjectAbility::Merged`]): never, after one test, in a game with no card that
/// merges.
#[inline]
fn merged<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    t.can(Capability::Merges) && s.has(slot, ObjectAbility::Merged(0, AbilityIx::new(0)))
}

/// Amount and whether the source is consumed by its mana activation, for payment previews.
#[must_use]
pub fn mana_contribution<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
) -> Option<(u8, bool)> {
    source(s, t, player, slot, s.derived(slot)).map(|(_, amount, _, consumed)| (amount, consumed))
}

/// The fixed production of a source that can sacrifice itself without tapping.
#[cold]
#[inline(never)]
pub(in crate::mana) fn sacrifice_without_tap<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
) -> Option<(ObjectAbility, ManaSet)> {
    let (ability, a) = s.abilities(t, slot).find(|&(ability, a)| {
        is_sacrificed(a)
            && a.timing() != Timing::AsInstant
            && !a.cost().does(CostAction::Tap)
            && a.produces().colors != 0
            && allowed(s, t, slot, a, player, || s.ability_words(slot, ability))
    })?;
    Some((ability, a.produces()))
}

/// What [`source`] finds, read from the face of an untapped source `player` controls that may
/// tap for mana now, the permanent in `slot`: of the abilities it has
/// ([`State::abilities`]), with the intrinsic mana abilities of its basic land types
/// ([`State::intrinsic_mana`]), each of which makes one mana of its kind.
fn read_source<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: &Face,
    facts: ManaFace,
) -> Option<(u8, u8, bool, bool)> {
    let mut kinds = s.intrinsic_mana(t, slot);
    let mut amount = u8::from(kinds != 0);
    // A source whose mana depends on other permanents, as Floodfarm Verge's {U}, is a class
    // of its own: tapping it rather than another making the same mana now can leave
    // different mana for later.
    let mut conditional = false;
    if t.can_either(Capability::PricedMana, Capability::ManaChanges)
        && super::super::rich::has_rich_ability(s, t, slot)
    {
        return None;
    }
    let mut abilities = s.abilities(t, slot);
    for (ability, a) in abilities.clone().filter(|(_, a)| is_simple(a)) {
        let words = || s.ability_words(slot, ability);
        if a.only_if_you_control().is_some() || a.condition().is_some() {
            conditional = true;
            if !allowed(s, t, slot, a, player, words) {
                continue;
            }
        }
        let made = a.produces();
        let (k, n) = if made == crate::card::ManaSet::NONE && crate::table::has_dynamic_kinds(a) {
            conditional = true;
            let kinds = changes::dynamic_kinds(s, t, slot, a, &words());
            (kinds, u8::from(kinds != 0))
        } else {
            (made.colors, made.amount)
        };
        if n > 0 {
            kinds |= k;
            if amount != 0 && amount != n {
                // Mana abilities of different amounts and, with an intrinsic one, different
                // kinds, as Ancient Tomb's {C}{C} under Urborg, Tomb of Yawgmoth's {B}: the
                // class says the smaller amount of the union of their kinds, which never
                // says that the source pays what it cannot (`capacity`'s rule for twins).
                // It is a class of its own, as a conditional source is.
                conditional = true;
                amount = amount.min(n);
            } else {
                amount = n;
            }
        }
    }
    if kinds == 0 {
        // The source's available mana ability sacrifices it.
        let (_, a) = abilities.find(|&(ability, a)| {
            is_sacrificed(a)
                && a.timing() != Timing::AsInstant
                && allowed(s, t, slot, a, player, || s.ability_words(slot, ability))
        })?;
        debug_assert!(
            a.produces().amount == 1 || a.produces().colors.is_power_of_two(),
            "a source of several mana makes one kind"
        );
        return Some((a.produces().colors, a.produces().amount, false, true));
    }
    debug_assert!(
        amount == 1 || kinds.is_power_of_two(),
        "a source of several mana makes one kind"
    );
    // A merged permanent's other cards may have other abilities: it is a class of its own.
    let face_other = facts.other().unwrap_or_else(|| has_other_ability(face));
    let other = face_other || merged(s, t, slot);
    Some((kinds, amount, conditional || other, false))
}

/// A face without a mana ability needs the rich scan only if its current abilities may
/// differ from the face's, or if the face has a restricted ability.
pub(in crate::mana) fn may_have_rich_mana<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
) -> bool {
    let facts = s.definition(slot).facts(t);
    facts.mana != ManaFace::Not
        || facts.has_restricted_mana
        || t.can(Capability::GrantsMana)
        || !s.makes_card_mana(t, slot)
}

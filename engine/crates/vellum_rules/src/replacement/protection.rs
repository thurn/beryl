//! Protection (see [CR 702.16]): what a permanent with protection from a quality is safe from.
//!
//! A permanent's protection is part of its layer results (`Derived::protection`), given in
//! layer 6 by the effects that grant it. A class of source, such as creatures, is read from
//! the permanent's own face instead ([`vellum_card::Protection`]). Each of the four parts of the ability is read where the rule
//! it changes is:
//!
//! - damage (see [CR 702.16e]), a prevention effect applied to the damage proposal
//!   ([`crate::replacement::damage`]);
//! - targets ([CR 702.16b]), as they are chosen and again as the spell or ability resolves
//!   ([`crate::casting::targets`]'s candidates);
//! - Auras and Equipment (see [CR 702.16c] and see [CR 702.16d]), as state-based actions
//!   ([`crate::sba`]);
//! - blockers ([CR 702.16f]), as blocks are declared ([`crate::combat`]).
//!
//! While no effect gives protection, the layers leave [`Replaces::PROTECTION`] clear and each
//! test here is one AND ([`State::may_protect`]).
//!
//! Implements: CR 702.16a, CR 702.16b, CR 702.16f
//!
//! [CR 702.16]: https://yawgatog.com/resources/magic-rules/#R70216
//! [CR 702.16b]: https://yawgatog.com/resources/magic-rules/#R70216b
//! [CR 702.16c]: https://yawgatog.com/resources/magic-rules/#R70216c
//! [CR 702.16d]: https://yawgatog.com/resources/magic-rules/#R70216d
//! [CR 702.16e]: https://yawgatog.com/resources/magic-rules/#R70216e
//! [CR 702.16f]: https://yawgatog.com/resources/magic-rules/#R70216f
//! [`Replaces::PROTECTION`]: crate::replacement::event::Replaces::PROTECTION

use vellum_card::{AbilityIx, Colors, Modification, Protection, SourceClass, Types, Zone};

use crate::bitboard::Bitboard;
use crate::layout::Layout;
use crate::state::State;
use crate::table::{Capability, GameTable};
use vellum_kernel::reference::Permanent;

/// Whether the object in `slot` is a permanent with protection from `source`
/// ([`protected_from`]): the question each part of protection but targeting asks of one
/// permanent. Damage from such a source is prevented ([`crate::replacement::damage`]), an Aura
/// or Equipment with its quality can't be attached ([`crate::actions::attach`]), and a creature
/// with its quality can't block it ([CR 702.16f]): "Attacking creatures with protection can’t be
/// blocked by creatures that have the stated quality."
///
/// [CR 702.16f]: https://yawgatog.com/resources/magic-rules/#R70216f
#[inline]
pub(crate) fn protected<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    source: L::Slot,
) -> bool {
    s.may_protect() && protected_cold(s, t, slot, source, false)
}

/// [`protected`] once an effect gives protection, out of line. `casting` says that `source` is
/// a spell whose targets are being chosen, which may not be on the stack yet.
#[cold]
#[inline(never)]
fn protected_cold<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    source: L::Slot,
    casting: bool,
) -> bool {
    s.permanent_at(slot)
        .is_some_and(|permanent| protected_from(s, t, permanent, source, casting))
}

/// Whether `permanent` has protection from `source`: from one of the colors `source` has, or
/// from a class of source `source` is in ([CR 702.16a]): "This quality is usually a color (as
/// in “protection from black”) but can be any characteristic value or information." A source
/// on the battlefield has the colors of its layer results, and a spell or a card elsewhere
/// those of its face ([`State::colors`]). `casting` is as for [`protected_cold`].
///
/// [CR 702.16a]: https://yawgatog.com/resources/magic-rules/#R70216a
#[inline]
fn protected_from<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    permanent: Permanent<L>,
    source: L::Slot,
    casting: bool,
) -> bool {
    let protection = s.protection(permanent);
    (protection != Colors::NONE && protection.intersects(s.colors(t, source)))
        || (t.can(Capability::ClassProtection)
            && protected_by_class(s, t, permanent, source, casting))
}

/// Whether `permanent` has protection from a class of source ([`Protection::From`]) that
/// `source` is in. The layer results have no room for a class, so it is read from the static
/// abilities of the permanent's face that give the permanent protection and that it has not
/// lost ([`State::has_ability`]); the card table refuses a class of protection said anywhere
/// else.
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "the class of a protection is read from the face whose ability gives it"
)]
fn protected_by_class<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    permanent: Permanent<L>,
    source: L::Slot,
    casting: bool,
) -> bool {
    let slot = permanent.slot();
    let face = s.copiable(slot).face(t);
    (face.abilities.iter().enumerate()).any(|(i, ability)| {
        let Some(spec) = ability.layer() else {
            return false;
        };
        let mut classes = spec.modifications.iter().filter_map(|m| {
            if let Modification::AddProtection(Protection::From(class)) = m {
                Some(*class)
            } else {
                None
            }
        });
        let own = u8::try_from(i).is_ok_and(|i| s.has_ability(slot, AbilityIx::new(i)));
        own && classes.any(|class| in_class(s, t, source, casting, class))
    })
}

/// Whether `source` is in `class`. A card type or subtype is read in any zone ([CR 702.16a]): "If the
/// quality is a card type, subtype, or supertype, the ability applies to sources that are
/// permanents with that card type, subtype, or supertype and to any sources not on the
/// battlefield that are of that card type, subtype, or supertype." A spell is an object on
/// the stack (see [CR 112.1]): "A spell is a card on the stack."; an ability on the stack has
/// no slot of its own, and its source is its permanent or card. A spell whose targets are
/// being chosen (`casting`) is one too, though the engine asks whether it could choose them
/// before it moves the card to the stack.
///
/// [CR 702.16a]: https://yawgatog.com/resources/magic-rules/#R70216a
/// [CR 112.1]: https://yawgatog.com/resources/magic-rules/#R1121
fn in_class<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    source: L::Slot,
    casting: bool,
    class: SourceClass,
) -> bool {
    let types = || s.types(t, source);
    match class {
        SourceClass::ColoredSpells => {
            (casting || s.object(source).zone() == Zone::Stack)
                && s.colors(t, source) != Colors::NONE
        }
        SourceClass::Creatures => types().contains(Types::CREATURE),
        SourceClass::Instants => types().contains(Types::INSTANT),
        SourceClass::Artifacts => types().contains(Types::ARTIFACT),
        // A creature type is had by permanents and cards, and a changeling has every one (see
        // CR 702.73a). A player is no object, so is never such a source.
        SourceClass::Subtype(subtype) => s.has_subtype(t, source, subtype),
    }
}

/// `objects` without the permanents that have protection from what is choosing targets
/// ([CR 702.16b]): "A permanent or player with protection can’t be targeted by spells with the
/// stated quality and can’t be targeted by abilities from a source with the stated quality."
/// `source` is the source of the ability choosing, and `spell` the spell choosing, which an
/// ability has none of.
///
/// [CR 702.16b]: https://yawgatog.com/resources/magic-rules/#R70216b
#[inline]
pub(crate) fn targetable_by<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    objects: Bitboard<L::Slot>,
    source: Option<L::Slot>,
    spell: Option<L::Slot>,
) -> Bitboard<L::Slot> {
    match source.or(spell) {
        Some(from) if s.may_protect() => unprotected(s, t, objects, from, source.is_none()),
        _ => objects,
    }
}

/// [`targetable_by`] while an effect gives protection, out of line.
#[cold]
#[inline(never)]
fn unprotected<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    objects: Bitboard<L::Slot>,
    source: L::Slot,
    casting: bool,
) -> Bitboard<L::Slot> {
    objects.filter(|slot| !protected_cold(s, t, slot, source, casting))
}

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

use vellum_card::{AbilityIx, Colors, FaceIx, Modification, Protection, SourceClass, Types, Zone};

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
    s.may_protect() && protected_cold(s, t, slot, Source::object(source))
}

/// The source protection is asked about: an object as it is, or a spell whose targets are being
/// chosen. Such a spell may not be on the stack yet (`casting`), and then `face` is the face it
/// will have there: a card in a hidden or face-down state, such as a foretold card face down in
/// exile, has no characteristics until it is turned face up to be cast (see [CR 708.2]):
/// "Face-down spells and face-down permanents have no characteristics other than those listed
/// by the ability or rules that allowed the spell or permanent to be face down." The face of a
/// card with several faces is the one being cast, not the one it shows in its zone.
///
/// [CR 708.2]: https://yawgatog.com/resources/magic-rules/#R7082
#[derive(Clone, Copy)]
struct Source<L: Layout> {
    slot: L::Slot,
    casting: bool,
    face: Option<FaceIx>,
}

impl<L: Layout> Source<L> {
    fn object(slot: L::Slot) -> Self {
        Self {
            slot,
            casting: false,
            face: None,
        }
    }

    fn colors(self, s: &State<L>, t: &GameTable) -> Colors {
        match self.face {
            Some(face) => s.copiable(self.slot).turned(t, face).colors(t),
            None => s.colors(t, self.slot),
        }
    }

    fn types(self, s: &State<L>, t: &GameTable) -> Types {
        match self.face {
            Some(face) => s.copiable(self.slot).turned(t, face).types(t),
            None => s.types(t, self.slot),
        }
    }

    fn has_subtype(self, s: &State<L>, t: &GameTable, subtype: vellum_card::Subtype) -> bool {
        match self.face {
            Some(face) => {
                (s.copiable(self.slot).turned(t, face).subtypes(t)).contains(t.subtypes(), subtype)
            }
            None => s.has_subtype(t, self.slot, subtype),
        }
    }
}

/// [`protected`] once an effect gives protection, out of line.
#[cold]
#[inline(never)]
fn protected_cold<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    source: Source<L>,
) -> bool {
    s.permanent_at(slot)
        .is_some_and(|permanent| protected_from(s, t, permanent, source))
}

/// Whether `permanent` has protection from `source`: from one of the colors `source` has, or
/// from a class of source `source` is in ([CR 702.16a]): "This quality is usually a color (as
/// in “protection from black”) but can be any characteristic value or information." A source
/// on the battlefield has the colors of its layer results, and a spell or a card elsewhere
/// those of its face ([`State::colors`]), or of the face it is being cast with ([`Source`]).
///
/// [CR 702.16a]: https://yawgatog.com/resources/magic-rules/#R70216a
#[inline]
fn protected_from<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    permanent: Permanent<L>,
    source: Source<L>,
) -> bool {
    let protection = s.protection(permanent);
    (protection != Colors::NONE && protection.intersects(source.colors(s, t)))
        || (t.can(Capability::ClassProtection) && protected_by_class(s, t, permanent, source))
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
    source: Source<L>,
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
        own && classes.any(|class| in_class(s, t, source, class))
    })
}

/// Whether `source` is in `class`. A card type or subtype is read in any zone ([CR 702.16a]): "If the
/// quality is a card type, subtype, or supertype, the ability applies to sources that are
/// permanents with that card type, subtype, or supertype and to any sources not on the
/// battlefield that are of that card type, subtype, or supertype." A spell is an object on
/// the stack (see [CR 112.1]): "A spell is a card on the stack."; an ability on the stack has
/// no slot of its own, and its source is its permanent or card. A spell whose targets are
/// being chosen ([`Source`]'s `casting`) is one too, though the engine asks whether it could
/// choose them before it moves the card to the stack.
///
/// [CR 702.16a]: https://yawgatog.com/resources/magic-rules/#R70216a
/// [CR 112.1]: https://yawgatog.com/resources/magic-rules/#R1121
fn in_class<L: Layout>(s: &State<L>, t: &GameTable, source: Source<L>, class: SourceClass) -> bool {
    let types = || source.types(s, t);
    match class {
        SourceClass::ColoredSpells => {
            (source.casting || s.object(source.slot).zone() == Zone::Stack)
                && source.colors(s, t) != Colors::NONE
        }
        SourceClass::Creatures => types().contains(Types::CREATURE),
        SourceClass::Instants => types().contains(Types::INSTANT),
        SourceClass::Artifacts => types().contains(Types::ARTIFACT),
        // A creature type is had by permanents and cards, and a changeling has every one (see
        // CR 702.73a). A player is no object, so is never such a source.
        SourceClass::Subtype(subtype) => source.has_subtype(s, t, subtype),
    }
}

/// `objects` without the permanents that have protection from what is choosing targets
/// ([CR 702.16b]): "A permanent or player with protection can’t be targeted by spells with the
/// stated quality and can’t be targeted by abilities from a source with the stated quality."
/// `source` is the source of the ability choosing, and `spell` the spell choosing, which an
/// ability has none of. `cast_face` is the face a spell not yet on the stack will be cast with,
/// whose characteristics it is read with ([`Source`]).
///
/// [CR 702.16b]: https://yawgatog.com/resources/magic-rules/#R70216b
#[inline]
pub(crate) fn targetable_by<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    objects: Bitboard<L::Slot>,
    source: Option<L::Slot>,
    spell: Option<L::Slot>,
    cast_face: Option<FaceIx>,
) -> Bitboard<L::Slot> {
    if !s.may_protect() {
        return objects;
    }
    let from = match (source, spell) {
        (Some(slot), _) => Source::object(slot),
        (None, Some(slot)) => Source {
            slot,
            casting: true,
            face: cast_face,
        },
        (None, None) => return objects,
    };
    unprotected(s, t, objects, from)
}

/// [`targetable_by`] while an effect gives protection, out of line.
#[cold]
#[inline(never)]
fn unprotected<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    objects: Bitboard<L::Slot>,
    source: Source<L>,
) -> Bitboard<L::Slot> {
    objects.filter(|slot| !protected_cold(s, t, slot, source))
}

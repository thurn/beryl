//! A spell's card leaving the stack, as the spell resolves or without its resolving, and the
//! keywords that change where it goes: buyback and rebound as it resolves, and aftermath
//! whenever it leaves.
//!
//! Implements: CR 702.27a, CR 702.88a, CR 702.127a

use vellum_kernel::reference::Spell;

use crate::card::{AbilityIx, CastingOption, Castings, FaceIx};
use crate::fixed::Full;
use crate::layout::Layout;
use crate::replacement::event::{self, Reason, Sink};
use crate::state::{
    AbilityRef, Continuous, Duration, MoveReplacement, StackEntry, State, TriggeredAbility, Zone,
};
use crate::table::{Capability, GameTable};

/// Takes a spell off the stack for an effect that moves its card to `to` without its
/// resolving: where the card goes ([`crate::replacement::exiled_instead`]), or nothing if the
/// spell is not on the stack. [`Full`] if what an ability that copies the spell needs of it
/// finds no room ([`State::take_off_stack`]).
pub(crate) fn unstack<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    spell: Spell<L>,
    to: Zone,
) -> Result<Option<Zone>, Full> {
    if s.take_off_stack(t, sink, spell)?.is_none() {
        return Ok(None);
    }
    let exiled = crate::replacement::exiled_instead(s, spell, to);
    Ok(Some(if exiled { Zone::Exile } else { to }))
}

/// Moves the card of a spell whose entry is off the stack, and which did not become a
/// permanent, to `to`, or to exile instead: the move applies the replacements on the spell
/// ([`crate::replacement::exiled_instead`]).
pub(crate) fn leave_stack<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    entry: &StackEntry<L>,
    to: Zone,
    reason: Reason,
) -> Result<(), Full> {
    let spell = entry.spell().expect("a spell leaving the stack");
    event::move_one(s, t, sink, spell.slot, to, reason)
}

/// Puts an instant or sorcery spell that has resolved, whose entry is off the stack, where it
/// goes as the final part of its resolution (see [CR 608.2n]): "As the final part of an
/// instant or sorcery spell's resolution, the spell is put into its owner's graveyard." Only
/// a game with a card that has buyback or rebound, each of which changes that, reads more
/// ([`resolved_elsewhere`]). A spell that doesn't resolve because its targets are illegal
/// (see CR 608.2b) goes to the graveyard through [`leave_stack`] instead, as one that is
/// countered does.
///
/// [CR 608.2n]: https://yawgatog.com/resources/magic-rules/#R6082n
#[inline]
pub(crate) fn finish_resolving<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    entry: &StackEntry<L>,
) -> Result<(), Full> {
    if t.can(Capability::RemembersCast) {
        return resolved_elsewhere(s, t, sink, entry);
    }
    leave_stack(s, t, sink, entry, Zone::Graveyard, Reason::Resolve)
}

/// [`finish_resolving`] in a game with a card that has buyback or rebound.
///
/// Buyback ([CR 702.27a]): "If the buyback cost was paid, put this spell into its owner's hand
/// instead of into that player's graveyard as it resolves."
///
/// Rebound ([CR 702.88a]): "If this spell was cast from your hand, instead of putting it into
/// your graveyard as it resolves, exile it and, at the beginning of your next upkeep, you may
/// cast this card from exile without paying its mana cost." The delayed ability is the first
/// rebound ability of the spell's face ([`vellum_card::Ability::rebound`]), so a second does
/// nothing more (see CR 702.88c). It carries the card the spell became in exile, which it
/// casts only if that card is still there (see CR 400.7). It is created only if the card was
/// exiled: another replacement effect may have put it elsewhere.
///
/// [CR 702.27a]: https://yawgatog.com/resources/magic-rules/#R70227a
/// [CR 702.88a]: https://yawgatog.com/resources/magic-rules/#R70288a
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face the spell was cast with"
)]
fn resolved_elsewhere<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    entry: &StackEntry<L>,
) -> Result<(), Full> {
    let spell = entry.spell().expect("a resolved spell");
    let face = t.def(entry.card()).face(entry.face());
    if paid(entry.costs(), face, |option| {
        matches!(option, CastingOption::Buyback(_))
    }) {
        return leave_stack(s, t, sink, entry, Zone::Hand, Reason::Resolve);
    }
    let rebound = face
        .abilities
        .iter()
        .position(vellum_card::Ability::is_rebound);
    let Some(index) = rebound.filter(|_| s.cast_from(spell.slot) == Some(Zone::Hand)) else {
        return leave_stack(s, t, sink, entry, Zone::Graveyard, Reason::Resolve);
    };
    leave_stack(s, t, sink, entry, Zone::Exile, Reason::Resolve)?;
    if s.object(spell.slot).zone() != Zone::Exile {
        return Ok(());
    }
    let card = s.object_ref(spell.slot);
    let of = AbilityRef {
        source: Some(card),
        card: entry.card(),
        face: entry.face(),
        ability: TriggeredAbility::own(AbilityIx::new(
            u8::try_from(index).expect("a face has fewer than 256 abilities"),
        )),
        controller: entry.controller().into(),
    };
    s.delay_trigger(
        of,
        L::Count::default(),
        crate::bitboard::Bitboard::single(spell.slot),
        None,
    )
}

/// Whether `costs`, the casting options a spell of `face` was cast with, include one that
/// `is` accepts.
fn paid(costs: Castings, face: &vellum_card::Face, is: impl Fn(CastingOption) -> bool) -> bool {
    !costs.is_empty() && costs.paid(face).any(is)
}

/// Remembers on a spell just put on the stack the zone it was cast `from`, where its face asks
/// ([`State::cast_from`]): rebound's "if this spell was cast from your hand" (see CR 702.88a).
/// Only a game with a card that remembers casts reads the face.
#[inline]
pub(super) fn remember_cast_from<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    spell: Spell<L>,
    face: FaceIx,
    card: L::Card,
    from: Zone,
) -> Result<(), Full> {
    if t.can(Capability::RemembersCast) {
        remember_rebound_cast(s, t, spell, face, card, from)?;
    }
    Ok(())
}

#[cold]
#[inline(never)]
#[allow(clippy::disallowed_methods, reason = "reads the face being cast")]
fn remember_rebound_cast<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    spell: Spell<L>,
    face: FaceIx,
    card: L::Card,
    from: Zone,
) -> Result<(), Full> {
    let face = t.def(card).face(face);
    if face.abilities.iter().any(vellum_card::Ability::is_rebound) {
        s.remember(spell.slot(), crate::state::Memo::CastFrom(from))?;
    }
    Ok(())
}

/// Starts on `spell`, just cast from a graveyard with an option of its own face
/// ([`CastingOption::from_graveyard`]), what that option does as the spell leaves the stack.
///
/// The aftermath half of a split card ([CR 702.127a]): "If this spell was cast from a
/// graveyard, exile it instead of putting it anywhere else any time it would leave the stack."
/// The half is cast from a graveyard only with its aftermath option, so the spell cast with
/// it is the one cast from a graveyard. Its replacement is kept as an Effects-store entry on
/// the spell, as a paid flashback cost's is ([`crate::keywords::flashback::begin_printed`]),
/// so the spell is exiled whether it resolves, is countered or is moved by an effect.
///
/// A disturbed back face has the replacement its face prints ([`super::disturb::begin`]).
///
/// [CR 702.127a]: https://yawgatog.com/resources/magic-rules/#R702127a
#[cold]
#[inline(never)]
#[allow(clippy::disallowed_methods, reason = "reads the face being cast")]
pub(super) fn begin_graveyard_cast<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    spell: Spell<L>,
    card: L::Card,
    face: FaceIx,
    costs: Castings,
) -> Result<(), Full> {
    let cast_face = t.def(card).face(face);
    if paid(costs, cast_face, |option| {
        matches!(option, CastingOption::Aftermath)
    }) {
        let goes = Continuous::Move(spell.into(), MoveReplacement::ExileInsteadOfLeaving);
        return s.start_effect(card, goes, Duration::Indefinite);
    }
    if face != FaceIx::FRONT {
        super::disturb::begin(s, t, spell, card, cast_face)?;
    }
    Ok(())
}

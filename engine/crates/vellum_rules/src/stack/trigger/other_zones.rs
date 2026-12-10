//! Trigger matching off the main path of [`super::match_event`], out of line: the abilities
//! of objects outside the battlefield that work where they are, as events happen and as
//! permanents leave, the triggered abilities that copy exceptions give the permanents that
//! are copies, those that continuous effects grant permanents, and those of the cards under a
//! merged permanent.
//!
//! Implements: none. Matches triggers under the rules declared by its parent module.

use super::{
    ability, away, away_controllers, keep_last_known, look_back, look_back_kinds, of_permanent,
};
use crate::card::{FaceAbility, FaceIx, Trigger, Words};
use crate::fixed::Full;
use crate::game::designations;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::query::Copiable;
use crate::replacement::event::{EventKind, Reason};
use crate::state::{AbilityMask, AbilityRef, Flag, State, TriggeredAbility, Zone};
use crate::table::GameTable;
use vellum_card::PlayerDesignation;
use vellum_kernel::listener;

/// Visits the listeners of kind `k` among the triggered abilities that copy exceptions give
/// the permanents that are copies ([`Copiable::given_abilities`]), in the order of the
/// battlefield (see [CR 707.9a]): "This ability becomes part of the copiable values for the copy,
/// along with any other abilities that were copied." No face of a copy's definition lists such
/// an ability, so the table's listeners do not hold it. Out of line: only a game with a card
/// whose exception gives one looks ([`Capability::GivesTriggers`]).
///
/// It matches the triggered abilities of the faces of the cards under a merged permanent too
/// ([`Copiable::merged_faces`]), from the table's listeners of those faces (see [CR 702.140e]): "A
/// mutated permanent has all abilities of each card and token that represents it." Only a game
/// with mutate has them ([`Capability::Merges`]).
///
/// What a permanent lost is kept by the index of its face's own abilities
/// ([`State::has_ability`]), which has no place for these, so an effect that removes abilities
/// does not remove them yet: no card of the pool removes abilities from a copy or a merged
/// permanent.
///
/// [CR 707.9a]: https://yawgatog.com/resources/magic-rules/#R7079a
/// [CR 702.140e]: https://yawgatog.com/resources/magic-rules/#R702140e
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads each card under a merged permanent by the face it has there"
)]
pub(super) fn match_given<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    k: EventKind,
    visit: &mut impl FnMut(
        &mut State<L>,
        &Trigger,
        AbilityRef<L, TriggeredAbility>,
        Option<Words>,
    ) -> Result<(), Full>,
) -> Result<(), Full> {
    for i in 0..s.battlefield().len() {
        let slot = s.battlefield()[i];
        if !s.object(slot).flags().has(Flag::Copy) {
            continue;
        }
        let values = s.copiable(slot);
        for (card, face, grant) in values.given_abilities(t) {
            let given = TriggeredAbility::of(FaceAbility::Grant(grant));
            let of = of_permanent(s, slot, card, face, given);
            let a = ability(t, &of);
            let Some(trigger) = a.trigger() else {
                continue;
            };
            let listens = listener::listens_to(trigger, a.zones());
            if matches!(listens, Ok(Some(kind)) if kind == k) {
                visit(s, trigger, of, None)?;
            }
        }
        for (card, face) in values.merged_faces(t) {
            let of = of_permanent(s, slot, card, face, TriggeredAbility::default());
            for l in t.listeners(card, face, k) {
                let ability_def = &t.def(card).face(face).abilities[l.ability.index()];
                if crate::objects::designation::available(s, slot, ability_def) {
                    let ability = TriggeredAbility::own(l.ability);
                    visit(s, l.trigger, AbilityRef { ability, ..of }, None)?;
                }
            }
        }
    }
    Ok(())
}

/// Visits the listeners of kind `k` among the triggered abilities that continuous effects
/// grant the permanents on the battlefield, in the order of the battlefield and, for each
/// permanent, of the rows of the table of grants it has ([`State::grant_rows`]). A permanent
/// "has" each such ability (see [CR 613.1f]): "Layer 6: Ability-adding effects, keyword
/// counters, ability-removing effects, and effects that say an object can't have an ability
/// are applied." So the permanent is the ability's source and its controller controls it. Two
/// rows of one grant, as two Harmonic Slivers make, are two instances of the ability (see
/// [CR 113.2c]): "If an object has multiple instances of the same ability, each instance
/// functions independently." Each triggers on its own. An effect that removes abilities after
/// a grant clears the permanent's bit for that row, so the permanent has no trigger to match.
///
/// Out of line: only a game with a card that grants a triggered ability looks
/// ([`Capability::GrantsTriggers`]).
///
/// [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f
/// [CR 113.2c]: https://yawgatog.com/resources/magic-rules/#R1132c
#[cold]
#[inline(never)]
pub(super) fn match_granted<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    k: EventKind,
    visit: &mut impl FnMut(
        &mut State<L>,
        &Trigger,
        AbilityRef<L, TriggeredAbility>,
        Option<Words>,
    ) -> Result<(), Full>,
) -> Result<(), Full> {
    let mut listening = 0;
    for (i, row) in s.grant_rows().iter().enumerate() {
        if !row.is_lent()
            && t.granted_trigger(row.card, row.grant)
                .is_some_and(|l| l.kind == k)
        {
            listening |= 1 << i;
        }
    }
    if listening == 0 {
        return Ok(());
    }
    for i in 0..s.battlefield().len() {
        let slot = s.battlefield()[i];
        let mut rows = L::AbilityMask::from_bits(s.layer_results()[i].granted.bits() & listening);
        while !rows.is_empty() {
            let row = s.grant_rows()[rows.lowest()];
            rows = rows.without_lowest();
            let l = t
                .granted_trigger(row.card, row.grant)
                .expect("a listening grant");
            let ability = TriggeredAbility::of(FaceAbility::Grant(row.grant));
            let of = of_permanent(s, slot, row.card, FaceIx::FRONT, ability);
            visit(s, l.trigger, of, Some(s.grant_words(row)))?;
        }
    }
    Ok(())
}

/// [`super::match_look_back`] for the triggered abilities of the cards under a merged
/// permanent ([`Copiable::merged_faces`]), as the permanent `left` leaves for `to`: a card
/// under it that says "when this creature dies" sees the permanent die, once, however many
/// cards it is made of (see [CR 731.3]): "If a merged permanent leaves the battlefield, one
/// permanent leaves the battlefield". As the permanent is now, just before it leaves (CR 603.10a).
/// Out of line: only a game with mutate looks ([`Capability::Merges`]).
///
/// [CR 731.3]: https://yawgatog.com/resources/magic-rules/#R7313
#[cold]
#[inline(never)]
pub(super) fn look_back_merged<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    left: L::Slot,
    to: Zone,
    reason: Reason,
) -> Result<(), Full> {
    let object = s.object_ref(left);
    for i in 0..s.battlefield().len() {
        let slot = s.battlefield()[i];
        if !s.object(slot).flags().has(Flag::Copy) {
            continue;
        }
        let values = s.copiable(slot);
        let words = s.words_of(slot);
        for (card, face) in values.merged_faces(t) {
            let of = of_permanent(s, slot, card, face, TriggeredAbility::default());
            for kind in look_back_kinds(to, reason) {
                for l in t.listeners(card, face, kind).filter(|l| !l.trigger.batched) {
                    let ability = TriggeredAbility::own(l.ability);
                    look_back(
                        s,
                        t,
                        l.trigger,
                        AbilityRef { ability, ..of },
                        &words,
                        object,
                    )?;
                }
            }
        }
    }
    Ok(())
}

/// Visits the listeners of kind `k` among the abilities of the objects outside the battlefield
/// that work where they are ([`away`]), once for each of the players who control them
/// ([`away_controllers`]). Out of line: most games have none.
#[cold]
#[inline(never)]
pub(super) fn match_away<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    k: EventKind,
    visit: &mut impl FnMut(
        &mut State<L>,
        &Trigger,
        AbilityRef<L, TriggeredAbility>,
        Option<Words>,
    ) -> Result<(), Full>,
) -> Result<(), Full> {
    for &slot in s.in_game_order(t, away(s, t))?.iter() {
        let zone = s.object(slot).zone();
        let (card, face) = s.definition(slot).record(t);
        let source = Some(s.object_ref(slot));
        for controller in away_controllers(s, slot).in_seat_order() {
            let controller = controller.into();
            for l in t.away_listeners(card, face, k) {
                if l.zones.contains(zone) && s.has_ability(slot, l.ability) {
                    let ability = TriggeredAbility::own(l.ability);
                    let of = AbilityRef {
                        source,
                        card,
                        face,
                        ability,
                        controller,
                    };
                    visit(s, l.trigger, of, None)?;
                }
            }
        }
    }
    Ok(())
}

/// [`super::match_look_back`] for the abilities of objects outside the battlefield that work where they
/// are ([`away`]): a card in a graveyard that says "whenever a creature dies" sees each creature of
/// the batch die. Out of line: most games have none.
#[cold]
#[inline(never)]
pub(super) fn look_back_away<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    leaving: impl Iterator<Item = (L::Slot, Zone, Reason)>,
) -> Result<(), Full> {
    let away = s.in_game_order(t, away(s, t))?;
    for (left, to, reason) in leaving {
        let object = s.object_ref(left);
        let waiting = s.triggers().len();
        for &slot in away.iter() {
            let zone = s.object(slot).zone();
            let words = s.words_of(slot);
            let (card, face) = s.definition(slot).record(t);
            let source = Some(s.object_ref(slot));
            for controller in away_controllers(s, slot).in_seat_order() {
                let controller = controller.into();
                for kind in look_back_kinds(to, reason) {
                    for l in t.away_listeners(card, face, kind) {
                        if !l.trigger.batched
                            && l.zones.contains(zone)
                            && s.has_ability(slot, l.ability)
                        {
                            let ability = TriggeredAbility::own(l.ability);
                            let of = AbilityRef {
                                source,
                                card,
                                face,
                                ability,
                                controller,
                            };
                            look_back(s, t, l.trigger, of, &words, object)?;
                        }
                    }
                }
            }
        }
        keep_last_known(s, object, waiting)?;
    }
    Ok(())
}

/// Out of line: matches triggered abilities of player designations (monarch, initiative) in
/// games that have them.
#[cold]
#[inline(never)]
pub(super) fn visit_designations<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    k: EventKind,
    visit: &mut impl FnMut(
        &mut State<L>,
        &Trigger,
        AbilityRef<L, TriggeredAbility>,
        Option<Words>,
    ) -> Result<(), Full>,
) -> Result<(), Full> {
    for designation in PlayerDesignation::ALL {
        if let Some((holder, card)) = designations::held(s, t, designation) {
            visit_sourceless(s, t, k, holder, card, visit)?;
        }
    }
    Ok(())
}

/// Visits the listeners of kind `k` on an emblem or designation.
pub(super) fn visit_sourceless<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    k: EventKind,
    controller: Seat,
    card: L::Card,
    visit: &mut impl FnMut(
        &mut State<L>,
        &Trigger,
        AbilityRef<L, TriggeredAbility>,
        Option<Words>,
    ) -> Result<(), Full>,
) -> Result<(), Full> {
    if !Copiable::<L>::of_card(card).may_listen(t).hears(k) {
        return Ok(());
    }
    for l in t.listeners(card, FaceIx::FRONT, k) {
        let of = AbilityRef {
            source: None,
            card,
            face: FaceIx::FRONT,
            ability: TriggeredAbility::own(l.ability),
            controller: controller.into(),
        };
        visit(s, l.trigger, of, None)?;
    }
    Ok(())
}

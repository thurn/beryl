//! Each move of a batch as replacement effects and attachment choices leave it, decided before
//! any object of the batch moves ([`prepare_move`]), and in turn order when the players choose
//! as their permanents enter ([`prepare_entries`]).
//!
//! Implements: none. Prepares the moves of a batch under the rules its parent module cites.

use vellum_kernel::Attachment;
use vellum_kernel::reference::Exile;
use vellum_kernel::stacks::TokenMultiplicity as _;

use super::PreparedMove;
use crate::bitboard::Bitboard;
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::replacement::{self, event::Sink};
use crate::state::{State, Zone};
use crate::table::{Capability, GameTable};

/// Applies the replacements and attachment choices for one move before the batch moves.
/// For an Aura that enters without a specified attachment, "that player chooses what it will
/// enchant as the Aura enters the battlefield" (see [CR 303.4f]). If nothing is legal to enchant,
/// "the Aura remains in its current zone, unless that zone is the stack" (see [CR 303.4g]).
///
/// [CR 303.4f]: https://yawgatog.com/resources/magic-rules/#R3034f
/// [CR 303.4g]: https://yawgatog.com/resources/magic-rules/#R3034g
#[inline]
pub(super) fn prepare_move<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    proposal: replacement::Move<L>,
    auras: bool,
    shuffled: &mut Option<Bitboard<L::Slot>>,
) -> Result<Option<PreparedMove<L>>, Full> {
    let replacement::Move { slot, from, to, .. } = proposal;
    // see CR 111.8: "A token that has left the battlefield can't move to another zone or
    // come back onto the battlefield. If such a token would change zones, it remains in
    // its current zone instead." A token on the stack is a copy of a spell, which leaves
    // it as a spell does: onto the battlefield as a token as it resolves
    // (see [CR 608.3f](https://yawgatog.com/resources/magic-rules/#R6083f)), or to where a
    // card would go, where the state-based check ends it (see CR 704.5e). A copy of a card
    // never was on the battlefield, and only a cast of it moves it onto the stack
    // (see CR 707.12).
    if s.object(slot).is_token()
        && !matches!(from, Zone::Battlefield | Zone::Nowhere | Zone::Stack)
        && to != Zone::Stack
        && !(from == Zone::Exile && s.prepare_source(slot).is_some())
    {
        return Ok(None);
    }
    if to == Zone::Battlefield
        && crate::continuous::rule_change::prohibits_entry_move(
            s,
            t,
            slot,
            from,
            proposal.entry.controller,
            proposal.entry.face,
        )
    {
        return Ok(None);
    }
    let mut m = replacement::moving(s, t, sink, proposal)?;
    if m.to == Zone::Battlefield && !m.entry.cost_paid && t.can(Capability::ChoosesAsEnters) {
        let Some(paid) = replacement::paying_to_enter(s, t, sink, m)? else {
            return Ok(None);
        };
        m = replacement::devouring(s, t, sink, paid)?;
    }
    // An Aura token created attached to an object it may not enchant is not created
    // (see CR 303.4i).
    if auras
        && m.to == Zone::Battlefield
        && m.from == Zone::Nowhere
        && let Some(Attachment::Object(host)) = m.entry.attach
        && !replacement::may_enter_enchanting(s, t, sink, slot, m.entry, host)?
    {
        return Ok(None);
    }
    if auras && m.to == Zone::Battlefield && m.entry.attach.is_none() {
        match replacement::enchants(s, t, sink, slot, m.entry)? {
            replacement::Enchants::NotAnAura => {}
            replacement::Enchants::Host(Attachment::Object(host)) => {
                m.entry.attach = Some(Attachment::Object(crate::zones::tokens::stack::split_one(
                    s, host,
                )?));
            }
            replacement::Enchants::Host(host) => m.entry.attach = Some(host),
            replacement::Enchants::Nothing => {
                sink.copies.retain(|&(copier, _)| copier != slot);
                if from != Zone::Stack {
                    if let Some(card) = s.card_in(s.object_ref(slot), Exile) {
                        s.end_exiled_until(card);
                    }
                    return Ok(None);
                }
                m.to = Zone::Graveyard;
            }
        }
    }
    if m.shuffle && m.to == Zone::Library {
        shuffled.get_or_insert(Bitboard::EMPTY).insert(m.slot);
    }
    let mult = L::Multiplicity::of(s.multiplicity(m.slot)).unwrap_or(L::Multiplicity::ONE);
    Ok(Some((m.slot, m.from, m.to, m.entry, mult)))
}

/// When each permanent enters under its owner's control, prepare the moves by those players
/// in turn order (see [CR 101.4]): "the active player (the player whose turn it is) makes any
/// choices required, then the next player in turn order ... makes any choices required".
/// "Then the actions happen simultaneously." Keep the prepared moves in their original order
/// so committing the batch still reports the events in game order.
///
/// [CR 101.4]: https://yawgatog.com/resources/magic-rules/#R1014
#[cold]
#[inline(never)]
pub(super) fn prepare_entries<L: Layout, const N: usize>(
    s: &mut State<L>,
    ordered: &[L::Slot],
    moves: &mut L::Queue<PreparedMove<L>, N>,
    mut prepare: impl FnMut(&mut State<L>, L::Slot) -> Result<Option<PreparedMove<L>>, Full>,
) -> Result<(), Full> {
    let mut prepared: L::Queue<Option<PreparedMove<L>>, N> = Default::default();
    for _ in ordered {
        prepared.push(None)?;
    }
    for player in s.players_in_turn_order(s.players()) {
        for (&slot, result) in ordered.iter().zip(prepared.as_mut_slice()) {
            if s.object(slot).owner() == Some(player) {
                *result = prepare(s, slot)?;
            }
        }
    }
    for &m in prepared.iter().flatten() {
        moves.push(m)?;
    }
    Ok(())
}

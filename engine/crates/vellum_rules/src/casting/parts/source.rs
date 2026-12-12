//! Pays the parts of an ability's cost that act on its own source: tapping it, sacrificing
//! it, discarding it, exiling it, revealing it or removing a counter from it. Also reveals a source in
//! hand when its ability is announced.
//!
//! Implements: none. The rules for these parts are implemented in the enclosing module.

use crate::bitboard::Bitboard;
use crate::card::{CostAction, CostPart};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::replacement::event::{self, Reason, Sink};
use crate::state::{State, Zone};
use crate::table::GameTable;
use crate::zones::counters;

use super::super::steps::top;

/// Reveals the source before the ability is put on the stack (see CR 602.2a).
#[cold]
#[inline(never)]
pub(in crate::casting) fn reveal_activation_source<L: Layout>(
    s: &mut State<L>,
    sink: &mut Sink<L>,
    player: Seat,
    slot: L::Slot,
) {
    s.reveal(sink, player, slot);
}

/// Whether doing `action` to an ability's source takes it off the battlefield, so that the
/// ability pays it after its mana ([`super::pay`] says why). The card table accepts an
/// activated ability's cost that exiles its own source only of an ability that works in a
/// graveyard, whose card is no mana source, and of a mana ability that exiles its card from a
/// hand, which the mana solver pays (`mana::hand`) and these steps never see.
pub(super) fn removes(action: CostAction) -> bool {
    action == CostAction::Sacrifice
}

/// Pays the parts of the cost of the ability on top of the stack that take its source off the
/// battlefield, once its mana is paid ([`super::pay`] says why they wait).
pub(in crate::casting) fn pay_removing_source<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<(), Full> {
    let parts = top(s)
        .ability_in(t)
        .expect("an activated ability's entry")
        .cost()
        .parts();
    for part in parts {
        if let CostPart::This(action) = *part
            && removes(action)
        {
            pay_with_source(s, t, sink, action)?;
        }
    }
    Ok(())
}

/// Does `action` to the source of the ability `entry`, as the part of its cost that says so.
pub(super) fn pay_with_source<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    action: CostAction,
) -> Result<(), Full> {
    let source = top(s).object().expect("an activated ability's source");
    match action {
        CostAction::Tap => match s.permanent(source) {
            Some(permanent) => event::set_tapped(s, t, sink, permanent, true),
            None => Ok(()),
        },
        CostAction::Sacrifice => {
            event::move_one(s, t, sink, source.slot, Zone::Graveyard, Reason::Sacrifice)
        }
        CostAction::Discard => {
            // A card with no owner is in a shared library or graveyard, not in a hand, so it
            // cannot be discarded.
            let Some(discarder) = s.object(source.slot).owner() else {
                return Ok(());
            };
            event::move_one_by(
                s,
                t,
                sink,
                discarder,
                source.slot,
                Zone::Graveyard,
                Reason::Discard,
            )
        }
        CostAction::RemoveCounter(kind) => {
            counters::remove_from_object(&mut Game::new(s, t, sink), source, kind, 1.into())
        }
        // All of them in one removal, so "when the last is removed" triggers once.
        CostAction::RemoveCounters(kind, n) => {
            counters::remove_from_object(&mut Game::new(s, t, sink), source, kind, n.into())
        }
        // A card in hand was already revealed at announcement (see CR 602.2a) and
        // "remains revealed from the time the spell or ability is announced until the
        // time it leaves the stack" (see CR 701.20a).
        CostAction::Reveal => {
            if s.object(source.slot).zone() != Zone::Hand {
                s.reveal(sink, top(s).controller(), source.slot);
            }
            Ok(())
        }
        // "Exile this card from your graveyard": the card table accepts it only of an ability
        // that works in a graveyard, as encore's (see CR 702.141a), and of craft's "Exile this
        // permanent", whose card is linked to the permanent it was, as its materials are
        // (see CR 702.167a).
        CostAction::Exile => {
            let Some(owner) = s.object(source.slot).owner() else {
                return Ok(());
            };
            event::move_one_by(s, t, sink, owner, source.slot, Zone::Exile, Reason::Exile)?;
            if top(s)
                .ability_in(t)
                .is_some_and(crate::card::Ability::is_craft)
                && s.object(source.slot).zone() == Zone::Exile
            {
                super::materials::link(s, t, source, Bitboard::single(source.slot))?;
            }
            Ok(())
        }
        CostAction::ReturnToHand | CostAction::PutCounters(..) => {
            unreachable!("the card table refuses a cost the engine cannot pay")
        }
    }
}

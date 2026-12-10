//! Commanders returning to the command zone ([CR 903.9]): "A commander may return to the
//! command zone during a Commander game."
//!
//! Its owner may put a commander into the command zone in two ways, and both ask the one
//! yes-or-no question [`Purpose::CommandZone`]:
//!
//! - as a state-based action, after it was put into a graveyard or exile ([`ask`],
//!   [`decision`], [`answer`]);
//! - instead of its being put into a hand or library, a replacement effect that the move
//!   replacements offer ([`replaces`], [`whether`]), and that sends the cards of a merged or
//!   melded commander apart ([`part`], [`parted`]).
//!
//! The kernel keeps which commanders were put into a graveyard or exile since their owners
//! were last asked ([`State::commanders_returning`]). Every function here is reached only in
//! a game with commanders, which is never dealt in [`crate::layout::Small`].
//!
//! Implements: CR 903.9, CR 903.9a, CR 903.9b, CR 903.9c
//!
//! [CR 903.9]: https://yawgatog.com/resources/magic-rules/#R9039

use crate::bitboard::Bitboard;
use crate::card::{Prompt, Purpose};
use crate::decision::{Decision, DecisionKind, OPTIONS, Opt};
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::replacement::event::{self, Entry, Reason, Sink};
use crate::state::{Pending, State, Zone};
use crate::table::GameTable;
use crate::zone::Place;

/// Opens the state-based action's question if a commander waits for its owner's answer
/// ([CR 903.9a]): "If a commander is in a graveyard or in exile and that object was put into
/// that zone since the last time state-based actions were checked, its owner may put it into
/// the command zone. This is a state-based action." Returns whether it opened one.
///
/// [CR 903.9a]: https://yawgatog.com/resources/magic-rules/#R9039a
#[cold]
#[inline(never)]
pub(crate) fn ask<L: Layout>(s: &mut State<L>) -> bool {
    if next(s).is_none() {
        return false;
    }
    s.ask(Pending::CommandZone {
        chosen: Bitboard::EMPTY,
    });
    true
}

/// The next commander whose owner is asked: the first, in slot order, of the first owner in
/// turn order who has one waiting (see CR 101.4).
fn next<L: Layout>(s: &State<L>) -> Option<L::Slot> {
    let returning = s.commanders_returning();
    s.players_in_turn_order(s.players())
        .find_map(|player| (returning & s.commanders_of(player)).min(|slot| slot))
}

/// The question of [`Pending::CommandZone`]: whether the owner of the next waiting commander
/// puts it into the command zone.
pub(crate) fn decision<L: Layout>(s: &State<L>) -> Result<Decision<L>, Full> {
    let slot = next(s).expect("a commander waiting for its owner's answer");
    let owner = s.object(slot).owner().expect("a commander has an owner");
    question(owner, slot)
}

/// Whether to put the commander in `slot` into the command zone, asked of its owner.
fn question<L: Layout>(owner: crate::ids::Seat, slot: L::Slot) -> Result<Decision<L>, Full> {
    let mut options = <L::Queue<Opt<L>, OPTIONS>>::default();
    options.push(Opt::Yes)?;
    options.push(Opt::No)?;
    Ok(Decision::options(
        owner,
        DecisionKind::YesNo,
        options,
        Prompt::new(Purpose::CommandZone),
    )
    .about(Bitboard::single(slot)))
}

/// Answers the question of [`Pending::CommandZone`] about the commander in `slot`: `yes`
/// adds it to `chosen`. Once every waiting commander's owner has answered, the chosen ones
/// that are still in a graveyard or exile move to the command zone together, as the
/// state-based actions of one check do (see CR 704.3).
pub(crate) fn answer<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut chosen: Bitboard<L::Slot>,
    slot: L::Slot,
    yes: bool,
) -> Result<(), Full> {
    s.settle_commander_return(slot);
    if yes {
        chosen.insert(slot);
    }
    if next(s).is_some() {
        s.ask(Pending::CommandZone { chosen });
        return Ok(());
    }
    s.settle_question();
    let moving =
        chosen.filter(|slot| matches!(s.object(slot).zone(), Zone::Graveyard | Zone::Exile));
    if moving.is_empty() {
        return Ok(());
    }
    event::move_batch(
        s,
        t,
        sink,
        moving,
        Zone::Command,
        Reason::StateBased,
        Entry::default(),
    )
}

/// Whether the object in `slot`, about to be put into `to`, may meet the replacement effect
/// of [CR 903.9b]: "If a commander would be put into its owner's hand or library from anywhere,
/// its owner may put it into the command zone instead." A merged or melded permanent is a
/// commander when one of its cards is (see [`part`]). False without a test in a layout that
/// keeps no command zone.
///
/// [CR 903.9b]: https://yawgatog.com/resources/magic-rules/#R9039b
#[inline]
pub(crate) fn replaces<L: Layout>(s: &State<L>, slot: L::Slot, to: Zone) -> bool {
    matches!(to, Zone::Hand | Zone::Library)
        && s.has_commanders()
        && (s.is_commander(slot) || carries_commander(s, slot))
}

/// Whether a card under the merged or melded permanent in `slot` is a commander.
#[cold]
#[inline(never)]
fn carries_commander<L: Layout>(s: &State<L>, slot: L::Slot) -> bool {
    s.has_piles() && s.pile(slot).any(|card| s.is_commander(card))
}

/// Whether the owner of the commander in `slot` puts it into the command zone instead of the
/// hand or library it would be put into ([`replaces`]), read through `sink` as every
/// replacement's choice is ([`crate::replacement::answer`]). A run that cannot pause takes the
/// first answer, yes.
pub(crate) fn whether<L: Layout>(
    s: &State<L>,
    sink: &mut Sink<L>,
    slot: L::Slot,
) -> Result<bool, Full> {
    let owner = s.object(slot).owner().expect("a commander has an owner");
    let d = question(owner, slot)?;
    let c = crate::replacement::answer(s, sink, &d)?;
    Ok(d.candidates.option(c) == Some(Opt::Yes))
}

/// Where the move of the object in `slot` goes once its owner has chosen the command zone
/// over `to`, a hand or library ([CR 903.9c]): "If a commander is a melded permanent or a
/// merged permanent and its owner chooses to put it into the command zone using the
/// replacement effect described in rule 903.9b, that permanent and each component
/// representing it that isn't a commander are put into the appropriate zone, and the card
/// that represents it and is a commander is put into the command zone."
///
/// A single card goes to the command zone. A merged or melded permanent moves as one whose
/// own card goes where it is a commander's, and the batch then sends each of its cards where
/// it belongs ([`parted`]), as `sink` keeps until the batch has moved.
///
/// [CR 903.9c]: https://yawgatog.com/resources/magic-rules/#R9039c
pub(crate) fn part<L: Layout>(
    s: &State<L>,
    sink: &mut Sink<L>,
    slot: L::Slot,
    to: Zone,
) -> Result<Zone, Full> {
    if s.has_piles() && s.pile(slot).next().is_some() {
        sink.parted.push((slot, to))?;
    }
    Ok(if s.is_commander(slot) {
        Zone::Command
    } else {
        to
    })
}

/// The cards of the merged or melded commanders of the batch about to move ([`part`]), each
/// with the zone it belongs in: a commander card in the command zone, any other in the hand
/// or library its owner chose the command zone over. Read before the batch moves, while the
/// memos still say which cards are under which permanent; `sink` keeps none of it after.
#[cold]
#[inline(never)]
pub(crate) fn parts<L: Layout>(
    s: &State<L>,
    sink: &mut Sink<L>,
) -> Result<L::Queue<(L::Slot, Zone), 16>, Full> {
    let mut parts = <L::Queue<(L::Slot, Zone), 16>>::default();
    let parted = std::mem::take(&mut sink.parted);
    for &(leader, to) in parted.iter() {
        for card in std::iter::once(leader).chain(s.pile(leader)) {
            let zone = if s.is_commander(card) {
                Zone::Command
            } else {
                to
            };
            parts.push((card, zone))?;
        }
    }
    Ok(parts)
}

/// Moves each card of `parts` that the batch put elsewhere to the zone it belongs in
/// ([`parts`]): the permanent and its cards went where its own card did.
#[cold]
#[inline(never)]
pub(crate) fn parted<L: Layout>(
    s: &mut State<L>,
    sink: &mut Sink<L>,
    parts: &[(L::Slot, Zone)],
    place: Place,
) -> Result<(), Full> {
    for &(card, zone) in parts {
        if s.object(card).zone() != zone {
            s.move_object(sink, card, zone, place)?;
        }
    }
    Ok(())
}

//! Devour ([CR 702.82a]): "As this object enters, you may sacrifice any number of creatures.
//! This permanent enters with N +1/+1 counters on it for each creature sacrificed this way."
//!
//! The replacement is the permanent's own and modifies how it enters, so its choice is made
//! before it enters, as every such choice is (see CR 614.12a), once the move's other
//! replacements have applied ([`devouring`]). The permanents chosen are sacrificed at once,
//! before any object of the batch moves, so the devouring permanent is not on the battlefield
//! to see them die, and nothing entering with it can be chosen.
//!
//! Implements: CR 702.82
//!
//! [CR 702.82a]: https://yawgatog.com/resources/magic-rules/#R70282a

use vellum_card::Filter;
use vellum_kernel::Number as _;

use super::{Move, answer, entering_values, selected_copy};
use crate::bitboard::Bitboard;
use crate::card::{AbilityIx, Prompt, Purpose, Replaced, Rewrite};
use crate::continuous::layers;
use crate::decision::{Candidates, Decision, DecisionKind, OPTIONS, Opt, collapse};
use crate::filter::Evaluate;
use crate::fixed::Full;
use crate::game::Game;
use crate::layout::{Layout, Queue};
use crate::replacement::event::Sink;
use crate::state::{AbilityMask, CounterKind, State};
use crate::table::GameTable;

/// The N and the filter of the devour replacement of the object in `slot`, entering as `m`
/// says with the copy it chose, if it has one it would keep on the battlefield
/// ([`layers::lost_entering`], see CR 614.12).
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face the permanent enters with (see CR 614.12)"
)]
fn devour_of<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    sink: &Sink<L>,
    m: &Move<L>,
) -> Result<Option<(u8, &'static Filter)>, Full> {
    let copied = selected_copy(sink, m.slot);
    let face = entering_values(s, t, m.slot, m.entry, copied).face(t);
    let Some((n, per, filter, ability)) = (0u8..).zip(face.abilities).find_map(|(n, a)| {
        let r = a.replacement()?;
        match (r.replaces, r.rewrite) {
            (Replaced::ThisEnters, Rewrite::Devour { per, filter }) => Some((n, per, filter, a)),
            _ => None,
        }
    }) else {
        return Ok(None);
    };
    if layers::lost_entering(s, t, m.slot, m.entry, face, copied)?.contains(AbilityIx::new(n)) {
        return Ok(None);
    }
    crate::coverage::hit(ability);
    Ok(Some((per, filter)))
}

/// Applies a devour replacement to `m`, a move onto the battlefield whose other replacements
/// have applied ([CR 702.82a]): "“Devour N” means “As this object enters, you may sacrifice any
/// number of creatures. This permanent enters with N +1/+1 counters on it for each creature
/// sacrificed this way.”" Devour [quality] sacrifices the permanents its filter accepts instead
/// ([CR 702.82c]). Its controller chooses among the other permanents they control, one pick
/// at a time, each offering the end first, through the record of answers ([`answer`]). The
/// choice is not a target, so hexproof and protection do not stop it. The permanents are
/// sacrificed to the permanent's own replacement effect, which is what their events name as
/// their cause, and each one that dies triggers what a creature dying triggers. The number
/// sacrificed is what the permanent "devoured" ([CR 702.82b]): "“It devoured” means
/// “sacrificed as a result of its devour ability as it entered the battlefield.”" It is
/// remembered only by a permanent whose face asks it ([`super::event::arrive`]).
///
/// The counters meet the replacement effects of counters as the permanent's other entering
/// counters do. A printed card with devour enters with no counters of another kind, so they
/// join any +1/+1 counters it already enters with.
///
/// [CR 702.82a]: https://yawgatog.com/resources/magic-rules/#R70282a
/// [CR 702.82b]: https://yawgatog.com/resources/magic-rules/#R70282b
/// [CR 702.82c]: https://yawgatog.com/resources/magic-rules/#R70282c
#[cold]
#[inline(never)]
pub(crate) fn devouring<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    mut m: Move<L>,
) -> Result<Move<L>, Full> {
    let Some((per, filter)) = devour_of(s, t, sink, &m)? else {
        return Ok(m);
    };
    let player = super::entering_player(s, m.slot, m.entry.controller);
    let words = crate::card::Words::NONE;
    let able: Bitboard<L::Slot> = s
        .battlefield()
        .iter()
        .copied()
        .filter(|&p| {
            p != m.slot && s.controller(p) == player && filter.matches(s, t, p, player, &words)
        })
        .collect();
    // The card type the question names, "Sacrifice any number of creatures", where the filter
    // is one.
    let kind = if let Filter::Types(types) = *filter {
        types.0
    } else {
        0
    };
    let mut picked = Bitboard::EMPTY;
    loop {
        let left = able & !picked;
        if left.is_empty() {
            break;
        }
        let mut options = <L::Queue<Opt<L>, OPTIONS>>::default();
        options.push(Opt::Done)?;
        Candidates::<L>::extend_options(&mut options, collapse(s, left), |out, p| {
            out.push(Opt::Object(p))
        })?;
        let most = u16::try_from(left.count()).unwrap_or(u16::MAX);
        let d = Decision::options(
            player,
            DecisionKind::ChooseUpTo,
            options,
            Prompt::new(Purpose::Sacrifice).count(kind).most(most),
        )
        .about(Bitboard::single(m.slot));
        match d.candidates.option(answer(s, sink, &d)?) {
            Some(Opt::Object(p)) => picked.insert(p),
            _ => break,
        }
    }
    if picked.is_empty() {
        return Ok(m);
    }
    let devoured = picked.count();
    sacrifice(s, t, sink, m.slot, picked)?;
    let count = L::Count::try_from_u64(u64::from(devoured) * u64::from(per)).ok_or(Full::here())?;
    let entering = super::Entering {
        entry: m.entry,
        copied: selected_copy(sink, m.slot),
        controller: player,
    };
    let proposal = super::Counters {
        on: m.slot,
        kind: CounterKind::PlusOne,
        amount: count,
        by_effect: true,
    };
    let count = super::entering_counters(s, t, sink, proposal, entering)?;
    m.entry.counters = Some(match m.entry.counters {
        Some((CounterKind::PlusOne, n)) => (
            CounterKind::PlusOne,
            n.checked_add(count).ok_or(Full::here())?,
        ),
        _ => (CounterKind::PlusOne, count),
    });
    m.entry.devoured = L::Count::try_from_u64(u64::from(devoured)).ok_or(Full::here())?;
    Ok(m)
}

/// Sacrifices `permanents` for the permanent in `slot` as it enters. The batch of moves under
/// way keeps what its permanents chose until they move, so the sacrifice, a batch of its own,
/// finds none of it.
fn sacrifice<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    slot: L::Slot,
    permanents: Bitboard<L::Slot>,
) -> Result<(), Full> {
    let values = std::mem::take(&mut sink.chosen);
    let copies = std::mem::take(&mut sink.copies);
    let taker = sink.taker.take();
    sink.enter_source(|| s.object_ref(slot));
    let permanents = s.permanents_in(permanents);
    let sacrificed =
        crate::actions::sacrifice::sacrifice_all(&mut Game::new(s, t, sink), permanents);
    sink.leave();
    sink.chosen = values;
    sink.copies = copies;
    sink.taker = taker;
    sacrificed
}

/// Has the permanent in `slot`, which devoured `devoured` permanents as it entered, remember
/// the number if a face of its card asks it ([`vellum_card::Amount::Devoured`], see
/// CR 702.82b). Out of line: only a permanent that devoured comes here.
#[cold]
#[inline(never)]
pub(super) fn remember_devoured<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    slot: L::Slot,
    devoured: L::Count,
) -> Result<(), Full> {
    let (card, _) = s.definition(slot).record(t);
    let mut asks = false;
    for face in t.def(card).faces {
        for ability in face.abilities {
            ability.walk(&mut |node| {
                asks |= matches!(
                    node,
                    vellum_card::Node::Amount(vellum_card::Amount::Devoured(_))
                );
            });
        }
    }
    if asks {
        s.remember(slot, crate::state::Memo::Devoured(devoured))?;
    }
    Ok(())
}

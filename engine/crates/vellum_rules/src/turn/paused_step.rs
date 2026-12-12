//! A step's turn-based actions that may pause at a replacement effect's choice (see [CR 616.1]),
//! as the draw step's draw may for a dredge.
//!
//! Implements: none. Replays turn-based actions when a replacement effect asks for a choice.
//!
//! The turn-based actions of a step are carried out as it begins, where no resolution is open
//! to pause. While such a choice can come up in the step
//! ([`crate::replacement::step_may_ask`]), the step begins on the state itself, so players see
//! it begin, and its turn-based actions run as a paused resolution's body does (architecture
//! §7.3): with the answers recorded so far, and with a scratch copy of the state as it began
//! kept to go back to. A question the record cannot answer undoes the run from the copy, and
//! waits in [`Pending::StepActions`] over the step as it began; its answer is recorded and the
//! actions run again from there. An inline source answers each question as the run stops at
//! it, and the actions run again with the answer recorded. With no such choice live, the step
//! ends and the next begins on the state itself, as before.
//!
//! [CR 616.1]: https://yawgatog.com/resources/magic-rules/#R6161

use crate::bitboard::Bitboard;
use crate::decision::{Answers, Decision};
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::replacement::event::{Sink, Tagged};
use crate::scratch::Scratch;
use crate::state::{Pending, State};
use crate::table::GameTable;
use crate::{chance, stack::resolve, turn};

/// Ends the current step and begins the next ([`turn::end_step`]): the caller's way while a
/// replacement effect's choice can come up in the game ([`crate::replacement::may_ask`]). The
/// next step's turn-based actions run so that they can pause when that step may meet such a
/// choice ([`crate::replacement::step_may_ask`]), and on the state itself otherwise, so that
/// a step that cannot ask does not copy the state twice.
#[cold]
#[inline(never)]
pub(crate) fn end_step<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    a: &mut dyn Answers<L>,
) -> Result<(), Full> {
    if turn::end_step_before_actions(s, t, &mut x.events)? {
        if crate::replacement::step_may_ask(s, t, &x.events) {
            step_actions(s, t, x, a)?;
        } else {
            turn::step_actions(s, t, &mut x.events)?;
        }
    }
    Ok(())
}

/// Runs the turn-based actions of the step that has just begun on a copy of the state, or
/// runs them again with the record of a pause.
#[inline(never)]
pub(crate) fn step_actions<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    a: &mut dyn Answers<L>,
) -> Result<(), Full> {
    let starting_turn = matches!(s.pending(), Pending::TurnStart(_));
    let mut record = match s.pending() {
        Pending::StepActions(r) | Pending::TurnStart(r) => r.record.clone(),
        Pending::None
        | Pending::PlayOrDraw { .. }
        | Pending::Mulligans
        | Pending::Discard
        | Pending::LegendRule { .. }
        | Pending::EnterPayingLife { .. }
        | Pending::DeclareAttackers { .. }
        | Pending::DeclareBlockers { .. }
        | Pending::CombatDamage { .. }
        | Pending::ExactCombatDamage(_)
        | Pending::Casting(_)
        | Pending::Resolving(_)
        | Pending::TurningFaceUp { .. }
        | Pending::OrderEntered { .. }
        | Pending::EnterChoosing { .. }
        | Pending::EnterPaying { .. }
        | Pending::ManaAction(_)
        | Pending::ManaColor { .. }
        | Pending::Outlet { .. }
        | Pending::ManaType(_)
        | Pending::ManaPrice { .. }
        | Pending::Companion { .. }
        | Pending::CompanionPayment { .. }
        | Pending::PayingToAttack { .. }
        | Pending::ArrangePiles { .. }
        | Pending::CommandZone { .. }
        | Pending::Exert { .. } => Default::default(),
    };
    let inline = a.inline();
    loop {
        // The actions run on the state itself, with the scratch copy kept to go back to, as a
        // paused resolution's body does ([`resolve`]): a run that finishes stays as it is, and
        // a run that stops at a question or fails is undone from the copy.
        let (spare, sink) = x.copy_to_spare(s);
        // Events of a run that ends paused are discarded with it.
        let mark = sink.len();
        let question = match run(s, t, sink, record.as_slice(), starting_turn) {
            Ok(None) => return Ok(()),
            Ok(Some(question)) => question,
            Err(full) => {
                s.clone_from(spare);
                return Err(full);
            }
        };
        sink.truncate(mark);
        // The spare takes the position at the question, and the state goes back to the copy.
        std::mem::swap(s, spare);
        if inline {
            match resolve::answer_inline(s, spare, a, &question) {
                Some(c) => crate::resolution::record_choice(&mut record, &question, c, false)?,
                None => return Ok(()),
            }
            continue;
        }
        resolve::keep_what_was_seen(s, spare, chance::replaying(sink));
        s.pause_step_actions(record, question, starting_turn);
        return Ok(());
    }
}

/// Replays a step's paused turn-based actions into the scratch state up to their question, so
/// a viewer sees the position the question is asked in. Their events go to `seen` with their
/// tags if given.
pub fn replay_to_question<'a, L: Layout>(
    s: &State<L>,
    t: &GameTable,
    x: &'a mut Scratch<L>,
    seen: Option<&mut Vec<Tagged<L>>>,
) -> Result<&'a State<L>, Full> {
    let (Pending::StepActions(paused) | Pending::TurnStart(paused)) = s.pending() else {
        unreachable!("paused turn-based actions");
    };
    let starting_turn = matches!(s.pending(), Pending::TurnStart(_));
    let (spare, sink) = x.copy_to_spare(s);
    let mark = sink.len();
    let ran = run(spare, t, sink, paused.record.as_slice(), starting_turn);
    let _ = sink.asking.take_hidden();
    let _ = sink.asking.take_enter_as_copy();
    ran?;
    match seen {
        Some(seen) => seen.extend(sink.take_from(mark)),
        None => sink.truncate(mark),
    }
    Ok(spare)
}

/// Runs the step's turn-based actions on `s`, a copy, answering from `record`. Returns the
/// question they stopped at, if they did ([`crate::asking`]).
///
/// They start from what each player knew as they began, as a paused resolution's runs do
/// ([`State::resume_resolution`]), so each run asks its questions with the same candidates.
fn run<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    record: &[L::Index],
    starting_turn: bool,
) -> Result<Option<Decision<L>>, Full> {
    sink.revealed = s.resume_resolution();
    sink.asking.begin(record, true)?;
    let scopes = sink.save_scopes();
    let done = if starting_turn {
        turn::replay_turn_replacements(s, t, sink)
    } else if s.turn().number() == 0 {
        crate::game::restart::finish_opening(s, t, sink)
    } else {
        turn::step_actions(s, t, sink)
    };
    let stopped = sink.asking.end();
    sink.revealed = Bitboard::EMPTY;
    match done {
        Err(_) if stopped.is_some() => {
            sink.restore_scopes(scopes);
            // Values and copies chosen for permanents of a batch that stopped before they
            // moved.
            sink.chosen.clear();
            sink.copies.clear();
            Ok(stopped)
        }
        done => done.map(|()| None),
    }
}

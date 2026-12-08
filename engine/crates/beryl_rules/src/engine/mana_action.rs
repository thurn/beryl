//! Replays an explicit activation when its mana production asks for a replacement order.
//!
//! Implements: none. Uses the same answer recording as paused spells and turn actions.

use crate::decision::{Answers, Choice, Decision, DecisionKind, Opt};
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::replacement::event::Tagged;
use crate::scratch::Scratch;
use crate::state::{ManaAction, ManaActionStart, Pending, State};
use crate::table::GameTable;

use super::{perform_priority, perform_unpaused, questions, resolve};

/// The explicit actions that can encounter a mana replacement question.
pub(super) fn start<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    d: &Decision<L>,
    choice: Choice,
) -> Option<ManaAction<L>> {
    let pending = s.pending();
    let option = d.candidates.option(choice);
    let start = if d.kind == DecisionKind::Priority {
        let option = option?;
        if !matches!(option, Opt::Mana { .. })
            && !matches!(option, Opt::Activate { slot, ability }
                if crate::mana::is_instant(s, t, slot, ability))
        {
            return None;
        }
        ManaActionStart::Priority(d.player, option)
    } else if (matches!(
        d.kind,
        DecisionKind::ManaPayment | DecisionKind::PaymentPlan
    ) && matches!(option, Some(Opt::Mana { .. } | Opt::Activate { .. })))
        || matches!(pending, Pending::ManaPrice { .. })
        || matches!(pending, Pending::ManaColor { .. } | Pending::Outlet { .. })
        || matches!(pending, Pending::Casting(c) if matches!(c.step, crate::state::CastStep::Outlet { .. }))
    {
        ManaActionStart::of(pending)?
    } else {
        return None;
    };
    Some(ManaAction {
        start,
        choice: choice.index(),
        record: Default::default(),
    })
}

pub(super) fn perform<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    a: &mut dyn Answers<L>,
    mut action: ManaAction<L>,
) -> Result<(), Full> {
    loop {
        let mut projected = s.clone();
        x.counts.copied();
        let mark = x.events.len();
        match run(&mut projected, t, x, &action) {
            Ok(None) => {
                *s = projected;
                return Ok(());
            }
            Ok(Some(question)) => {
                x.events.truncate(mark);
                if !a.inline() {
                    s.ask(Pending::ManaAction(action));
                    return Ok(());
                }
                let Some(answer) = resolve::answer_inline(s, &projected, a, &question) else {
                    return Ok(());
                };
                crate::resolution::record_choice(&mut action.record, &question, answer, false)?;
            }
            Err(full) => {
                x.events.truncate(mark);
                return Err(full);
            }
        }
    }
}

fn run<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: &mut Scratch<L>,
    action: &ManaAction<L>,
) -> Result<Option<Decision<L>>, Full> {
    let pending = action.start.pending();
    if matches!(pending, Pending::None) {
        s.settle_question();
    } else {
        s.ask(pending);
    }
    x.events.asking.begin(action.record.as_slice(), true)?;
    let scopes = x.events.save_scopes();
    let mut external = crate::decision::Replay;
    let done = if let ManaActionStart::Priority(player, option) = action.start {
        perform_priority(s, t, x, &mut external, player, option)
    } else {
        questions::decision(s, t, &mut x.events).and_then(|d| {
            perform_unpaused(
                s,
                t,
                x,
                &mut external,
                &d,
                crate::decision::Choice(action.choice),
            )
        })
    };
    let stopped = x.events.asking.end();
    let _ = x.events.asking.take_hidden();
    let _ = x.events.asking.take_enter_as_copy();
    if done.is_err() {
        x.events.restore_scopes(scopes);
        x.events.chosen.clear();
        x.events.copies.clear();
    }
    match stopped {
        Some(question) => Ok(Some(question)),
        None => done.map(|()| None),
    }
}

pub(super) fn replay<'a, L: Layout>(
    s: &State<L>,
    t: &GameTable,
    x: &'a mut Scratch<L>,
    action: &ManaAction<L>,
    seen: Option<&mut Vec<Tagged<L>>>,
) -> Result<&'a State<L>, Full> {
    let mut state = s.clone();
    let mark = x.events.len();
    let ran = run(&mut state, t, x, action);
    match seen {
        Some(seen) => seen.extend(x.events.take_from(mark)),
        None => x.events.truncate(mark),
    }
    ran?;
    Ok(x.copy_to_spare(&state).0)
}

/// A replacement choice is rebuilt from the action and its answers, as it was first asked.
pub(super) fn decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    action: &ManaAction<L>,
) -> Result<Decision<L>, Full> {
    let mut projected = s.clone();
    let mut scratch = Scratch::new();
    run(&mut projected, t, &mut scratch, action)
        .map(|question| question.expect("the action still waits for its replacement choice"))
}

//! Playing a combo's iterations: the answers the session gives the combo's player
//! ([`answer`]), and the trial run on a copy of the game that decides whether a combo is
//! offered ([`trial`]).

use vellum_card::{ComboDef, ComboPick, ComboStep};
use vellum_engine::card::{Ability, Purpose};
use vellum_engine::chance::Chance;
use vellum_engine::state::StackEntry;
use vellum_engine::{
    Choice, Decision, DecisionKind, GameTable, Large, Layout, Opt, Outcome, Relayout, Replay,
    Scratch, Seat, State, Step, StepPosition, UnsignedNumber, apply, next_in_step,
};

use super::super::boards::{lend, ran_out};

/// The most iterations a combo that runs until the game ends plays, in its trial run and in
/// play: a loop that has not won by then is taken to be one that never does.
pub(in crate::game) const MOST_ITERATIONS: u32 = 10_000;

/// How far a run has gone.
#[derive(Clone, Debug, Default)]
pub(in crate::game) struct Progress {
    /// Whole iterations done.
    pub(in crate::game) ran: u32,
    /// The step of the iteration under way that comes next.
    step: usize,
    /// For a [`ComboStep::Pass`] under way, the stack entry it is waiting to see resolve.
    top: Option<StackEntry<Large>>,
}

/// Why a run stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::game) enum Stop {
    /// It ran the iterations it was asked for.
    Done,
    /// Its next step can't be taken here, a decision came that its answers don't cover, or
    /// it ran [`MOST_ITERATIONS`] without the game ending.
    Failed,
}

/// The combo player's answer to their decision `d` in `s`, the game of `t`, as `combo` gives
/// it, with `progress` the run so far, which this moves on. `count` is how many iterations
/// the run plays, if it does not run until the game ends.
///
/// At a priority, the run takes the next step of its iteration. [`ComboStep::Pass`] passes
/// until the entry on top of the stack when it began has left the stack, and with the stack
/// empty there is nothing to wait for. Once the last step is taken, the next priority begins
/// the next iteration, or ends the run with `count` done. Any other decision is answered by
/// the first of [`ComboDef::answers`] for its purpose that names a candidate.
pub(in crate::game) fn answer<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    combo: &ComboDef,
    count: Option<u32>,
    progress: &mut Progress,
) -> Result<Choice, Stop> {
    if d.kind != DecisionKind::Priority {
        return (combo.answers.iter())
            .filter(|a| a.purpose == d.prompt.purpose)
            .find_map(|a| pick(t, s, d, a.pick))
            .ok_or(Stop::Failed);
    }
    let pass = || find(d, |o| o == Opt::Pass).ok_or(Stop::Failed);
    loop {
        let Some(&step) = combo.iteration.get(progress.step) else {
            progress.ran += 1;
            progress.step = 0;
            if count.is_some_and(|n| progress.ran >= n) {
                return Err(Stop::Done);
            }
            if progress.ran >= MOST_ITERATIONS {
                return Err(Stop::Failed);
            }
            continue;
        };
        match step {
            ComboStep::Pass => {
                let stack = s.stack();
                match &progress.top {
                    Some(top) if stack.iter().any(|e| e.relayout() == *top) => return pass(),
                    Some(_) => {
                        progress.top = None;
                        progress.step += 1;
                    }
                    None => match stack.last() {
                        Some(top) => {
                            progress.top = Some(top.relayout());
                            return pass();
                        }
                        None => progress.step += 1,
                    },
                }
            }
            ComboStep::Cast { card, costs } => {
                progress.step += 1;
                return find(d, |o| {
                    matches!(o, Opt::Cast { slot, costs: c, .. } if c == costs && s.name(t, slot) == card)
                })
                .ok_or(Stop::Failed);
            }
            ComboStep::TapForMana { card } => {
                progress.step += 1;
                return find(
                    d,
                    |o| matches!(o, Opt::Mana { slot, .. } if s.name(t, slot) == card),
                )
                .ok_or(Stop::Failed);
            }
            ComboStep::Activate { card, ability } => {
                progress.step += 1;
                return find(d, |o| {
                    matches!(o, Opt::Activate { slot, ability: a } if a == ability && s.name(t, slot) == card)
                })
                .ok_or(Stop::Failed);
            }
        }
    }
}

/// The first candidate of `d` that is `wanted`. A decision among objects, such as the target
/// of a triggered ability, offers each object as [`Opt::Object`].
fn find<L: Layout>(d: &Decision<L>, wanted: impl Fn(Opt<L>) -> bool) -> Option<Choice> {
    (0..d.len())
        .map(|i| Choice(u16::try_from(i).unwrap_or(u16::MAX)))
        .find(|&c| {
            (d.candidates
                .option(c)
                .or_else(|| d.candidates.object(c).map(Opt::Object)))
            .is_some_and(&wanted)
        })
}

/// The candidate of `d` that `pick` names, if one is offered.
fn pick<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    pick: ComboPick,
) -> Option<Choice> {
    let player = d.player;
    match pick {
        ComboPick::Named(name) => find(d, |o| match o {
            Opt::Number(n) => value_name(t, s, d, n.to_u8_saturating()) == Some(name),
            _ => o
                .object_named(s)
                .is_some_and(|slot| s.name(t, slot) == name),
        })
        // A choice of objects, such as a target, offers them as objects, not options.
        .or_else(|| {
            (0..d.len())
                .map(|i| Choice(u16::try_from(i).unwrap_or(u16::MAX)))
                .find(|&c| {
                    d.candidates
                        .object(c)
                        .is_some_and(|slot| s.name(t, slot) == name)
                })
        }),
        ComboPick::Opponent => find(d, |o| {
            matches!(o, Opt::Player(p) | Opt::AttackPlayer(p) if p != player)
                || (o == Opt::Defender(None))
        }),
        ComboPick::You => find(d, |o| matches!(o, Opt::Player(p) if p == player)),
        ComboPick::Yes => find(d, |o| o == Opt::Yes),
        ComboPick::No => find(d, |o| o == Opt::No),
        // A choice of objects is finished with none picked (a scry keeps its cards on top);
        // anything else takes what the engine offers first, as its proposed payment.
        ComboPick::Default => find(d, |o| o == Opt::Done).or((!d.is_empty()).then_some(Choice(0))),
    }
}

/// The name of the dungeon or room that the number `n` stands for in `d`, a choice of either.
fn value_name<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    n: u8,
) -> Option<&'static str> {
    match d.prompt.purpose {
        Purpose::Dungeon => t.dungeon::<L::Card>(n).map(|(_, def)| def.name),
        Purpose::Room => {
            let (_, def) = t.dungeon::<L::Card>(s.dungeon_place(d.player).dungeon())?;
            (def.faces[0].abilities.iter())
                .filter_map(Ability::room_of)
                .nth(usize::from(n))
                .map(|room| room.name)
        }
        _ => None,
    }
}

/// Whether `combo`, started by `human` at their decision `d` in `s`, reaches its outcome when
/// played on a copy of the game with the opponents passing at every priority: the game ends
/// with `human` winning for a combo with no `count`, or `count` iterations complete. `seen` is
/// the step the game is in: a run that goes past it fails. None if the copy runs out of the
/// capacity of its layout, where the caller tries again in [`Large`].
pub(in crate::game) fn trial<L: Layout>(
    t: &GameTable,
    mut s: State<L>,
    mut d: Decision<L>,
    human: Seat,
    seen: StepPosition,
    combo: &ComboDef,
    count: Option<u32>,
) -> Option<bool> {
    let mut scratch = Scratch::new();
    // The trial's own chance, so a replay's record of what chance produced is left alone.
    let mut chance = Chance::default();
    let mut progress = Progress::default();
    loop {
        let c = if d.decider == human {
            match answer(t, &s, &d, combo, count, &mut progress) {
                Ok(c) => c,
                Err(stop) => return Some(stop == Stop::Done),
            }
        } else if d.kind == DecisionKind::Priority {
            find(&d, |o| o == Opt::Pass)?
        } else {
            Choice(0)
        };
        lend(&mut scratch, &mut chance, |x| {
            apply(&mut s, t, x, &mut Replay, c);
        });
        let step = lend(&mut scratch, &mut chance, |x| {
            next_in_step(&mut s, t, x, &mut Replay, seen)
        });
        if ran_out(&s) {
            return None;
        }
        // Nobody reads the copy's events.
        scratch.events.drain_tagged().for_each(drop);
        d = match step {
            Some(Step::Decide(next)) => next,
            Some(Step::Over(Outcome::Win(winner))) => {
                return Some(winner == human && count.is_none());
            }
            Some(Step::Over(_)) | None => return Some(false),
        };
    }
}

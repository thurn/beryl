//! Combo entries for the agents: a loop a player can run, such as Acererak the Archlich cast for
//! free again and again, written as a `vellum_card::ComboDef` (`vellum_cards`' `src/combos/`).
//!
//! A win by a loop of 80 casts lies beyond any search's per-decision budget, so a search can't
//! value assembling the pieces or running the loop. Here the agents play a combo's iterations on
//! a copy of the game, the trial run, with the opponents passing at each priority: a decision
//! from which the trial run wins is as good as won for its player.

use vellum_engine::card::{Ability, ComboDef, ComboPick, ComboStep, Place, Purpose};
use vellum_engine::chance::Chance;
use vellum_engine::profile::Limits;
use vellum_engine::state::StackEntry;
use vellum_engine::{
    Choice, Decision, DecisionKind, GameTable, Layout, Opt, Outcome, Profile, Replay, Scratch,
    Seat, State, Step, StepPosition, UnsignedNumber, Zone, ZoneKey, apply, next_in_step,
};

/// The most iterations a trial run plays: a loop that has not won by then never does.
const MOST_ITERATIONS: u32 = 10_000;

/// How far a run has gone.
struct Progress<L: Layout> {
    ran: u32,
    step: usize,
    /// For a [`ComboStep::Pass`] under way, the stack entry it waits to see resolve.
    top: Option<StackEntry<L>>,
}

impl<L: Layout> Default for Progress<L> {
    fn default() -> Self {
        Self {
            ran: 0,
            step: 0,
            top: None,
        }
    }
}

/// The answer `combo` gives its player's decision `d` in `s`, with `progress` the run so far.
/// None where the run can't go on: its step can't be taken, no answer fits, or it has run
/// [`MOST_ITERATIONS`].
fn answer<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    combo: &ComboDef,
    progress: &mut Progress<L>,
) -> Option<Choice> {
    if d.kind != DecisionKind::Priority {
        return (combo.answers.iter())
            .filter(|a| a.purpose == d.prompt.purpose)
            .find_map(|a| pick(t, s, d, a.pick));
    }
    let pass = || find(d, |o| o == Opt::Pass);
    loop {
        let Some(&step) = combo.iteration.get(progress.step) else {
            progress.ran += 1;
            progress.step = 0;
            if progress.ran >= MOST_ITERATIONS {
                return None;
            }
            continue;
        };
        match step {
            ComboStep::Pass => {
                let stack = s.stack();
                match &progress.top {
                    Some(top) if stack.iter().any(|e| e == top) => return pass(),
                    Some(_) => {
                        progress.top = None;
                        progress.step += 1;
                    }
                    None => match stack.last() {
                        Some(top) => {
                            progress.top = Some(top.clone());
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
                });
            }
            ComboStep::Activate { card, ability } => {
                progress.step += 1;
                return find(d, |o| {
                    matches!(o, Opt::Activate { slot, ability: a } if a == ability && s.name(t, slot) == card)
                });
            }
        }
    }
}

fn find<L: Layout>(d: &Decision<L>, wanted: impl Fn(Opt<L>) -> bool) -> Option<Choice> {
    (0..d.len())
        .map(|i| Choice(u16::try_from(i).unwrap_or(u16::MAX)))
        .find(|&c| d.candidates.option(c).is_some_and(&wanted))
}

fn pick<L: Layout>(t: &GameTable, s: &State<L>, d: &Decision<L>, pick: ComboPick) -> Option<Choice> {
    let player = d.player;
    match pick {
        ComboPick::Named(name) => find(d, |o| match o {
            Opt::Number(n) => value_name(t, s, d, n.to_u8_saturating()) == Some(name),
            _ => o.object_named(s).is_some_and(|slot| s.name(t, slot) == name),
        }),
        ComboPick::Opponent => find(d, |o| {
            matches!(o, Opt::Player(p) | Opt::AttackPlayer(p) if p != player)
                || (o == Opt::Defender(None))
        }),
        ComboPick::You => find(d, |o| matches!(o, Opt::Player(p) if p == player)),
        ComboPick::Yes => find(d, |o| o == Opt::Yes),
        ComboPick::No => find(d, |o| o == Opt::No),
        ComboPick::Default => find(d, |o| o == Opt::Done).or((!d.is_empty()).then_some(Choice(0))),
    }
}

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

/// Whether `combo`'s pieces are where it says, for `player`.
fn placed<L: Layout>(t: &GameTable, s: &State<L>, player: Seat, combo: &ComboDef) -> bool {
    combo.pieces.iter().all(|&(card, zone)| {
        s.zone(ZoneKey::Of(player, zone)).any(|slot| {
            s.name(t, slot) == card && (zone != Zone::Battlefield || s.controller(slot) == player)
        })
    })
}

/// The first answer of a combo of `combos` whose trial run from `d`, the decision of its
/// decider in `s`, wins the game for them within the step the game is in; none if no combo
/// does. The trial plays on a copy with the decision budgets lifted as a player game's are,
/// since the loop's casts would pass a search's budget of decisions in a turn.
pub fn winning<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    combos: &[&'static ComboDef],
) -> Option<Choice> {
    let me = d.decider;
    combos.iter().find_map(|combo| {
        if !placed(t, s, me, combo) {
            return None;
        }
        let first = answer(t, s, d, combo, &mut Progress::default())?;
        trial(t, s, d, me, combo).then_some(first)
    })
}

#[cold]
#[inline(never)]
fn trial<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    me: Seat,
    combo: &ComboDef,
) -> bool {
    play(t, &mut s.clone(), d, me, combo)
}

/// Plays `combo`'s iterations on `s` from `d`, the decision of `me`, with the opponents
/// passing, and says whether `me` won.
fn play<L: Layout>(
    t: &GameTable,
    s: &mut State<L>,
    d: &Decision<L>,
    me: Seat,
    combo: &ComboDef,
) -> bool {
    s.set_profile(Profile {
        limits: Limits::PLAYER,
        ..s.profile()
    });
    let seen: StepPosition = s.step_position();
    let mut x = Scratch::new();
    x.events.set_chance(Some(Chance::default()));
    let mut d = d.clone();
    if !at_decision(t, s, &mut x, &d, seen) {
        if std::env::var_os("COMBO_DEBUG").is_some() { eprintln!("not at decision"); }
        return false;
    }
    let mut progress = Progress::default();
    loop {
        let c = if d.len() == 1 {
            Choice(0)
        } else if d.decider == me {
            match answer(t, s, &d, combo, &mut progress) {
                Some(c) => c,
                None => {
                    if std::env::var_os("COMBO_DEBUG").is_some() {
                        eprintln!("trial stops after {} at {:?} {:?} {:?}", progress.ran, d.kind, d.prompt.purpose, (0..d.len()).map(|i| d.candidates.option(Choice(i as u16))).collect::<Vec<_>>());
                    }
                    return false;
                }
            }
        } else if d.kind == DecisionKind::Priority {
            match find(&d, |o| o == Opt::Pass) {
                Some(c) => c,
                None => return false,
            }
        } else {
            Choice(0)
        };
        apply(s, t, &mut x, &mut Replay, c);
        let step = next_in_step(s, t, &mut x, &mut Replay, seen);
        x.events.drain_tagged().for_each(drop);
        d = match step {
            Some(Step::Decide(next)) => next,
            Some(Step::Over(Outcome::Win(winner))) => return winner == me,
            Some(Step::Over(o)) => { if std::env::var_os("COMBO_DEBUG").is_some() { eprintln!("over {o:?} after {}", progress.ran); } return false }
            None => { if std::env::var_os("COMBO_DEBUG").is_some() { eprintln!("step ended after {}", progress.ran); } return false }
        };
    }
}

/// Whether `d`, a priority of its own player's, starts a combo of `combos` that wins: a
/// rollout that reaches it ends there as that player's win.
#[cold]
#[inline(never)]
pub(crate) fn wins<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    combos: &[&'static ComboDef],
) -> bool {
    d.kind == DecisionKind::Priority
        && d.decider == d.player
        && winning(t, s, d, combos).is_some()
}

/// The rollout policy's combo rule, for its player's decision `d` in `s`: the first answer of
/// a combo whose trial run wins from here, and at a choice that is not a priority, the
/// candidate after which one does at its player's next priority in this step.
#[cold]
#[inline(never)]
pub(crate) fn rule<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    combos: &[&'static ComboDef],
) -> Option<Choice> {
    if let Some(c) = winning(t, s, d, combos) {
        return Some(c);
    }
    if d.kind == DecisionKind::Priority {
        return defuse(t, s, d, combos);
    }
    if let Some(c) = keep_pieces(t, s, d, combos) {
        return Some(c);
    }
    if d.len() > 16 {
        return None;
    }
    (0..d.len())
        .map(|i| Choice(u16::try_from(i).unwrap_or(u16::MAX)))
        .find(|&c| winning_after(t, s, d, c, combos))
}

/// Whether, after `c` answers `d`, its player reaches a priority later in this step from which
/// a combo of `combos` wins, with every other decision answered by its first candidate and
/// the opponents passing.
fn winning_after<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    c: Choice,
    combos: &[&'static ComboDef],
) -> bool {
    let me = d.player;
    let mut s = s.clone();
    s.set_profile(Profile {
        limits: Limits::PLAYER,
        ..s.profile()
    });
    let seen = s.step_position();
    let mut x = Scratch::new();
    x.events.set_chance(Some(Chance::default()));
    if !at_decision(t, &mut s, &mut x, d, seen) {
        return false;
    }
    let mut c = c;
    for _ in 0..64 {
        apply(&mut s, t, &mut x, &mut Replay, c);
        let step = next_in_step(&mut s, t, &mut x, &mut Replay, seen);
        x.events.drain_tagged().for_each(drop);
        let Some(Step::Decide(next)) = step else {
            return false;
        };
        if next.decider == me && next.kind == DecisionKind::Priority {
            return winning(t, &s, &next, combos).is_some();
        }
        // Every other choice is finished with nothing more picked where it can be.
        c = match find(&next, |o| o == Opt::Pass || o == Opt::Done) {
            Some(c) => c,
            None if next.kind == DecisionKind::Priority => return false,
            None => Choice(0),
        };
    }
    false
}

/// Whether `s` stands at decision `d`, as a decision `next` returned does. One the policy is
/// asked inline, in the middle of a resolution, is not: the trial can't apply an answer to it.
fn at_decision<L: Layout>(
    t: &GameTable,
    s: &mut State<L>,
    x: &mut Scratch<L>,
    d: &Decision<L>,
    seen: StepPosition,
) -> bool {
    matches!(next_in_step(s, t, x, &mut Replay, seen),
        Some(Step::Decide(now)) if now.kind == d.kind && now.len() == d.len() && now.decider == d.decider)
}

/// At `d`, a priority of its own player's in `s`, plays a combo of `combos` whose trial run
/// wins on `s` itself, leaving it at the game's end: the loop as one move, whose result is the
/// trial's end state. False, with `s` unchanged, where none wins.
#[cold]
#[inline(never)]
pub(crate) fn run<L: Layout>(
    t: &GameTable,
    s: &mut State<L>,
    d: &Decision<L>,
    combos: &[&'static ComboDef],
) -> bool {
    if d.kind != DecisionKind::Priority || d.decider != d.player {
        return false;
    }
    let me = d.decider;
    combos.iter().any(|combo| {
        if !placed(t, s, me, combo) || answer(t, s, d, combo, &mut Progress::default()).is_none() {
            return false;
        }
        let mut copy = s.clone();
        let profile = copy.profile();
        if !play(t, &mut copy, d, me, combo) {
            return false;
        }
        copy.set_profile(profile);
        *s = copy;
        true
    })
}

/// At its player's priority with a spell or ability on the stack, where letting everything
/// resolve hands an opponent a winning combo, the first candidate after which no opponent's
/// combo wins at their next priority in this step.
fn defuse<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    combos: &[&'static ComboDef],
) -> Option<Choice> {
    if s.stack().is_empty() || d.len() > 32 {
        return None;
    }
    let pass = find(d, |o| o == Opt::Pass)?;
    if !opponent_wins_after(t, s, d, pass, combos) {
        return None;
    }
    (0..d.len())
        .map(|i| Choice(u16::try_from(i).unwrap_or(u16::MAX)))
        .filter(|&c| c != pass)
        .find(|&c| !opponent_wins_after(t, s, d, c, combos))
}

/// Whether, after `c` answers `d`, an opponent of its player reaches a priority later in this
/// step from which a combo wins: the player passes and finishes each choice with nothing more
/// picked, and the opponents choose by [`rule`] where it answers.
fn opponent_wins_after<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    c: Choice,
    combos: &[&'static ComboDef],
) -> bool {
    let me = d.player;
    let mut s = s.clone();
    s.set_profile(Profile {
        limits: Limits::PLAYER,
        ..s.profile()
    });
    let seen = s.step_position();
    let mut x = Scratch::new();
    x.events.set_chance(Some(Chance::default()));
    if !at_decision(t, &mut s, &mut x, d, seen) {
        return false;
    }
    let mut c = c;
    for _ in 0..64 {
        apply(&mut s, t, &mut x, &mut Replay, c);
        let step = next_in_step(&mut s, t, &mut x, &mut Replay, seen);
        x.events.drain_tagged().for_each(drop);
        let Some(Step::Decide(next)) = step else {
            return false;
        };
        let theirs = next.decider != me;
        if theirs && next.kind == DecisionKind::Priority {
            if winning(t, &s, &next, combos).is_some() {
                return true;
            }
        } else if theirs && let Some(answer) = (next.len() <= 16)
            .then(|| (0..next.len()).map(|i| Choice(i as u16)).find(|&a| winning_after(t, &s, &next, a, combos)))
            .flatten()
        {
            c = answer;
            continue;
        }
        c = match find(&next, |o| o == Opt::Pass || o == Opt::Done) {
            Some(c) => c,
            None if next.kind == DecisionKind::Priority => return false,
            None => Choice(0),
        };
    }
    false
}

/// At a choice of cards bound for its player's hand, the first that is a piece of a combo;
/// at one bound for a library, the first that is not, where some candidate is.
fn keep_pieces<L: Layout>(
    t: &GameTable,
    s: &State<L>,
    d: &Decision<L>,
    combos: &[&'static ComboDef],
) -> Option<Choice> {
    if d.kind != DecisionKind::ChooseObject {
        return None;
    }
    let piece = |c: Choice| {
        d.candidates.object(c).is_some_and(|slot| {
            let name = s.name(t, slot);
            (combos.iter()).any(|combo| combo.pieces.iter().any(|&(card, _)| card == name))
        })
    };
    let all = (0..d.len()).map(|i| Choice(u16::try_from(i).unwrap_or(u16::MAX)));
    match d.prompt.places[0] {
        Place::Hand => all.clone().find(|&c| piece(c)),
        Place::Top | Place::OnTop | Place::Bottom if all.clone().any(piece) => {
            all.clone().find(|&c| d.candidates.object(c).is_some() && !piece(c))
        }
        _ => None,
    }
}

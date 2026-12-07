//! Choosing which instructions a modal spell will follow before choosing its targets.
//!
//! Implements: CR 700.2a, CR 700.2c, CR 700.2d

use beryl_card::{Modal, ModeIx, ModePicks, Prompt, Purpose, SpecIx, TargetSpec};
use beryl_kernel::memos::Memo;

use crate::bitboard::Bitboard;
use crate::decision::{Decision, DecisionKind, Opt};
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::state::{CastStep, Casting, StackEntry, State};
use crate::table::{Capability, GameTable};

use super::steps::top;
use super::targets::{Itself, enough_candidates, printed_on};

/// The step after announcing X and Phyrexian payments, if any: the modes of a modal spell
/// whose modes were not chosen yet, else its targets. A spell with X and modes chose its modes
/// before X ([`before_x`]).
#[inline]
pub(super) fn first<L: Layout>(s: &State<L>, t: &GameTable, entry: &StackEntry<L>) -> CastStep<L> {
    if t.can(Capability::ModalSpells) && definition(t, entry).is_some() && !chosen(s, entry) {
        CastStep::Modes(ModePicks::default())
    } else {
        CastStep::TargetCount
    }
}

/// The first step of a spell with an X to announce: its modes, if it is modal, and X after
/// them ([CR 601.2b]): "If the spell is modal, the player announces the mode choice (see rule
/// 700.2). ... If the spell has a variable cost that will be paid as it's being cast (such as
/// an {X} in its mana cost; see rule 107.3), the player announces the value of that
/// variable." Kozilek's Command asks its two modes, then X, then its targets.
///
/// [CR 601.2b]: https://yawgatog.com/resources/magic-rules/#R6012b
#[inline]
pub(super) fn before_x<L: Layout>(t: &GameTable, entry: &StackEntry<L>) -> CastStep<L> {
    if t.can(Capability::ModalSpells) && definition(t, entry).is_some() {
        CastStep::Modes(ModePicks::default())
    } else {
        CastStep::X
    }
}

/// Whether the spell of `entry` has its modes chosen already, as one with an X does once X is
/// announced ([`before_x`]).
#[cold]
#[inline(never)]
fn chosen<L: Layout>(s: &State<L>, entry: &StackEntry<L>) -> bool {
    entry
        .spell()
        .is_some_and(|spell| !s.spell_modes(spell.slot).is_empty())
}

pub(crate) fn definition<L: Layout>(
    t: &GameTable,
    entry: &StackEntry<L>,
) -> Option<&'static Modal> {
    entry.ability_in(t)?.modes()
}

/// The minimum and maximum number of modes `player` chooses for `modal` as it is cast
/// (see CR 601.2b, CR 700.2a).
#[cold]
#[inline(never)]
fn mode_bounds<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    modal: &Modal,
    player: crate::ids::Seat,
    itself: Itself<L>,
) -> (u8, u8) {
    let Some(extra) = modal.extra else {
        return (modal.choose, modal.choose);
    };
    let holds = itself
        .spell
        .is_some_and(|slot| crate::interpret::holds_for(s, t, slot, player, &extra.condition));
    if holds {
        let min = if extra.optional {
            modal.choose
        } else {
            extra.max
        };
        (min, extra.max)
    } else {
        (modal.choose, modal.choose)
    }
}

/// Whether a player can announce a complete set of legal modes (see CR 601.2b).
#[cold]
#[inline(never)]
pub(super) fn can_choose<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    modal: &Modal,
    player: crate::ids::Seat,
    itself: Itself<L>,
    x: u8,
) -> bool {
    let (min_choose, _) = mode_bounds(s, t, modal, player, itself);
    let legal = legal_modes(s, t, modal, player, itself, x).count_ones();
    if modal.repeat {
        legal > 0
    } else {
        legal >= u32::from(min_choose)
    }
}

/// CR 700.2a: "If one of the modes would be illegal (due to an inability to choose legal
/// targets, for example), that mode can't be chosen."
#[cold]
#[inline(never)]
fn legal_modes<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    modal: &Modal,
    player: crate::ids::Seat,
    itself: Itself<L>,
    x: u8,
) -> u8 {
    modal
        .modes
        .iter()
        .enumerate()
        .fold(0, |legal, (index, mode)| {
            let available = mode.targets.iter().all(|spec| {
                spec.required() == 0
                    || enough_candidates(s, t, spec, player, itself, x, None, || {
                        printed_on(s, itself, None)
                    })
            });
            if available {
                legal | (1 << index)
            } else {
                legal
            }
        })
}

#[cold]
#[inline(never)]
pub(super) fn decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
    picks: ModePicks,
) -> Result<Decision<L>, Full> {
    let entry = top(s);
    let modal = definition(t, entry).expect("a modal spell");
    let itself = Itself::top(entry);
    let (min_choose, max_choose) = mode_bounds(s, t, modal, c.player, itself);
    let mut list = L::Queue::default();
    let legal = legal_modes(
        s,
        t,
        modal,
        c.player,
        itself,
        beryl_kernel::UnsignedNumber::to_u8_saturating(entry.x),
    );
    for (index, _) in (0u8..).zip(modal.modes) {
        let mode = ModeIx::new(index);
        if legal & (1 << index) != 0 && (modal.repeat || picks.count(mode) == 0) {
            list.push(Opt::Number(L::Count::from(index)))?;
        }
    }
    if picks.len() >= min_choose && picks.len() < max_choose {
        list.push(Opt::Pass)?;
    }
    let prompt = Prompt::new(Purpose::Modes)
        .count(u16::from(max_choose))
        .most(u16::from(max_choose - picks.len()));
    Ok(
        Decision::options(c.player, DecisionKind::Mode, list, prompt)
            .about(Bitboard::single(entry.spell().expect("a spell").slot)),
    )
}

/// Applies one answer (`Opt::Number` or `Opt::Pass`) to a modal spell's mode prompt.
#[cold]
#[inline(never)]
pub(super) fn answer<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    player: crate::ids::Seat,
    picks: ModePicks,
    option: Option<Opt<L>>,
    x: bool,
) -> Result<CastStep<L>, Full> {
    match option {
        Some(Opt::Pass) => finish(s, picks, x),
        Some(Opt::Number(n)) => pick(
            s,
            t,
            player,
            picks,
            ModeIx::new(beryl_kernel::UnsignedNumber::to_u8_saturating(n)),
            x,
        ),
        _ => unreachable!("mode"),
    }
}

#[cold]
#[inline(never)]
fn pick<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    player: crate::ids::Seat,
    picks: ModePicks,
    mode: ModeIx,
    x: bool,
) -> Result<CastStep<L>, Full> {
    let entry = top(s);
    let modal = definition(t, entry).expect("a modal spell");
    let itself = Itself::top(entry);
    let (min_choose, max_choose) = mode_bounds(s, t, modal, player, itself);
    let picks = picks.with(mode);
    if picks.len() < min_choose {
        return Ok(CastStep::Modes(picks));
    }
    if picks.len() < max_choose {
        let legal = legal_modes(
            s,
            t,
            modal,
            player,
            itself,
            beryl_kernel::UnsignedNumber::to_u8_saturating(entry.x),
        );
        let has_unpicked = (0u8..).zip(modal.modes).any(|(index, _)| {
            legal & (1 << index) != 0 && (modal.repeat || picks.count(ModeIx::new(index)) == 0)
        });
        if has_unpicked {
            return Ok(CastStep::Modes(picks));
        }
    }
    finish(s, picks, x)
}

/// Locks in the chosen modes and advances to X or targets (see CR 601.2b).
#[cold]
#[inline(never)]
pub(super) fn finish<L: Layout>(
    s: &mut State<L>,
    picks: ModePicks,
    x: bool,
) -> Result<CastStep<L>, Full> {
    let slot = top(s).spell().expect("a spell").slot;
    s.remember(slot, Memo::Modes(picks))?;
    // A spell with an X to announce announces it after its modes (see CR 601.2b).
    Ok(if x {
        CastStep::X
    } else {
        CastStep::TargetCount
    })
}

/// CR 700.2c: "its controller will need to choose those targets only if they chose
/// that mode." CR 700.2d: "If that mode requires a target, the same player or object may
/// be chosen as the target for each of those modes, or different targets may be chosen."
#[cold]
#[inline(never)]
pub(super) fn target<L: Layout>(
    s: &State<L>,
    modal: &Modal,
    entry: &StackEntry<L>,
    spec: SpecIx,
) -> Option<&'static TargetSpec> {
    let picks = s.spell_modes(entry.spell()?.slot);
    let (mode, spec) = modal.target(picks, spec)?;
    mode.targets.get(spec.index())
}

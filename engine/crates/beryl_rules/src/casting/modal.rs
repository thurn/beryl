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

/// The first casting step after announcing X, if any
/// (see [CR 601.2b]): "If the spell is modal, the player announces the mode choice".
///
/// [CR 601.2b]: https://yawgatog.com/resources/magic-rules/#R6012b
#[inline]
pub(super) fn first<L: Layout>(t: &GameTable, entry: &StackEntry<L>) -> CastStep<L> {
    if t.can(Capability::ModalSpells) && definition(t, entry).is_some() {
        CastStep::Modes(ModePicks::default())
    } else {
        CastStep::TargetCount
    }
}

pub(crate) fn definition<L: Layout>(
    t: &GameTable,
    entry: &StackEntry<L>,
) -> Option<&'static Modal> {
    entry.ability_in(t)?.modes()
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
    let legal = legal_modes(s, t, modal, player, itself, x).count_ones();
    if modal.repeat {
        legal > 0
    } else {
        legal >= u32::from(modal.choose)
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
    let mut list = L::Queue::default();
    let legal = legal_modes(s, t, modal, c.player, Itself::top(entry), entry.x);
    for (index, _) in (0u8..).zip(modal.modes) {
        let mode = ModeIx::new(index);
        if legal & (1 << index) != 0 && (modal.repeat || picks.count(mode) == 0) {
            list.push(Opt::Number(index))?;
        }
    }
    let prompt = Prompt::new(Purpose::Modes)
        .count(u16::from(modal.choose))
        .most(u16::from(modal.choose - picks.len()));
    Ok(
        Decision::options(c.player, DecisionKind::Mode, list, prompt)
            .about(Bitboard::single(entry.spell().expect("a spell").slot)),
    )
}

#[cold]
#[inline(never)]
pub(super) fn pick<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    picks: ModePicks,
    mode: ModeIx,
) -> Result<CastStep<L>, Full> {
    let entry = top(s);
    let modal = definition(t, entry).expect("a modal spell");
    let picks = picks.with(mode);
    if picks.len() < modal.choose {
        return Ok(CastStep::Modes(picks));
    }
    let slot = entry.spell().expect("a spell").slot;
    s.remember(slot, Memo::Modes(picks))?;
    Ok(CastStep::TargetCount)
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

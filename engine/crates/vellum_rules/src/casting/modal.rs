//! Choosing which instructions a modal spell will follow before choosing its targets.
//!
//! Implements: CR 700.2a, CR 700.2c, CR 700.2d, CR 702.183a, CR 702.42a, CR 702.42b, CR 702.172a

use vellum_card::{
    CastingOption, Castings, Face, Modal, ModeIx, ModePicks, Part, Prompt, Purpose, SpecIx,
    TargetSpec,
};
use vellum_kernel::memos::Memo;

use crate::bitboard::Bitboard;
use crate::decision::{Decision, DecisionKind, Opt};
use crate::fixed::Full;
use crate::layout::{Layout, Queue};
use crate::state::{CastStep, Casting, StackEntry, StackItem, State, TargetPlaces, placed};
use crate::table::{Capability, GameTable};

use super::costs::{Payability, add_mode_costs, base_spell_cost, fit_cost};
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
/// (see CR 601.2b, CR 700.2a). A spell cast with its entwine cost chooses every mode without
/// being asked ([`choose_all`]).
///
/// A spree spell chooses one or more ([CR 702.172a]): "Spree means 'Choose one or more modes.
/// As an additional cost to cast this spell, pay the costs associated with those modes.'"
///
/// [CR 702.172a]: https://yawgatog.com/resources/magic-rules/#R702172a
#[cold]
#[inline(never)]
pub(super) fn mode_bounds<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    modal: &Modal,
    player: crate::ids::Seat,
    itself: Itself<L>,
) -> (u8, u8) {
    if modal.spree {
        return (1, every_mode(modal));
    }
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

/// Whether `costs` pays `face`'s entwine cost ([`CastingOption::Entwine`]).
fn entwines(face: &Face, costs: Castings) -> bool {
    !costs.is_empty()
        && costs
            .paid(face)
            .any(|option| matches!(option, CastingOption::Entwine { .. }))
}

/// The number of modes of `modal`, as many as a spell can choose.
fn every_mode(modal: &Modal) -> u8 {
    u8::try_from(modal.modes.len())
        .unwrap_or(u8::MAX)
        .min(ModePicks::MAX_PICKS)
}

/// Whether the spell being cast, `entry`, had its entwine cost chosen.
#[allow(
    clippy::disallowed_methods,
    reason = "reads the casting options printed on the face being cast"
)]
#[cold]
#[inline(never)]
pub(super) fn entwined<L: Layout>(t: &GameTable, entry: &StackEntry<L>) -> bool {
    match entry.item {
        StackItem::Spell {
            card, face, costs, ..
        } => entwines(t.def(card).face(face), costs),
        StackItem::Activated { .. } | StackItem::Triggered { .. } => false,
    }
}

/// Whether casting `face` with `costs` is refused because its entwine cost is chosen and not
/// every mode is legal: an entwined spell chooses them all (see CR 700.2a and CR 702.42a).
#[cold]
#[inline(never)]
pub(super) fn entwine_refused<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    face: &Face,
    costs: Castings,
    player: crate::ids::Seat,
    itself: Itself<L>,
) -> bool {
    entwines(face, costs)
        && face
            .spell_ability_with(costs)
            .and_then(vellum_card::Ability::modes)
            .is_some_and(|modal| {
                let every = u8::MAX >> (8 - modal.modes.len().min(8));
                legal_modes(s, t, modal, player, itself, 0) != every
            })
}

/// CR 700.2a: "If one of the modes would be illegal (due to an inability to choose legal
/// targets, for example), that mode can't be chosen."
#[cold]
#[inline(never)]
pub(super) fn legal_modes<L: Layout>(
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

/// CR 702.183a: "Choose one. As an additional cost to cast this spell, pay the cost
/// associated with that mode." For spells with multiple costed picks, each offer leaves
/// a complete, payable selection. The search visits combinations in printed order.
#[cold]
#[inline(never)]
pub(super) fn payable_modes(
    modal: &Modal,
    picks: ModePicks,
    legal: u8,
    min: u8,
    mut pays: impl FnMut(ModePicks) -> Result<bool, Full>,
) -> Result<u8, Full> {
    let available = unpicked(modal, picks, legal);
    let mut offered = 0;
    for (index, _) in (0u8..).zip(modal.modes) {
        if available & (1 << index) == 0 {
            continue;
        }
        let next = picks.with(ModeIx::new(index));
        if can_finish(
            modal,
            next,
            unpicked(modal, next, available),
            min,
            &mut pays,
        )? {
            offered |= 1 << index;
        }
    }
    Ok(offered)
}

fn unpicked(modal: &Modal, picks: ModePicks, legal: u8) -> u8 {
    if modal.repeat {
        legal
    } else {
        picks
            .iter()
            .fold(legal, |mask, pick| mask & !(1 << pick.get()))
    }
}

pub(super) fn can_finish(
    modal: &Modal,
    picks: ModePicks,
    mut legal: u8,
    min: u8,
    pays: &mut impl FnMut(ModePicks) -> Result<bool, Full>,
) -> Result<bool, Full> {
    if picks.len() >= min {
        return pays(picks);
    }
    while legal != 0 {
        let index = u8::try_from(legal.trailing_zeros()).expect("the index of a bit in a byte");
        let next = legal & !(1 << index);
        let remaining = if modal.repeat { legal } else { next };
        if can_finish(modal, picks.with(ModeIx::new(index)), remaining, min, pays)? {
            return Ok(true);
        }
        legal = next;
    }
    Ok(false)
}

/// Checks the additional costs of the modes offered on the stack. A free cast replaces
/// only the printed mana cost (see CR 118.9d): "any additional costs, cost increases,
/// and cost reductions that affect that spell are applied to that alternative cost."
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face of the spell being cast"
)]
fn payable_on_stack<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
    entry: &StackEntry<L>,
    modal: &Modal,
    picks: ModePicks,
    legal: u8,
    min: u8,
) -> Result<u8, Full> {
    use vellum_kernel::UnsignedNumber as _;
    let StackItem::Spell {
        object,
        card,
        face,
        costs,
        ..
    } = entry.item
    else {
        unreachable!("a modal spell");
    };
    let face = t.def(card).face(face);
    let payability = Payability::of(s, t, entry);
    let x = entry.x.to_u64();
    let base = base_spell_cost(face, costs, x, s.cost_increase(object), c.free());
    payable_modes(modal, picks, legal, min, |picks| {
        let cost = add_mode_costs(base, modal, picks);
        let cost =
            crate::continuous::rule_change::spell_cost(s, t, c.player, object.slot, face, x, cost)?;
        payability.covers(s, t, c, entry, fit_cost::<L>(cost)?)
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
    let done = picks.len() >= min_choose && picks.len() < max_choose;
    // A spree spell offers "Done" first once it has a mode, so a policy that takes the first
    // answer pays for one mode only.
    if done && modal.spree {
        list.push(Opt::Pass)?;
    }
    let legal = legal_modes(
        s,
        t,
        modal,
        c.player,
        itself,
        vellum_kernel::UnsignedNumber::to_u8_saturating(entry.x),
    );
    let costed = t.can(Capability::CostedModes) && modal.has_mode_costs();
    let legal = if costed {
        payable_on_stack(s, t, c, entry, modal, picks, legal, min_choose)?
    } else {
        unpicked(modal, picks, legal)
    };
    for (index, _) in (0u8..).zip(modal.modes) {
        if legal & (1 << index) != 0 {
            list.push(Opt::Number(L::Count::from(index)))?;
        }
    }
    if done && !modal.spree {
        list.push(Opt::Pass)?;
    }
    let prompt = Prompt::new(Purpose::Modes)
        .part(if costed { Part::CostedMode } else { Part::Pick })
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
    c: &Casting<L>,
    picks: ModePicks,
    option: Option<Opt<L>>,
    x: bool,
) -> Result<CastStep<L>, Full> {
    match option {
        Some(Opt::Pass) => finish(s, picks, x),
        Some(Opt::Number(n)) => pick(
            s,
            t,
            c,
            picks,
            ModeIx::new(vellum_kernel::UnsignedNumber::to_u8_saturating(n)),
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
    c: &Casting<L>,
    picks: ModePicks,
    mode: ModeIx,
    x: bool,
) -> Result<CastStep<L>, Full> {
    let entry = top(s);
    let modal = definition(t, entry).expect("a modal spell");
    let itself = Itself::top(entry);
    let (min_choose, max_choose) = mode_bounds(s, t, modal, c.player, itself);
    let picks = picks.with(mode);
    if picks.len() < min_choose {
        return Ok(CastStep::Modes(picks));
    }
    if picks.len() < max_choose {
        let legal = legal_modes(
            s,
            t,
            modal,
            c.player,
            itself,
            vellum_kernel::UnsignedNumber::to_u8_saturating(entry.x),
        );
        let available = if t.can(Capability::CostedModes) && modal.has_mode_costs() {
            payable_on_stack(s, t, c, entry, modal, picks, legal, min_choose)?
        } else {
            unpicked(modal, picks, legal)
        };
        if available != 0 {
            return Ok(CastStep::Modes(picks));
        }
    }
    finish(s, picks, x)
}

/// Chooses every mode of the spell being cast, whose entwine cost was chosen, without asking
/// ([CR 702.42a]): "'Entwine [cost]' means 'You may choose all modes of this spell instead of
/// just the number specified. If you do, you pay an additional [cost].'" The modes are kept in
/// printed order ([`ModePicks::with`]), so the spell follows them as [CR 702.42b] says: "If the
/// entwine cost was paid, follow the text of each of the modes in the order written on the
/// card when the spell resolves."
///
/// [CR 702.42a]: https://yawgatog.com/resources/magic-rules/#R70242a
/// [CR 702.42b]: https://yawgatog.com/resources/magic-rules/#R70242b
#[cold]
#[inline(never)]
pub(super) fn choose_all<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    x: bool,
) -> Result<CastStep<L>, Full> {
    let modal = definition(t, top(s)).expect("a modal spell");
    let picks = (0..every_mode(modal)).fold(ModePicks::default(), |picks, index| {
        picks.with(ModeIx::new(index))
    });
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

/// The legal targets across all chosen modes (see CR 608.2b).
#[cold]
#[inline(never)]
pub(crate) fn legal_targets<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    entry: &StackEntry<L>,
    modal: &vellum_card::Modal,
) -> TargetPlaces<L> {
    let spell = entry.spell().expect("a modal spell");
    let picks = s.spell_modes(spell.slot);
    let mut legal = TargetPlaces::default();
    for (place, target) in placed(entry.targets.as_slice()) {
        let still = match modal.target(picks, target.spec()) {
            Some((mode, spec)) => {
                super::still_legal_for_spec(s, t, entry, &mode.targets[spec.index()], target)
            }
            // A target of a card spliced onto the spell (see CR 702.47d).
            None => super::splice::still_legal(s, t, entry, target),
        };
        if still {
            legal.insert(place);
        }
    }
    legal
}

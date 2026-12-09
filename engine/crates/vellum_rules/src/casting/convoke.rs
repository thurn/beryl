//! Convoke ([CR 702.51a]) and improvise ([CR 702.126a]): tapping creatures or artifacts as a
//! spell is cast, each rather than pay one mana of its total cost. The parts of a spell's cost
//! that these keywords add, which a face has, and whether it can be paid; `parts` pays them.
//!
//! Implements: CR 702.51a, CR 702.51b, CR 702.126a, CR 702.126b
//!
//! [CR 702.51a]: https://yawgatog.com/resources/magic-rules/#R70251a
//! [CR 702.126a]: https://yawgatog.com/resources/magic-rules/#R702126a
//!
//! [CR 702.51b](https://yawgatog.com/resources/magic-rules/#R70251b): "The convoke ability
//! isn't an additional or alternative cost and applies only after the total cost of the
//! spell with convoke is determined." [CR 702.126b] says the same of improvise. So the
//! objects are chosen once the total cost is locked in, X included, as delve's cards are.
//!
//! [CR 702.126b]: https://yawgatog.com/resources/magic-rules/#R702126b

use crate::bitboard::Bitboard;
use crate::card::{
    Chosen, CostAction, CostPart, Face, FaceIx, Hybrid, Keywords, ManaColor, ManaCost, Measure,
    Types,
};
use crate::decision::{Candidates, OPTIONS, Opt};
use crate::engine::collapse;
use crate::filter::Filter;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue};
use crate::mana::{self, FreeSubstitutes, Funds};
use crate::replacement::event::{self, Sink};
use crate::state::{Casting, Memo, StackEntry, StackItem, State, Zone};
use crate::table::{Capability, GameTable};
use vellum_card::mana::{HybridCounts as _, SymbolCount};
use vellum_kernel::layout::PaymentCost;
use vellum_kernel::memos::Link;

/// What convoke has its spell's caster do rather than pay mana ([CR 702.51a]): "For each
/// colored mana in this spell's total cost, you may tap an untapped creature of that color
/// you control rather than pay that mana. For each generic mana in this spell's total cost,
/// you may tap an untapped creature you control rather than pay that mana." A part of no cost
/// printed on a card, which the casting steps name by [`CONVOKE_PART`].
///
/// [CR 702.51a]: https://yawgatog.com/resources/magic-rules/#R70251a
pub(super) static CONVOKE: CostPart = CostPart::Chosen(
    CostAction::Tap,
    Chosen {
        zone: Zone::Battlefield,
        filter: Filter::Types(Types::CREATURE),
        other: false,
        measure: Measure::ForMana,
    },
);

/// The index the casting steps give [`CONVOKE`] among a spell's parts, past any it prints and
/// beside delve's.
pub(super) const CONVOKE_PART: u8 = u8::MAX - 1;

/// What improvise has its spell's caster do rather than pay generic mana ([CR 702.126a]):
/// "For each generic mana in this spell's total cost, you may tap an untapped artifact you
/// control rather than pay that mana." Named by [`IMPROVISE_PART`].
///
/// [CR 702.126a]: https://yawgatog.com/resources/magic-rules/#R702126a
pub(super) static IMPROVISE: CostPart = CostPart::Chosen(
    CostAction::Tap,
    Chosen {
        zone: Zone::Battlefield,
        filter: Filter::Types(Types::ARTIFACT),
        other: false,
        measure: Measure::ForGeneric(u8::MAX),
    },
);

/// The index the casting steps give [`IMPROVISE`] among a spell's parts.
pub(super) const IMPROVISE_PART: u8 = u8::MAX - 2;

/// The part, by its index, that convoke or improvise adds to the cost of a spell of `face`,
/// if it has one of them. Each functions only while its spell is on the stack
/// ([CR 702.51a], [CR 702.126a]), where an effect that grants or removes abilities reaches no
/// spell this engine plays, so the face's keywords answer. The table allows delve ahead
/// of convoke, and rejects improvise combined with either one.
///
/// [CR 702.51a]: https://yawgatog.com/resources/magic-rules/#R70251a
/// [CR 702.126a]: https://yawgatog.com/resources/magic-rules/#R702126a
pub(super) fn part_of(face: &Face) -> Option<u8> {
    if face.keywords.contains(Keywords::CONVOKE) {
        Some(CONVOKE_PART)
    } else if face.keywords.contains(Keywords::IMPROVISE) {
        Some(IMPROVISE_PART)
    } else {
        None
    }
}

/// The part at `index`, [`CONVOKE_PART`] or [`IMPROVISE_PART`].
pub(super) fn part(index: u8) -> Option<&'static CostPart> {
    match index {
        CONVOKE_PART => Some(&CONVOKE),
        IMPROVISE_PART => Some(&IMPROVISE),
        _ => None,
    }
}

/// The untapped creatures or artifacts `player` controls that the part at `index` may tap.
/// A creature that came under its controller's control this turn may be tapped: it is tapped
/// by the spell's cost, not by an ability of its own with {T} (see CR 302.6).
fn objects<L: Layout>(s: &State<L>, player: Seat, index: u8) -> Bitboard<L::Slot> {
    let types = if index == CONVOKE_PART {
        Types::CREATURE
    } else {
        Types::ARTIFACT
    };
    s.permanents_with_derived()
        .filter(|&(slot, d)| {
            d.controller == player && d.types.intersects(types) && !s.object(slot).is_tapped()
        })
        .map(|(slot, _)| slot)
        .collect()
}

/// The kinds of mana the object in `slot` pays when the part at `index` taps it, a bit per
/// [`crate::card::ManaColor`]: for convoke, the creature's colors as the layers give them
/// (none for a colorless creature, which pays generic mana only); for improvise, none.
pub(super) fn kinds<L: Layout>(s: &State<L>, index: u8, slot: L::Slot) -> u8 {
    if index == CONVOKE_PART {
        s.derived(slot).colors.0
    } else {
        0
    }
}

/// Whether `player` can pay `cost` for casting the card in `slot` as its face `face`, a spell
/// with convoke or improvise whose part is at `index`, tapping the objects that part may tap
/// for some of it and paying the rest with mana ([`Funds::pays_with_objects`]).
#[allow(clippy::too_many_arguments)]
pub(super) fn convoke_pays<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    funds: &Funds<L>,
    player: Seat,
    slot: L::Slot,
    face: FaceIx,
    index: u8,
    cost: PaymentCost<L>,
) -> bool {
    let objects = objects(s, player, index);
    let kinds = |o| kinds(s, index, o);
    if let Some(supply) = funds.with_free_substitutes(t, objects, kinds) {
        return supply.pays(cost);
    }
    let paying = mana::Paying::casting(s, t, slot, face);
    funds.pays_with_objects(s, t, cost, Bitboard::EMPTY, paying, objects, kinds)
}

/// Whether these creatures or artifacts can pay the rest without mana.
pub(super) fn objects_pay<L: Layout>(
    s: &State<L>,
    player: Seat,
    part: u8,
    cost: PaymentCost<L>,
) -> bool {
    let able = objects(s, player, part);
    FreeSubstitutes::objects_only(s, able, |slot| kinds(s, part, slot)).pays(cost)
}

/// Whether the spell being cast can pay `cost` with its object-payment keywords, using
/// mana for any remainder its abilities allow.
#[allow(clippy::disallowed_methods, reason = "the face being cast")]
pub(super) fn entry_pays<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
    cost: PaymentCost<L>,
) -> Result<bool, Full> {
    let entry = super::steps::top(s);
    let StackItem::Spell { card, face, .. } = entry.item else {
        return Ok(false);
    };
    let face_ref = t.def(card).face(face);
    if super::delve::delves(face_ref) || super::parts::forbids_mana(t, entry) {
        return super::delve::entry_pays(s, t, c, entry, face_ref, cost);
    }
    let Some(index) = part_of(face_ref) else {
        return Ok(false);
    };
    let slot = entry.object().expect("a spell's card").slot;
    let funds = Funds::of(s, t, c.player)?;
    Ok(convoke_pays(
        s, t, &funds, c.player, slot, face, index, cost,
    ))
}

/// For each artifact already offered for improvise, also offer a mana ability whose
/// activation leaves the spell payable. This choice precedes the first improvised tap (see
/// [CR 601.2g](https://yawgatog.com/resources/magic-rules/#R6012g): "Mana abilities must be
/// activated before costs are paid.").
#[cold]
#[inline(never)]
pub(super) fn improvise_mana<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    cast: &Casting<L>,
    remaining: PaymentCost<L>,
    tappers: &L::Queue<Opt<L>, OPTIONS>,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let tappers: Bitboard<L::Slot> = tappers
        .iter()
        .filter_map(|&option| {
            let Opt::Object(slot) = option else {
                return None;
            };
            Some(slot)
        })
        .collect();
    let mut activations: L::Queue<Opt<L>, OPTIONS> = Default::default();
    mana::waterbend_mana_options(s, t, cast.player, &mut activations);
    for &option in activations.iter() {
        let Opt::Mana { slot, color } = option else {
            continue;
        };
        if !tappers.contains(slot) {
            continue;
        }
        let after = super::outlets::simulate(s, t, |after, sink| {
            let source = after.permanent_at(slot).expect("an offered mana source");
            mana::activate(after, t, sink, source, color)
        })?;
        if entry_pays(&after, t, cast, remaining)? {
            out.push(option)?;
        }
    }
    Ok(())
}

/// Whether `chosen` is improvise's, which taps for generic mana as a waterbend cost does but is
/// asked with its own prompt.
pub(super) fn improvises(action: CostAction, chosen: &Chosen) -> bool {
    CostPart::Chosen(action, *chosen) == IMPROVISE
}

/// How much of `cost`, what is left to pay, the part at `index` may pay with objects: its
/// generic mana, and for convoke its colored symbols too. Never a colorless symbol ({C}).
pub(super) fn payable_count(
    index: u8,
    cost: ManaCost<impl vellum_kernel::UnsignedNumber, impl SymbolCount>,
) -> u8 {
    let generic = cost.generic.to_u64();
    let colored = if index == CONVOKE_PART {
        cost.symbols[..5]
            .iter()
            .map(|&n| Into::<u64>::into(n))
            .sum::<u64>()
            + cost.hybrid.total()
    } else {
        0
    };
    // This is the number of choices the current step can hold.
    u8::try_from(generic.saturating_add(colored)).unwrap_or(u8::MAX)
}

/// The colors `cost` still has a symbol of, a bit per [`ManaColor`] from white to green.
fn colors_left<N>(cost: &ManaCost<N, impl SymbolCount>) -> u8 {
    (0..5)
        .filter(|&c| Into::<u64>::into(cost.symbols[c]) != 0)
        .fold(0, |m, c| m | (1 << c))
}

/// The answers while creatures pay for a spell with convoke, `cost` being what is left to pay
/// ([CR 702.51a]): "For each colored mana in this spell's total cost, you may tap an untapped
/// creature of that color you control rather than pay that mana. For each generic mana ...,
/// you may tap an untapped creature you control rather than pay that mana."
///
/// A creature is offered while it can pay part of what is left and the rest stays payable
/// ([`Funds::pays_with_objects`]). It pays a symbol of its color when exactly one of its
/// colors has a symbol left, and generic mana when none has, as [`Opt::Object`]. When two or
/// more of its colors have a symbol left it is offered once for each, as [`Opt::Mana`] of
/// that color. Paying a colored symbol first never loses a payment: any mana that would have
/// paid it can pay the generic mana instead. The end ([`Opt::Done`]) is offered once mana can
/// pay the rest. Interchangeable creatures are one answer (§7.2). Empty when there is no
/// choice to make.
///
/// [CR 702.51a]: https://yawgatog.com/resources/magic-rules/#R70251a
pub(super) fn options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    c: &Casting<L>,
    entry: &StackEntry<L>,
    cost: PaymentCost<L>,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    let mut out: L::Queue<Opt<L>, OPTIONS> = Default::default();
    let able = objects(s, c.player, CONVOKE_PART);
    let no_mana = super::parts::forbids_mana(t, entry);
    let funds = if no_mana {
        None
    } else {
        Some(Funds::of(s, t, c.player)?)
    };
    let paying = mana::Paying::entry(s, t, entry);
    let kinds = |o: L::Slot| kinds(s, CONVOKE_PART, o);
    let supply = match &funds {
        Some(funds) => funds.with_free_substitutes(t, able, kinds),
        None => Some(FreeSubstitutes::objects_only(s, able, kinds)),
    };
    let left = colors_left(&cost);
    let rest_pays = |slot: L::Slot, fewer: PaymentCost<L>| {
        if let Some(supply) = &supply {
            supply.pays_after_tapping(fewer, kinds(slot))
        } else {
            funds.as_ref().expect("mana is allowed").pays_with_objects(
                s,
                t,
                fewer,
                Bitboard::single(slot),
                paying,
                able,
                kinds,
            )
        }
    };
    let mut picks: L::Queue<Opt<L>, OPTIONS> = Default::default();
    Candidates::<L>::extend_options(&mut picks, collapse(s, able), |picks, slot| {
        if cost.hybrid.has_pairs() {
            return hybrid_picks::<L>(picks, slot, kinds(slot), cost, &rest_pays);
        }
        let colors = kinds(slot) & left;
        if colors.count_ones() < 2 {
            let mut fewer = cost;
            if colors == 0 {
                if fewer.generic == L::Mana::default() {
                    return Ok(());
                }
                fewer.generic -= L::Mana::from(1);
            } else {
                fewer.symbols[usize::try_from(colors.trailing_zeros()).expect("a color")] -=
                    L::Mana::from(1);
            }
            if rest_pays(slot, fewer) {
                picks.push(Opt::Object(slot))?;
            }
            return Ok(());
        }
        for color in (0..5).filter(|&k| colors & (1 << k) != 0) {
            let mut fewer = cost;
            fewer.symbols[color] -= L::Mana::from(1);
            if rest_pays(slot, fewer) {
                picks.push(Opt::Mana {
                    slot,
                    color: ManaColor::ALL[color],
                })?;
            }
        }
        Ok(())
    })?;
    if picks.is_empty() {
        return Ok(out);
    }
    if !no_mana && mana::payable(s, t, c.player, cost, Bitboard::EMPTY, paying)? {
        out.push(Opt::Done)?;
    }
    for &o in picks.iter() {
        out.push(o)?;
    }
    Ok(out)
}

/// The colored and hybrid symbols this creature can pay for (see CR 107.4e).
fn matching_symbols<N>(
    cost: &ManaCost<N, impl SymbolCount>,
    colors: u8,
) -> impl Iterator<Item = Symbol> {
    (0..5)
        .filter(move |&c| Into::<u64>::into(cost.symbols[c]) != 0 && colors & (1 << c) != 0)
        .map(Symbol::Color)
        .chain(
            cost.hybrid
                .pairs()
                .filter(move |&(pair, _)| pair & colors != 0)
                .map(|(pair, _)| Symbol::Hybrid(pair)),
        )
}

#[derive(Clone, Copy)]
pub(super) enum Symbol {
    Color(usize),
    Hybrid(u8),
}

fn hybrid_picks<L: Layout>(
    picks: &mut L::Queue<Opt<L>, OPTIONS>,
    slot: L::Slot,
    colors: u8,
    cost: PaymentCost<L>,
    rest_pays: impl Fn(L::Slot, PaymentCost<L>) -> bool,
) -> Result<(), Full> {
    let mut symbols = matching_symbols(&cost, colors).peekable();
    let Some(first) = symbols.next() else {
        let mut fewer = cost;
        if fewer.generic != L::Mana::default() {
            fewer.generic -= L::Mana::from(1);
            if rest_pays(slot, fewer) {
                picks.push(Opt::Object(slot))?;
            }
        }
        return Ok(());
    };
    let multiple = symbols.peek().is_some();
    for symbol in std::iter::once(first).chain(symbols) {
        let mut fewer = cost;
        let opt = match symbol {
            Symbol::Color(color) => {
                fewer.symbols[color] -= L::Mana::from(1);
                Opt::Mana {
                    slot,
                    color: ManaColor::ALL[color],
                }
            }
            Symbol::Hybrid(pair) => {
                fewer.hybrid = fewer.hybrid.without_one(pair);
                Opt::ConvokeHybrid { slot, pair }
            }
        };
        if rest_pays(slot, fewer) {
            picks.push(if multiple { opt } else { Opt::Object(slot) })?;
        }
    }
    Ok(())
}

/// Taps the creature in `slot` and records the chosen colored or hybrid symbol it paid.
/// If there was no separate symbol choice, it pays its one matching symbol or one generic
/// mana ([`options`] says why).
pub(super) fn pay_with<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    c: &mut Casting<L>,
    slot: L::Slot,
    symbol: Option<Symbol>,
) -> Result<(), Full> {
    let entry = super::steps::top(s);
    let spell = entry.spell();
    let cost = super::costs::total_cost(s, t, entry, c)?;
    let symbol = symbol.or_else(|| matching_symbols(&cost, kinds(s, CONVOKE_PART, slot)).next());
    match symbol {
        Some(Symbol::Color(color)) => c.pay_color(color)?,
        Some(Symbol::Hybrid(pair)) => {
            let pair = Hybrid::pair(pair).expect("an offered hybrid pair");
            c.paid_hybrid = c
                .paid_hybrid
                .with_count(pair, c.paid_hybrid.count(pair) + 1);
        }
        None => c.substituted += 1,
    }
    let slot = crate::zones::tokens::stack::split_one(s, slot)?;
    if let Some(permanent) = s.permanent_at(slot) {
        event::set_tapped(s, t, sink, permanent, true)?;
        if t.can(Capability::ReadsConvokers)
            && s.permanent_at(slot).is_some()
            && let Some(spell) = spell
        {
            s.remember(slot, Memo::Convoked(Link::to(spell)))?;
        }
    }
    Ok(())
}

/// Whether `player` can pay `cost` for casting the card in `slot`, in their hand, as its face
/// `face`, tapping objects for its convoke or improvise ([`convoke_pays`]): `None` for a face
/// with neither. The payment reference checks this against every set of objects it could tap.
#[allow(
    clippy::disallowed_methods,
    reason = "the face a reference cast pays for"
)]
pub fn card_pays<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    face: FaceIx,
    cost: ManaCost,
) -> Result<Option<bool>, Full> {
    let Some(index) = part_of(s.card_def(t, slot).expect("a card").face(face)) else {
        return Ok(None);
    };
    let funds = Funds::of(s, t, player)?;
    Ok(Some(convoke_pays(
        s,
        t,
        &funds,
        player,
        slot,
        face,
        index,
        cost.map_generic(L::Mana::from)
            .try_map_symbols()
            .expect("printed symbols fit"),
    )))
}

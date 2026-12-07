//! Whether a player may begin to cast a spell (CR 601.3), and so which casts a priority
//! decision offers. `activation` does the same for activated abilities (CR 602.5), and
//! `refusal` says why a card the player clicked may not be cast.
//!
//! Implements: CR 305.9, CR 702.37a

use std::cell::{Cell, OnceCell};

use crate::bitboard::Bitboard;
use crate::card::{CastingOption, Castings, Face, FaceIx, Keywords, ManaCost, Types};
use crate::continuous::rule_change;
use crate::decision::{Candidates, OPTIONS, Opt, Refusal};
use crate::engine::collapse;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue, Small};
use crate::mana::{self, Funds};
use crate::state::{RuleKind, State, Zone};
use crate::table::{Capability, GameTable};

use super::convoke;
use super::costs::{From, base_spell_cost, miracle_sets, option_sets, x_range_start};
use super::delve;
use super::mana_payment;
use super::parts;
use super::targets::{Itself, targetable};
use super::timing::{instant_speed, sorcery_timing};

mod activation;
mod copies;
mod others;
mod preparation;
mod refusal;
pub(super) mod special;
mod ways;

use activation::activation_options;
pub use activation::pointless;
pub(super) use activation::spent_by_cost;
use refusal::keep_furthest;
pub(crate) use refusal::refusal;
pub use ways::castable_from_graveyard;
use ways::{Ways, cast_sources};

// Only a face with one of these keywords can pay with objects, even when another card
// in the same game enables the capability.
const OBJECT_PAYMENT_KEYWORDS: Keywords = Keywords::DELVE
    .union(Keywords::CONVOKE)
    .union(Keywords::IMPROVISE);

/// What every check of one player's options reads, found once for all of them: the mana they
/// could pay with and whether an opponent limits them to sorcery speed, each found at the first
/// check that needs it.
///
/// `TARGETS` is whether a spell or ability needs a legal target to be offered. It is false only
/// for [`payable_responses`]. It is a const parameter rather than a field so that the checks
/// behind every priority decision are compiled separately from the search's copy: with a
/// second caller, the compiler stopped inlining [`activation_options`] into the decision
/// builder that rollouts run, which cost the rollout benchmark about 0.3%.
pub(super) struct Situation<L: Layout = Small, const TARGETS: bool = true> {
    player: Seat,
    /// None once found if more classes of sources than [`Funds`] holds: a stall for whatever
    /// needed them.
    funds: OnceCell<Option<Funds<L>>>,
    rich_sources: mana::CastingSources<L>,
    restricted: OnceCell<Option<L::Queue<mana::Restricted<L>, { mana::RESTRICTED }>>>,
    spell_costs: OnceCell<rule_change::SpellCosts<L>>,
    full: Cell<bool>,
}

impl<L: Layout, const TARGETS: bool> Situation<L, TARGETS> {
    pub(super) fn of(player: Seat) -> Self {
        Situation {
            player,
            funds: OnceCell::new(),
            rich_sources: OnceCell::new(),
            restricted: OnceCell::new(),
            spell_costs: OnceCell::new(),
            full: Cell::new(false),
        }
    }

    fn funds(&self, s: &State<L>, t: &GameTable) -> Option<&Funds<L>> {
        let funds = self
            .funds
            .get_or_init(|| Funds::of(s, t, self.player).ok())
            .as_ref();
        if funds.is_none() {
            self.full.set(true);
        }
        funds
    }

    fn restricted(&self, s: &State<L>, t: &GameTable) -> Option<&[mana::Restricted<L>]> {
        self.restricted
            .get_or_init(|| mana::restricted_sources(s, t, self.player).ok())
            .as_ref()
            .map(Queue::as_slice)
    }

    #[inline]
    fn apply_spell_cost(
        &self,
        s: &State<L>,
        t: &GameTable,
        spell: (L::Slot, FaceIx),
        face: &Face,
        x: u64,
        cost: ManaCost<u64>,
    ) -> Result<ManaCost<u64>, Full> {
        if t.rules_of(RuleKind::SpellCost).is_empty() {
            return Ok(cost);
        }
        self.apply_active_spell_costs(s, t, spell, face, x, cost)
    }

    #[cold]
    #[inline(never)]
    fn apply_active_spell_costs(
        &self,
        s: &State<L>,
        t: &GameTable,
        spell: (L::Slot, FaceIx),
        face: &Face,
        x: u64,
        cost: ManaCost<u64>,
    ) -> Result<ManaCost<u64>, Full> {
        self.spell_costs
            .get_or_init(|| rule_change::SpellCosts::of(s, t, self.player))
            .apply(s, t, self.player, spell, face, x, cost)
    }

    /// `Full` if a check needed more classes of sources than [`Funds`] holds, so that its answer was
    /// not found: the options listed stand only if this is `Ok`.
    pub(super) fn complete(&self) -> Result<(), Full> {
        if self.full.get() {
            Err(Full::here())
        } else {
            Ok(())
        }
    }
}

/// Whether a face may be cast now, as far as its card types and the timing rules say: what
/// [`refused`] checks first, which depends only on the face, so on the card.
#[inline]
fn in_time<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    face: &Face,
    from: From,
) -> bool {
    // CR 305.9: "If an object is both a land and another card type, it can be played only as
    // a land. It can't be cast as a spell." see CR 712.8c: "Only the face that will be face up
    // on the stack is evaluated to determine if it can be cast."
    if face.types.intersects(Types::LAND) {
        return false;
    }
    match from {
        // Sorcery timing first: it is three compares, lets any spell be cast, and is how
        // most spells are, so the rule changes are read only outside it.
        From::Priority | From::PriorityFree => {
            sorcery_timing(s, now.player)
                || (instant_speed(s, t, face, now.player)
                    && !rule_change::cast_only_as_sorcery(s, t, now.player, face))
        }
        // During a resolution the stack is never empty, so a sorcery-speed limit forbids it.
        From::Resolution { .. } => !rule_change::cast_only_as_sorcery(s, t, now.player, face),
    }
}

/// Whether `cost` can be paid with restricted mana, objects (see CR 702.66a, see CR 702.51a),
/// or mana from abilities the ordinary source classes cannot express.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn pays_otherwise<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    funds: &Funds<L>,
    cost: ManaCost<L::Mana>,
    player: Seat,
    slot: L::Slot,
    face: FaceIx,
    face_ref: &Face,
    costs: Castings,
) -> bool {
    if t.can(Capability::RemembersMana)
        && t.restrictions()
            .iter()
            .any(|r| rule_change::accepts(r.cast, face_ref, 0))
    {
        let Some(restricted) = now.restricted(s, t) else {
            return true;
        };
        let has_pool = !s.player(now.player).remembered_mana().is_empty();
        if has_pool
            || restricted
                .iter()
                .any(|r| rule_change::accepts(t.restriction(r.restriction).cast, face_ref, 0))
        {
            let paying = mana::Paying::casting(s, t, slot, face);
            if paying.reads_restrictions(t)
                && funds.pays_restricted_with(s, t, cost, Bitboard::EMPTY, paying, restricted)
            {
                return true;
            }
        }
    }
    if t.can(Capability::PaysWithObjects)
        && ((delve::delves(face_ref)
            && delve::delve_pays(s, t, funds, player, slot, face, costs, cost))
            || convoke::part_of(face_ref).is_some_and(|index| {
                convoke::convoke_pays(s, t, funds, player, slot, face, index, cost)
            }))
    {
        return true;
    }
    t.can_either(Capability::PricedMana, Capability::ManaChanges)
        && funds.pays_casting(s, t, cost, slot, face, &now.rich_sources)
}

/// Out of line: checks the non-plain payment paths (rich/remembered/priced/changed mana,
/// object-paying keywords, and Phyrexian life) only in a game with one of those capabilities.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn pays_fallback<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    funds: &Funds<L>,
    cost: ManaCost<L::Mana>,
    player: Seat,
    slot: L::Slot,
    face_index: FaceIx,
    face: &Face,
    costs: Castings,
    increase: u8,
    free: bool,
    x: u64,
) -> bool {
    ((t.can_either(Capability::RemembersMana, Capability::PricedMana)
        | t.can(Capability::ManaChanges)
        || (t.can(Capability::PaysWithObjects)
            && face.keywords.intersects(OBJECT_PAYMENT_KEYWORDS)))
        && pays_otherwise(
            s, t, now, funds, cost, player, slot, face_index, face, costs,
        ))
        || (t.can(Capability::Phyrexian)
            && phyrexian_cast_symbols(
                s,
                t,
                now,
                slot,
                face_index,
                costs,
                increase,
                free,
                Some(x),
                1,
            )
            .is_some())
}

/// In a game whose cards have a mana ability that works in a hand (`mana::hand`), whether the
/// player can pay `cost` to cast the card in `slot` as `face` without that card's own mana: the
/// card is on the stack before its cost is paid (see [CR 601.2a]): "a player first moves that
/// card ... from where it is to the stack." The funds found once for the decision count it, so
/// a card among them is checked again without it.
///
/// [CR 601.2a]: https://yawgatog.com/resources/magic-rules/#R6012a
#[cold]
#[inline(never)]
fn pays_without_itself<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    funds: &Funds<L>,
    cost: ManaCost<L::Mana>,
    slot: L::Slot,
    face: FaceIx,
) -> bool {
    !funds.has_source(slot)
        || funds.pays_for(
            s,
            t,
            cost,
            Bitboard::single(slot),
            mana::Paying::casting(s, t, slot, face),
        )
}

/// The least number of Phyrexian symbols (at least `start`) `now.player` must pay with 2 life
/// each to cast `slot`'s `face_index` with `costs`, the given X (or its minimum) and
/// `increase` more generic mana. Each life payment removes those Phyrexian symbols before
/// cost changes apply (see CR 107.4f).
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face being cast, as `refused` does (see CR 709.3b)"
)]
fn phyrexian_cast_symbols<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    face_index: FaceIx,
    costs: Castings,
    increase: u8,
    free: bool,
    x: Option<u64>,
    start: u8,
) -> Option<u8> {
    let player = now.player;
    let face = s.copiable(slot).turned(t, face_index).face(t);
    let x = x.unwrap_or_else(|| u64::from(x_range_start(face, costs, free).unwrap_or(0)));
    let base = base_spell_cost(face, costs, x, increase.into(), free);
    let max = base.phyrexian();
    if max == 0 {
        return (start == 0).then_some(0);
    }
    let funds = now.funds(s, t)?;
    (start..=mana::life_symbols(s, t, player, max)).find(|&life| {
        let paid = now.apply_spell_cost(s, t, (slot, face_index), face, x, base.paying_life(life));
        paid.and_then(super::costs::fit_cost::<L>)
            .is_ok_and(|cost| {
                funds.pays(s, t, cost, Bitboard::EMPTY)
                    || pays_otherwise(
                        s, t, now, funds, cost, player, slot, face_index, face, costs,
                    )
            })
    })
}

/// Why `player` may not cast the card in `slot` with this face and these casting options:
/// the first check it fails, or none if they may. A timing refusal names no permanent here
/// ([`refusal`] does).
///
/// [CR 601.3](https://yawgatog.com/resources/magic-rules/#R6013): "A player can begin to cast
/// a spell only if a rule or effect allows that player to cast it and no rule or effect
/// prohibits that player from casting it."
/// See [CR 716.3a]: "When casting an adventurer card as an Adventure, only the alternative
/// characteristics are evaluated to see if it can be cast."
///
/// [CR 716.3a]: https://yawgatog.com/resources/magic-rules/#R7163a
#[expect(
    clippy::inline_always,
    reason = "with the escape casts a second caller, the compiler called it out of line from \
              the priority decision's casts, which cost the rollout benchmark 0.25%"
)]
#[inline(always)]
#[allow(clippy::too_many_arguments)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face being cast (see CR 709.3b)"
)]
fn refused<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    face_index: FaceIx,
    costs: Castings,
    from: From,
    increase: u8,
) -> Option<Refusal<L>> {
    let player = now.player;
    let spell = s.copiable(slot).turned(t, face_index);
    let face = spell.face(t);
    // A rule change that prohibits the cast (CR 601.3 above) is told as a timing refusal.
    if !in_time(s, t, now, face, from) || rule_change::prohibits_cast(s, t, player, spell, face) {
        return Some(Refusal::Timing { by: None });
    }
    let free = from.free();
    // The checks are pure, so their order changes nothing but their cost: the mana, found
    // once for the decision, first, and the targets, which read the battlefield, last.
    // [CR 118.3](https://yawgatog.com/resources/magic-rules/#R1183): "A player can't pay a
    // cost without having the necessary resources to pay it fully."
    let least = x_range_start(face, costs, free);
    let cost_refusal = |x| {
        let cost = now.apply_spell_cost(
            s,
            t,
            (slot, face_index),
            face,
            x,
            base_spell_cost(face, costs, x, increase.into(), free),
        );
        let Ok(cost) = cost.and_then(super::costs::fit_cost::<L>) else {
            now.full.set(true);
            return Some(Refusal::Mana);
        };
        let Some(funds) = now.funds(s, t) else {
            return Some(Refusal::Mana);
        };
        let pays = funds.pays(s, t, cost, Bitboard::EMPTY)
            || (t.can_any([
                Capability::RemembersMana,
                Capability::PricedMana,
                Capability::ManaChanges,
                Capability::PaysWithObjects,
                Capability::Phyrexian,
            ]) && pays_fallback(
                s, t, now, funds, cost, player, slot, face_index, face, costs, increase, free, x,
            ));
        if !pays
            || (t.can(Capability::HandMana)
                && !pays_without_itself(s, t, funds, cost, slot, face_index))
        {
            return Some(Refusal::Mana);
        }
        // CR 601.2h: the player pays the total cost, including any parts funded by earlier parts.
        let payable = if t.can(Capability::MovesPermanentToCast) {
            mana_payment::whole_cost_payable(s, t, player, slot, face_index, face, costs, cost)
        } else {
            parts::spell_payable(s, t, player, slot, face, costs)
        };
        match payable {
            Ok(true) => {}
            Ok(false) => return Some(Refusal::Cost),
            Err(_) => {
                now.full.set(true);
                return Some(Refusal::Cost);
            }
        }
        None
    };
    if let Some(refusal) = cost_refusal(u64::from(least.unwrap_or(0)))
        && !least.is_some_and(|least| {
            higher_x_is_payable(s, t, now, face, least, |x| cost_refusal(x).is_none())
        })
    {
        return Some(refusal);
    }
    (TARGETS
        && !targetable(
            s,
            t,
            face.spell_ability_with(costs),
            player,
            Itself {
                spell: Some(slot),
                on_stack: false,
            },
            0,
            None,
        ))
    .then_some(Refusal::Target)
}

/// At the minimum X, a mana-value discount may still be unavailable (see CR 202.3e).
/// Try larger values only through the last point where a rule can lower the total cost.
#[cold]
#[inline(never)]
fn higher_x_is_payable<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    face: &Face,
    least: u8,
    can_pay: impl Fn(u64) -> bool,
) -> bool {
    if t.rules_of(RuleKind::SpellCost).is_empty() {
        return false;
    }
    let last_drop = now
        .spell_costs
        .get_or_init(|| rule_change::SpellCosts::of(s, t, now.player))
        .last_x_cost_drop(t, face);
    last_drop.is_some_and(|last| {
        (u64::from(least) + 1..=last).any(|x| {
            if !can_pay(x) {
                return false;
            }
            if std::mem::size_of::<L::Count>() == 1 && x > u64::from(u8::MAX) {
                now.full.set(true);
            }
            true
        })
    })
}

/// Appends the spells `player` can cast now, by card, face and casting options.
#[allow(
    clippy::disallowed_methods,
    reason = "reads each face the card may be cast as"
)]
pub(super) fn cast_options<L: Layout, const TARGETS: bool, const SEARCH: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    cards: Bitboard<L::Slot>,
    from: From,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let player = now.player;
    // Cards no face of which may be cast now are left out before collapsing, which saves
    // comparing them: whether one may depends only on its card, which interchangeable cards
    // share, so the cards kept are the same.
    let special = !SEARCH && t.can_either(Capability::Morph, Capability::Split);
    let cards = cards.filter(|slot| {
        copies::castable_def(s, t, slot, from).is_some_and(|def| {
            def.face_ixs().any(|f| {
                let face = def.face(f);
                face.playable()
                    && (!SEARCH || face.permits_cast_while_searching())
                    && in_time(s, t, now, face, from)
            }) || (special && special::in_time(s, t, now, slot, def, from))
        })
    });
    // Only a game with a rule that lets spells be cast free looks for that way.
    let free_rule = t.can(Capability::AlternativeCostRule);
    // Each card cast during a search leaves its own place in the library.
    let cards = if SEARCH { cards } else { collapse(s, cards) };
    Candidates::<L>::extend_options(out, cards, |out, slot| {
        let Some(def) = copies::castable_def(s, t, slot, from) else {
            return Ok(());
        };
        let ways = Ways::of(s, t, player, slot, from);
        let from = ways.from(from);
        let in_own_hand = || {
            let object = s.object(slot);
            object.zone() == Zone::Hand && object.owner() == Some(player)
        };
        for f in def.face_ixs() {
            let face = def.face(f);
            if !face.playable() || SEARCH && !face.permits_cast_while_searching() {
                continue;
            }
            let (ways, from) = if ways.on_adventure && f == FaceIx::BACK {
                let back = ways.back(s, player, slot);
                (back, back.from(from))
            } else {
                (ways, from)
            };
            if ways.plain {
                for costs in
                    option_sets::<false>(face, ways.alternative, in_own_hand, |condition| {
                        crate::interpret::holds_for(s, t, slot, player, condition)
                    })
                {
                    if ways.permitted(s, t, player, face, costs)
                        && refused(s, t, now, slot, f, costs, from, ways.increase).is_none()
                    {
                        out.push(Opt::Cast {
                            slot,
                            face: f,
                            costs,
                        })?;
                    }
                }
            }
            if free_rule || ways.has_extra() {
                if free_rule && ways.may_be_free() {
                    free_options(s, t, now, slot, f, ways, from, &in_own_hand, out)?;
                }
                if ways.granted_escape || ways.printed_graveyard {
                    graveyard_options(s, t, now, slot, f, ways, out)?;
                }
                if ways.miracle {
                    miracle_options(s, t, now, slot, f, from, out)?;
                }
            }
        }
        if special {
            special::options(s, t, now, slot, def, ways, from, out)?;
        }
        Ok(())
    })
}

/// A card with morph may be cast face down. [CR 702.37a] says "Morph is a static ability
/// that functions in any zone from which you could play the card it’s on".
///
/// [CR 702.37a]: https://yawgatog.com/resources/magic-rules/#R70237a
fn has_morph(face: &Face) -> bool {
    face.casting
        .iter()
        .any(|o| matches!(o, CastingOption::Morph(_)))
}

/// Appends the casts of `face` with any printed or granted escape cost or printed flashback
/// cost and the allowed additional costs. Out of line: only a card that has one comes here.
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face being cast (see CR 709.3b)"
)]
fn graveyard_options<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    face: FaceIx,
    ways: Ways,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let def_face = s.copiable(slot).turned(t, face).face(t);
    for costs in ways.graveyard_sets(def_face) {
        if refused(s, t, now, slot, face, costs, From::Priority, 0).is_none() {
            out.push(Opt::Cast { slot, face, costs })?;
        }
    }
    Ok(())
}

/// Appends the casts of `face` without paying its mana cost that a rule change in force
/// allows ([`Castings::FREE`]), with any of the face's additional costs and none of its
/// alternative costs (see [CR 118.9a]): "Only one alternative cost can be applied to any one spell
/// as it's being cast." A cost increase is still paid, and X is 0 (see CR 107.3b). Out of
/// line: only a game with such a rule in force comes here.
///
/// [CR 118.9a]: https://yawgatog.com/resources/magic-rules/#R1189a
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face being cast (see CR 709.3b)"
)]
fn free_options<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    face: FaceIx,
    ways: Ways,
    from: From,
    in_own_hand: &dyn Fn() -> bool,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let def_face = s.copiable(slot).turned(t, face).face(t);
    if !ways::free_by_rule(s, t, now.player, slot, def_face) {
        return Ok(());
    }
    let from = from.without_paying();
    for costs in option_sets::<false>(def_face, true, in_own_hand, |_| false) {
        if ways.permitted(s, t, now.player, def_face, costs)
            && refused(s, t, now, slot, face, costs, from, ways.increase).is_none()
        {
            out.push(Opt::Cast {
                slot,
                face,
                costs: costs.with_free(),
            })?;
        }
    }
    Ok(())
}

/// Appends the casts of `face` for its miracle cost, with any of the face's additional costs,
/// that miracle's triggered ability offers ([`miracle_sets`]). Out of line: only that
/// ability's resolution comes here.
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face being cast (see CR 709.3b)"
)]
fn miracle_options<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    face: FaceIx,
    from: From,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let def_face = s.copiable(slot).turned(t, face).face(t);
    for costs in miracle_sets(def_face) {
        if refused(s, t, now, slot, face, costs, from, 0).is_none() {
            out.push(Opt::Cast { slot, face, costs })?;
        }
    }
    Ok(())
}

/// Whether `player` could cast the card in `slot` for its miracle cost now, as miracle's
/// triggered ability would offer it, whatever its targets: what the rollout policy reads
/// before it reveals a card with miracle. A card it cannot tell about is castable.
pub fn miracle_payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
) -> bool {
    let now = Situation::<L, false>::of(player);
    let mut out: L::Queue<Opt<L>, OPTIONS> = Default::default();
    let from = From::Resolution {
        free: false,
        miracle: true,
    };
    let found = cast_options::<L, false, false>(s, t, &now, Bitboard::single(slot), from, &mut out);
    found.is_err() || now.complete().is_err() || !out.is_empty()
}

/// The least life `player` must pay for Phyrexian mana symbols to take `option` (a cast or an
/// activation) with the mana they have now (see CR 107.4f). Reads only `player`'s own mana,
/// life and the card's cost, which `player` may see.
#[cold]
#[inline(never)]
pub fn phyrexian_least_life<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    option: Opt<L>,
) -> u8 {
    if !t.can(Capability::Phyrexian) {
        return 0;
    }
    match option {
        Opt::Cast { slot, face, costs } => {
            let mut ways = Ways::of(s, t, player, slot, From::Priority);
            if ways.on_adventure && face == FaceIx::BACK {
                ways = ways.back(s, player, slot);
            }
            let free = costs.is_free() || ways.free;
            let now = Situation::<L, false>::of(player);
            phyrexian_cast_symbols(s, t, &now, slot, face, costs, ways.increase, free, None, 0)
                .map_or(0, |symbols| 2 * symbols)
        }
        Opt::Activate { slot, ability } => {
            activation::phyrexian_activation_life(s, t, player, slot, ability)
        }
        Opt::Pass
        | Opt::PlayLand(_)
        | Opt::Play
        | Opt::Draw
        | Opt::Keep
        | Opt::Mulligan
        | Opt::Trigger(_)
        | Opt::Yes
        | Opt::No
        | Opt::Done
        | Opt::Attack { .. }
        | Opt::AttackAll(_)
        | Opt::Defender(_)
        | Opt::Block(_)
        | Opt::Lethal(_)
        | Opt::Mana { .. }
        | Opt::Pool(_)
        | Opt::Number(_)
        | Opt::Plan(_)
        | Opt::Player(_)
        | Opt::Ability(_)
        | Opt::Object(_)
        | Opt::TurnFaceUp(_)
        | Opt::Companion
        | Opt::FreeMulligan => 0,
    }
}

/// Appends the priority actions casting and activation add: spells and abilities.
pub(crate) fn priority_options<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let now = Situation::of(player);
    cast_options::<L, true, false>(s, t, &now, cast_sources(s, t, player), From::Priority, out)?;
    activation_options(s, t, &now, out)?;
    if t.can(Capability::Preparation) {
        preparation::casts(s, t, &now, out)?;
    }
    now.complete()?;
    Ok(())
}

/// Spells and abilities whose costs `player` could pay at instant speed on another
/// player's turn. A response's target may only appear after the other player acts.
///
/// Under see [CR 117.1a], "A player may cast an instant spell any time they have priority."
/// Under [CR 118.3], "A player can't pay a cost without having the necessary resources
/// to pay it fully."
///
/// [CR 117.1a]: https://yawgatog.com/resources/magic-rules/#R1171a
/// [CR 118.3]: https://yawgatog.com/resources/magic-rules/#R1183
pub fn payable_responses<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
) -> Result<L::Queue<Opt<L>, OPTIONS>, Full> {
    debug_assert_ne!(s.turn().active(), player);
    // A spell or ability with no legal target yet still counts.
    let now = Situation::<L, false>::of(player);
    let mut out = Default::default();
    cast_options::<L, false, false>(
        s,
        t,
        &now,
        cast_sources(s, t, player),
        From::Priority,
        &mut out,
    )?;
    activation_options(s, t, &now, &mut out)?;
    if t.can(Capability::Preparation) {
        preparation::casts(s, t, &now, &mut out)?;
    }
    now.complete()?;
    Ok(out)
}

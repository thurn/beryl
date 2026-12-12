//! Whether a player may begin to cast a spell (CR 601.3), and so which casts a priority
//! decision offers. `activation` does the same for activated abilities (CR 602.5), and
//! `refusal` says why a card the player clicked may not be cast.
//!
//! Implements: CR 305.9, CR 702.37a

use std::cell::OnceCell;

use crate::bitboard::Bitboard;
use crate::card::{Castings, Face, FaceIx, Keywords, ManaCost, Types};
use crate::continuous::rule_change::{self, prohibits_cast};
use crate::decision::{Candidates, OPTIONS, Opt, Refusal};
use crate::engine::collapse;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue, Small};
use crate::mana::{self, Funds};
use crate::state::{RuleKind, State, Zone};
use crate::table::{Capability, GameTable};

use super::convoke;
use super::costs::{From, base_spell_cost, foretold_sets, only_sets, option_sets, x_range_start};
use super::delve;
use super::mana_payment;
use super::parts;
use super::targets::{Itself, targetable};
use super::timing::{instant_speed, sorcery_timing};

mod activation;
mod castable;
mod copies;
mod emerge_cost;
mod others;
mod payment;
mod preparation;
mod refusal;
pub(super) mod special;
pub(crate) mod split_second;
mod ways;

use activation::activation_options;
pub use activation::pointless;
pub(super) use activation::spent_by_cost;
use payment::{
    pays_fallback, pays_without_itself, pays_without_spending_mana, phyrexian_cast_symbols,
};
use refusal::keep_furthest;
pub(crate) use refusal::refusal;
pub use ways::castable_from_graveyard;
use ways::{Ways, cast_sources, higher_x_is_payable};
pub(super) use ways::{hit_granted_escape, use_self_graveyard_permission};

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
    probe: rule_change::CastProbe,
}

impl<L: Layout, const TARGETS: bool> Situation<L, TARGETS> {
    pub(super) fn of(player: Seat) -> Self {
        Situation {
            player,
            funds: OnceCell::new(),
            rich_sources: OnceCell::new(),
            restricted: OnceCell::new(),
            spell_costs: OnceCell::new(),
            probe: rule_change::CastProbe::new(),
        }
    }

    fn funds(&self, s: &State<L>, t: &GameTable) -> Option<&Funds<L>> {
        let funds = self
            .funds
            .get_or_init(|| Funds::of(s, t, self.player).ok())
            .as_ref();
        if funds.is_none() {
            self.probe.mark_incomplete();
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
        spell: L::Slot,
        face: &Face,
        x: u64,
        cost: ManaCost<u64>,
    ) -> Result<ManaCost<u64>, Full> {
        if t.rules_of(RuleKind::SpellCost).is_empty() {
            return Ok(cost);
        }
        self.spell_costs
            .get_or_init(|| rule_change::SpellCosts::of(s, t, self.player))
            .apply(s, t, self.player, spell, face, x, cost)
    }

    /// `Full` if a check needed more classes of sources than [`Funds`] holds, so that its answer was
    /// not found: the options listed stand only if this is `Ok`.
    pub(super) fn complete(&self) -> Result<(), Full> {
        if self.probe.incomplete() {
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

/// Checks whether the proposed face may be cast with these casting options.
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
    let face = s.copiable(slot).turned(t, face_index).face(t);
    // The free cost and its flash permission must come from the same rule (see CR 118.9a).
    let timing_checked = from == From::PriorityFree
        && costs.is_free()
        && !face.types.intersects(Types::LAND)
        && ways::free_as_instant(s, t, now.player, slot, face)
        && !rule_change::cast_only_as_sorcery(s, t, now.player, face);
    refused_on_face(
        s,
        t,
        now,
        slot,
        face_index,
        face,
        costs,
        from,
        increase,
        timing_checked,
    )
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
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn refused_on_face<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    face_index: FaceIx,
    face: &'static Face,
    costs: Castings,
    from: From,
    increase: u8,
    timing_checked: bool,
) -> Option<Refusal<L>> {
    let player = now.player;
    // A rule change that prohibits the cast (CR 601.3 above) is told as a timing refusal.
    let spell = || s.copiable(slot).turned(t, face_index);
    let min_x = || u64::from(x_range_start(face, costs, from.free()).unwrap_or(0));
    if (!timing_checked && !in_time(s, t, now, face, from))
        || prohibits_cast(s, t, player, slot, spell, face, min_x, &now.probe)
    {
        return Some(Refusal::Timing { by: None });
    }
    let free = from.free();
    // The checks are pure, so their order changes nothing but their cost: the mana, found
    // once for the decision, first, and the targets, which read the battlefield, last.
    // [CR 118.3](https://yawgatog.com/resources/magic-rules/#R1183): "A player can't pay a
    // cost without having the necessary resources to pay it fully."
    let least = x_range_start(face, costs, free);
    let no_mana = t.can(Capability::CantSpendMana) && face.cant_spend_mana();
    let cost_refusal = |x, base| {
        let cost = now.apply_spell_cost(s, t, slot, face, x, base);
        let Ok(cost) = cost.and_then(super::costs::fit_cost::<L>) else {
            now.probe.mark_incomplete();
            return Some(Refusal::Mana);
        };
        if no_mana {
            if !pays_without_spending_mana(
                s, t, now, slot, face_index, face, costs, cost, increase, free, x,
            ) {
                return Some(Refusal::Mana);
            }
        } else {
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
                    s, t, now, funds, cost, player, slot, face_index, face, costs, increase, free,
                    x,
                ));
            if !pays
                || (t.can(Capability::HandMana)
                    && !pays_without_itself(s, t, funds, cost, slot, face_index))
            {
                return Some(Refusal::Mana);
            }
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
                now.probe.mark_incomplete();
                return Some(Refusal::Cost);
            }
        }
        None
    };
    let base = |x| {
        let base = base_spell_cost(face, costs, x, increase.into(), free);
        super::cost_choice::least_spell_cost(s, t, player, slot, face, base)
    };
    // An emerge cost is paid with some permanent's reduction (see CR 702.119a).
    if t.can(Capability::MovesPermanentToCast)
        && let Some(chosen) = super::emerge::sacrificed(face, costs)
    {
        let x = u64::from(least.unwrap_or(0));
        let at = (slot, face_index, face, costs);
        return emerge_cost::refused(s, t, now, at, base(x), increase, x, chosen);
    }
    if t.can(Capability::CostedModes)
        && let Some(modal) = face
            .spell_ability_with(costs)
            .and_then(vellum_card::Ability::modes)
        && modal.has_mode_costs()
    {
        return costed_refusal(
            s,
            t,
            now,
            Itself::casting(slot, face_index),
            modal,
            |picks| cost_refusal(0, super::costs::add_mode_costs(base(0), modal, picks)),
        );
    }
    if let Some(refusal) = {
        let x = u64::from(least.unwrap_or(0));
        cost_refusal(x, base(x))
    } && !least.is_some_and(|least| {
        higher_x_is_payable(s, t, now, face, least, |x| {
            cost_refusal(x, base(x)).is_none()
        })
    }) {
        return Some(refusal);
    }
    let itself = Itself::casting(slot, face_index);
    (TARGETS
        && (!targetable(
            s,
            t,
            face.spell_ability_with(costs),
            player,
            itself,
            0,
            None,
        ) || (!costs.is_empty()
            && t.can(Capability::ModalSpells)
            && super::modal::entwine_refused(s, t, face, costs, player, itself))))
    .then_some(Refusal::Target)
}

/// The targets and the total cost must be legal for the same selection (see CR 700.2a
/// and see CR 601.2f). Each candidate uses the same cached funds and spell cost changes
/// as the other casts considered in this priority decision.
#[cold]
#[inline(never)]
fn costed_refusal<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    itself: Itself<L>,
    modal: &vellum_card::Modal,
    mut check: impl FnMut(vellum_card::ModePicks) -> Option<Refusal<L>>,
) -> Option<Refusal<L>> {
    use super::modal::{can_finish, legal_modes, mode_bounds};
    let (min, _) = mode_bounds(s, t, modal, now.player, itself);
    let legal = if TARGETS {
        legal_modes(s, t, modal, now.player, itself, 0)
    } else {
        u8::MAX >> (8 - modal.modes.len())
    };
    let mut refusal = Some(Refusal::Target);
    let payable = can_finish(
        modal,
        vellum_card::ModePicks::default(),
        legal,
        min,
        &mut |picks| match check(picks) {
            None => Ok(true),
            Some(why) => {
                refusal = Some(why);
                Ok(false)
            }
        },
    )
    .expect("a refusal records overflow on the situation");
    if payable { None } else { refusal }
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
    // Only a game with a rule that lets spells be cast free looks for that way.
    let free_rule = t.can(Capability::AlternativeCostRule);
    let timely = cards.filter(|slot| {
        copies::castable_def(s, t, slot, from).is_some_and(|def| {
            def.face_ixs().any(|f| {
                let face = def.face(f);
                face.playable()
                    && (!SEARCH || face.permits_cast_while_searching())
                    && in_time(s, t, now, face, from)
            }) || (special && special::in_time(s, t, now, slot, def, from))
        })
    });
    let cards = if !SEARCH && free_rule && from == From::Priority {
        timely | free_at_instant_speed(s, t, player, cards & !timely)
    } else {
        timely
    };
    // Each card cast during a search leaves its own place in the library.
    let cards = if SEARCH { cards } else { collapse(s, cards) };
    let shared_ways = Ways::shared(s, t, from);
    Candidates::<L>::extend_options(out, cards, |out, slot| {
        let Some(def) = copies::castable_def(s, t, slot, from) else {
            return Ok(());
        };
        let ways = shared_ways.unwrap_or_else(|| Ways::of(s, t, player, slot, from));
        // The ordinary filter checked timing for single-face cards without special casts.
        // A card admitted only by free flash still needs a timing check for a plain cast.
        let timing_checked =
            !special && def.faces.len() == 1 && (!free_rule || timely.contains(slot));
        let from = ways.from(from);
        let in_own_hand = || {
            let object = s.object(slot);
            object.zone() == Zone::Hand && object.owner() == Some(player)
        };
        for f in def.face_ixs() {
            let face = def.face(f);
            if !face.playable() || SEARCH && !face.permits_cast_while_searching() {
                // A back face that its front's disturb lets be cast from a graveyard.
                if !SEARCH && ways.printed_graveyard && face.casts_disturbed() {
                    graveyard_options(s, t, now, slot, f, ways::disturbed(ways), out)?;
                }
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
                    if ways.permitted(s, t, player, slot, face, costs)
                        && refused_on_face(
                            s,
                            t,
                            now,
                            slot,
                            f,
                            face,
                            costs,
                            from,
                            ways.increase,
                            timing_checked,
                        )
                        .is_none()
                    {
                        out.push(Opt::Cast {
                            slot,
                            face: f,
                            costs,
                        })?;
                    }
                }
            } else if ways.foretold() {
                foretold_options(s, t, now, slot, f, ways, from, out)?;
            }
            if free_rule || ways.has_extra() {
                if free_rule && ways.may_be_free() {
                    free_options(s, t, now, slot, f, ways, from, &in_own_hand, out)?;
                }
                if ways.casts_from_graveyard() {
                    graveyard_options(s, t, now, slot, f, ways, out)?;
                }
                if let Some(only) = ways.only {
                    only_options(s, t, now, slot, f, from, only, out)?;
                }
            }
        }
        if special {
            special::options(s, t, now, slot, def, ways, from, out)?;
        }
        Ok(())
    })
}

/// The face a card with morph, megamorph or disguise is cast face down with, if it has one.
/// [CR 702.37a] says "Morph is a static ability that functions in any zone from which you
/// could play the card it’s on", and so does disguise (see [CR 702.168a]).
///
/// [CR 702.37a]: https://yawgatog.com/resources/magic-rules/#R70237a
/// [CR 702.168a]: https://yawgatog.com/resources/magic-rules/#R702168a
fn face_down_face(face: &Face) -> Option<FaceIx> {
    face.casting
        .iter()
        .find_map(|o| o.face_down_cast().map(|(_, face)| face))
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
        let costs = costs.with_free();
        if ways.permitted(s, t, now.player, slot, def_face, costs)
            && refused(s, t, now, slot, face, costs, from, ways.increase).is_none()
        {
            out.push(Opt::Cast { slot, face, costs })?;
        }
    }
    Ok(())
}

/// Retains candidates whose timing is legal through a free alternative cost.
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads each face the card may be cast as"
)]
fn free_at_instant_speed<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    cards: Bitboard<L::Slot>,
) -> Bitboard<L::Slot> {
    cards.filter(|slot| {
        copies::castable_def(s, t, slot, From::Priority).is_some_and(|def| {
            def.face_ixs().any(|f| {
                let face = def.face(f);
                face.playable() && ways::free_as_instant(s, t, player, slot, face)
            })
        })
    })
}

/// Appends the casts of `face` for its alternative cost `only`, with any of the face's
/// additional costs, that miracle's or madness's triggered ability offers ([`only_sets`]).
/// Out of line: only that ability's resolution comes here.
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    clippy::too_many_arguments,
    reason = "reads the face being cast (see CR 709.3b)"
)]
fn only_options<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    face: FaceIx,
    from: From,
    only: crate::card::OptionKind,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let def_face = s.copiable(slot).turned(t, face).face(t);
    for costs in only_sets(def_face, only) {
        if refused(s, t, now, slot, face, costs, from, 0).is_none() {
            out.push(Opt::Cast { slot, face, costs })?;
        }
    }
    Ok(())
}

/// Appends the casts of a foretold card's `face` for its foretell cost, with any of its
/// additional costs ([`foretold_sets`]). Out of line: only a foretold card comes here.
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads the face being cast (see CR 709.3b)"
)]
fn foretold_options<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    face: FaceIx,
    ways: Ways,
    from: From,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let player = now.player;
    if !super::start::foretold(s, player, slot, face) {
        return Ok(());
    }
    let def_face = s.copiable(slot).turned(t, face).face(t);
    let sets = foretold_sets(def_face, |condition| {
        crate::interpret::holds_for(s, t, slot, player, condition)
    });
    for costs in sets {
        if refused(s, t, now, slot, face, costs, from, ways.increase).is_none() {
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
        only: Some(crate::card::OptionKind::Miracle),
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
        | Opt::AttackPlayer(_)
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
        | Opt::ConvokeHybrid { .. }
        | Opt::FreeMulligan => 0,
    }
}

/// Appends the priority actions casting and activation add: spells and abilities, none while
/// a spell with split second is on the stack (`activation_options` takes back the casts, see
/// [`split_second`]).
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

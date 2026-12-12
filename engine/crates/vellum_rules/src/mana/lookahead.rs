//! What a plan leaves payable later: the costs a player may still face this turn.
//!
//! Implements: none. Estimates which costs a player may still face.

use crate::card::{
    Ability, AbilityKind, CostAction, Face, Keywords, ManaCost, Rewrite, Timing, Types,
};
use crate::continuous::rule_change;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, Queue, Small, Table};
use crate::replacement::{controls_at_least, few_other_lands};
use crate::state::{AbilityMask as _, State, TurnStep};
use crate::table::{Capability, GameTable, ManaFace};
use vellum_card::mana::SymbolCount;

mod outlook;

use outlook::{Memo, Outlook, outlook};

use super::rich::Sequence;
use super::solver::{Plan, PlanRef, Plans, each_plan};
use super::sources::{Sources, can_tap, controlled};
use super::{CLASSES, Taps};

/// A cost the player might want to pay later: a card's mana cost, or an ability's
/// activation cost and the permanent it taps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) struct Later<L: Layout = Small> {
    pub(super) cost: ManaCost,
    /// The permanent whose {T} the cost includes, or none.
    taps: Option<L::Slot>,
}

/// The costs a payment should keep payable (§10): the mana costs of the player's cards in
/// hand and the activation costs of their permanents' abilities, each once.
pub(super) fn later_costs<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
) -> L::Queue<Later<L>, 32> {
    let mut later: L::Queue<Later<L>, 32> = Default::default();
    let mut add = |l: Later<L>| {
        if !later.iter().any(|&x| x == l) {
            later.push_if_room(l); // A heuristic: what a fixed layout has no room for is left.
        }
    };
    let hand = s.hand_by_definition(player);
    for def in hand.iter().filter_map(|&slot| s.card_def(t, slot)) {
        for face in def.faces {
            if !face.types.intersects(Types::LAND) {
                add(Later {
                    cost: face.cost.with_x(0),
                    taps: None,
                });
            }
            for a in face.abilities {
                if a.kind() == AbilityKind::Activated && a.cost().does(CostAction::Discard) {
                    add(Later {
                        cost: a.cost().mana.with_x(0),
                        taps: None,
                    });
                }
            }
        }
    }
    for (slot, a, taps) in activations(s, t, player) {
        let mut cost =
            crate::continuous::ability_cost::reduced_mana(s, t, player, slot, a).with_x(0);
        if crate::continuous::rule_change::spends_as_any_color(s, t, player, slot) {
            cost = cost.as_any_color();
        }
        add(Later { cost, taps });
    }
    later
}

/// The activated abilities other than loyalty abilities of the permanents `player`
/// controls, each with its permanent and the permanent its {T} cost taps, if it has one. An
/// ability with {T} in its cost is listed only where [`can_tap`] says the player may tap its
/// permanent now, and one without it is listed whether its permanent is tapped or not.
///
/// Most permanents, such as lands, have no activated ability. One whose face has none and
/// that was granted or lent none is skipped before its abilities are read, in a game with no
/// split card or card that merges, whose other faces' abilities the face's facts don't count.
fn activations<'s, L: Layout>(
    s: &'s State<L>,
    t: &'s GameTable,
    player: Seat,
) -> impl Iterator<Item = (L::Slot, &'static Ability, Option<L::Slot>)> + 's {
    let other_faces = t.can(Capability::OtherFaceAbilities);
    let grants = t.can(Capability::Grants);
    let may_activate = move |slot: L::Slot| {
        other_faces
            || s.definition(slot).facts(t).activates()
            || (grants && !s.granted_to(slot).is_empty())
    };
    controlled(s, player)
        .filter(move |&(slot, _)| may_activate(slot))
        .flat_map(move |(slot, d)| {
            let tappable = can_tap(s, player, slot, d);
            s.abilities(t, slot).filter_map(move |(_, a)| {
                let taps = a.cost().does(CostAction::Tap);
                (a.kind() == AbilityKind::Activated && !a.is_loyalty() && (tappable || !taps))
                    .then_some((slot, a, taps.then_some(slot)))
            })
        })
}

/// How many activations of each `Sources::extras` class `plan` uses.
fn plan_extra_used<M>(sequence: Option<&Sequence<M>>) -> [u8; CLASSES] {
    let mut used = [0u8; CLASSES];
    if let Some(seq) = sequence {
        for step in &seq.steps {
            used[usize::from(step.extra)] += 1;
        }
    }
    used
}

/// Whether `plan` taps `slot` via an extra class (all members of that extra class are used).
fn extra_taps_slot<L: Layout>(
    sources: &Sources<L>,
    extra_used: &[u8; CLASSES],
    slot: L::Slot,
) -> bool {
    sources
        .extras
        .iter()
        .enumerate()
        .any(|(i, e)| e.members.contains(slot) && extra_used[i] >= e.count)
}

/// What `plan` keeps payable of `later`, best first: the most colored and colorless symbols
/// of any one payable cost, then how many costs stay payable, then their symbols in all. An
/// auto-tapper keeps colors open: {U}{U} for Mana Drain rather than {1}{W} for Get Lost and
/// {W} for Oust, of which the two lands left would cast only one anyway. A cost hungry for
/// colors is the one a careless payment strands; a generic one is paid from whatever is left.
///
/// `memo` holds the answers of the rich path's searches for `later` with these `sources`
/// across the plans of one payment ([`super::rich::PaysMemo`]).
pub(super) fn still_payable<L: Layout>(
    sources: &Sources<L>,
    plan: PlanRef<'_, L>,
    later: &[Later<L>],
    memo: &mut super::rich::PaysMemo,
) -> (u32, usize, u32) {
    if later.is_empty() {
        return (0, 0, 0);
    }
    let has_extras = !sources.extras.is_empty();
    let extra_used = if has_extras {
        plan_extra_used(plan.sequence)
    } else {
        [0; CLASSES]
    };
    let groups = sources.units(plan.left, &plan.taps).groups();
    let payable = later.iter().enumerate().filter(|&(id, l)| match l.taps {
        None => {
            groups.pays(l.cost)
                || (has_extras
                    && super::rich::pays_from_state_memo(
                        memo,
                        id,
                        plan.left,
                        sources,
                        &plan.taps,
                        plan.remembered,
                        &extra_used,
                        None,
                        l.cost,
                    )
                    .unwrap_or(true))
        }
        Some(slot) => {
            if sources.taps_slot(&plan.taps, slot)
                || (has_extras && extra_taps_slot(sources, &extra_used, slot))
            {
                return false;
            }
            // The permanent taps for the ability, so it cannot also make mana for it.
            let mut without = plan.taps.clone();
            sources.tap_one(&mut without, slot);
            if sources.units(plan.left, &without).pays(l.cost) {
                return true;
            }
            if !has_extras {
                return false;
            }
            let mut without_extra = extra_used;
            for (i, e) in sources.extras.iter().enumerate() {
                if e.members.contains(slot) {
                    without_extra[i] += 1;
                }
            }
            super::rich::pays_from_state_memo(
                memo,
                id,
                plan.left,
                sources,
                &without,
                plan.remembered,
                &without_extra,
                None,
                l.cost,
            )
            .unwrap_or(true)
        }
    });
    payable.fold((0, 0, 0), |(most, n, all), (_, l)| {
        let symbols = l.cost.symbol_count();
        (most.max(symbols), n + 1, all + symbols)
    })
}

/// What the rest of the turn may ask of the mana a payment leaves (§10): the costs the player
/// might still pay before their sources untap, each once with how many of the player's cards
/// or abilities have it (two Lightning Bolts can both be cast), and the mana of each land they
/// might still play untapped, each distinct one once.
#[derive(Clone, Debug, Default)]
struct Ahead<L: Layout = Small> {
    later: L::Queue<Later<L>, 32>,
    copies: L::Queue<u8, 32>,
    /// A land's kinds of mana and how much it makes.
    lands: L::Queue<(u8, u8), 8>,
}

impl<L: Layout> Ahead<L> {
    fn add(&mut self, cost: ManaCost, taps: Option<L::Slot>) {
        let l = Later {
            cost: cost.with_x(0),
            taps,
        };
        if let Some(i) = self.later.iter().position(|&x| x == l) {
            let n = &mut self.copies.as_mut_slice()[i];
            // Lookahead heuristic copy count; saturating at `u8::MAX` only caps the tiebreaker.
            *n = n.saturating_add(1);
        } else if self.later.push_if_room(l) {
            // Past a fixed layout's capacity, the rest are not considered: a heuristic.
            self.copies.push_bounded(1); // One for each of `later`, in a list as long.
        }
    }
}

/// Whether `player` may still act at sorcery speed before their sources next untap: it is
/// their turn, short of its end step, so a main phase may still come with the stack empty.
///
/// - see [CR 307.1](https://yawgatog.com/resources/magic-rules/#R3071): "A player who has priority
///   may cast a sorcery card from their hand during a main phase of their turn when the stack
///   is empty."
/// - see [CR 502.3](https://yawgatog.com/resources/magic-rules/#R5023): "the active player
///   determines which permanents they control will untap. Then they untap them all
///   simultaneously."
fn sorcery_window<L: Layout>(
    s: &State<L>,
    format: vellum_kernel::format::Format,
    player: Seat,
) -> bool {
    s.turn().active() == player
        && (matches!(
            s.turn().step(),
            TurnStep::PrecombatMain | TurnStep::PostcombatMain
        ) || s
            .later_steps(format)
            .take_while(|(step, _)| *step != TurnStep::Untap)
            .any(|(step, _)| matches!(step, TurnStep::PrecombatMain | TurnStep::PostcombatMain)))
}

/// Whether `player` may cast `face` at instant speed, as casting decides: an instant
/// (see [CR 117.1a](https://yawgatog.com/resources/magic-rules/#R1171a)), a face with flash
/// (see [CR 702.8a](https://yawgatog.com/resources/magic-rules/#R7028a)), or a sorcery given flash
/// by a rule change. Casting's own check is kept apart: the hot priority path inlines it.
fn instant_speed<L: Layout>(s: &State<L>, t: &GameTable, face: &Face, player: Seat) -> bool {
    face.types.intersects(Types::INSTANT)
        || face.keywords.contains(Keywords::FLASH)
        || rule_change::cast_as_instant(s, t, player, face)
}

/// Whether a land `player` plays now enters untapped, by its face's replacement abilities, as
/// [`event`] decides as it enters
/// (see [CR 614.1c](https://yawgatog.com/resources/magic-rules/#R6141c)): "Effects that read
/// '[This permanent] enters with . . . ,' 'As [this permanent] enters . . . ,' or '[This
/// permanent] enters as . . . ' are replacement effects." One that asks for life enters
/// untapped if the player pays, which is theirs to choose.
fn enters_untapped<L: Layout>(s: &State<L>, t: &GameTable, player: Seat, face: &Face) -> bool {
    face.abilities
        .iter()
        .filter_map(Ability::replacement)
        .all(|r| match r.rewrite {
            Rewrite::EntersTapped => false,
            Rewrite::EntersTappedUnlessFewLands(n) => few_other_lands(s, player, n),
            Rewrite::EntersTappedUnlessYouControl(n, filter) => {
                controls_at_least(s, t, player, n, filter)
            }
            Rewrite::None
            | Rewrite::ToZone(_)
            | Rewrite::ToZoneWithCounter(..)
            | Rewrite::EntersPrepared
            | Rewrite::Sunburst
            | Rewrite::Devour { .. }
            | Rewrite::EntersTappedUnlessPayLife(_)
            | Rewrite::EntersWithCounters(..)
            | Rewrite::Instead
            | Rewrite::Dredge(_)
            | Rewrite::Choose(..)
            | Rewrite::MaySkipTurnToUntap
            | Rewrite::Multiply(_)
            | Rewrite::Madness
            | Rewrite::RevealAndShuffleIntoLibrary
            | Rewrite::PreventAll
            | Rewrite::Plus(_)
            | Rewrite::EntersUnless { .. }
            | Rewrite::EnterAsCopy { .. } => true,
        })
}

/// What the rest of the turn may ask of `player`'s mana (§10): the mana costs of the cards in
/// their hand and those they may cast under a permission, and the activation costs of their
/// permanents' abilities, those that need sorcery speed only while [`sorcery_window`] allows;
/// and the lands in their hand, while they may still play one this turn.
///
/// See [CR 305.2](https://yawgatog.com/resources/magic-rules/#R3052): "A player can normally play
/// one land during their turn; however, continuous effects may increase this number."
#[allow(
    clippy::disallowed_methods,
    reason = "reads each face a card in hand may be cast as"
)]
fn ahead<L: Layout>(s: &State<L>, t: &GameTable, player: Seat) -> Ahead<L> {
    let mut ahead: Ahead<L> = Ahead::default();
    let sorcery = sorcery_window(s, t.format(), player);
    let land_drop = sorcery
        && u32::from(s.player(player).lands_played())
            < crate::continuous::land_plays::land_plays(s, t, player);
    // A transforming card's back face is never cast: "A double-faced spell is cast with its
    // front face up by default" (see [CR 712.8](https://yawgatog.com/resources/magic-rules/#R7128)).
    // A land is played, not cast (see [CR 305.1](https://yawgatog.com/resources/magic-rules/#R3051)).
    let castable = |face: &Face| {
        face.playable()
            && !face.types.intersects(Types::LAND)
            && (sorcery || instant_speed(s, t, face, player))
    };
    let activatable = |a: &Ability| match a.timing() {
        Timing::Instant => true,
        Timing::YourTurn => s.turn().active() == player,
        Timing::Sorcery | Timing::AsInstant => sorcery,
        // A special action, which makes no mana (see CR 116.2f).
        Timing::AsCastable => false,
    };
    // The hand by card, not by slot: the search for costs payable together is bounded, so
    // the order it meets the costs in can decide, and the slots are where the game's
    // randomness dealt the cards.
    let hand = s.hand_by_definition(player);
    for card in hand.iter().filter_map(|&slot| s.card_behind(slot)) {
        let def = t.def(card);
        for f in def.face_ixs() {
            let face = def.face(f);
            if castable(face) {
                ahead.add(face.cost, None);
            }
            if land_drop
                && face.playable()
                && face.types.intersects(Types::LAND)
                && enters_untapped(s, t, player, face)
                && let ManaFace::Plain { kinds, amount, .. } = t.facts(card, f).mana
                && !ahead.lands.iter().any(|&l| l == (kinds, amount))
            {
                ahead.lands.push_if_room((kinds, amount)); // A heuristic's sample.
            }
            for a in face.abilities {
                if a.kind() == AbilityKind::Activated
                    && a.cost().does(CostAction::Discard)
                    && activatable(a)
                {
                    ahead.add(a.cost().mana, None);
                }
            }
        }
    }
    for p in s.cast_permissions().filter(|p| p.terms.player == player) {
        // Only a card is cast (see CR 601.2a).
        let Some(def) = s.card_def(t, p.card.slot) else {
            continue;
        };
        for face_index in def.face_ixs() {
            let face = def.face(face_index);
            if p.terms.allows_face(face_index) && castable(face) {
                let cost = face.cost;
                ahead.add(
                    // Heuristic future cost bounded by `ManaCost`'s `u8` generic field.
                    ManaCost {
                        generic: cost.generic.saturating_add(p.terms.increase),
                        ..cost
                    },
                    None,
                );
            }
        }
    }
    for (slot, a, taps) in activations(s, t, player).filter(|&(_, a, _)| activatable(a)) {
        let mut cost = crate::continuous::ability_cost::reduced_mana(s, t, player, slot, a);
        if crate::continuous::rule_change::spends_as_any_color(s, t, player, slot) {
            cost = cost.as_any_color();
        }
        ahead.add(cost, taps);
    }
    ahead
}

/// Chooses among payments using the human player's lookahead, with the caller's
/// remaining spell costs and no hypothetical land plays or activated abilities.
pub(super) fn fixed_plan(
    cost: ManaCost,
    pool: [u32; super::KINDS],
    sources: &Sources<crate::layout::Large>,
    later: &[ManaCost],
    creatures: &Taps<crate::layout::Large>,
) -> Result<Option<Plan<crate::layout::Large>>, Full> {
    let mut ahead = Ahead::default();
    for &cost in later {
        ahead.add(cost, None);
    }
    let mut best = None;
    let mut memo = Memo::default();
    each_plan(cost, pool.map(u64::from), sources, &mut |plan| {
        let score = outlook(
            sources,
            PlanRef::plain(plan),
            &ahead,
            creatures,
            &[0; CLASSES],
            &mut memo,
        );
        if best.as_ref().is_none_or(|(old, _)| score > *old) {
            best = Some((score, plan.clone()));
        }
        true
    })?;
    Ok(best.map(|(_, plan)| plan))
}

/// The human's payment ([`crate::Profile::taps_mana`]): each of the plans `kept` offers, as
/// another player's, replaced by the way to pay `cost` leaving the same remainder and
/// sacrificing as many sources whose [`Outlook`] over the rest of the turn is best. Which
/// plans a payment offers stays the same under either profile, so a decision offered to the
/// human reads the same to a search that clears it; only which sources each taps changes.
#[cold]
#[inline(never)]
pub(super) fn looking_ahead<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    cost: ManaCost<impl vellum_kernel::UnsignedNumber, impl SymbolCount>,
    sources: &Sources<L>,
    kept: &mut Plans<L>,
    mut accepted: impl FnMut(PlanRef<'_, L>) -> bool,
) -> Result<(), Full> {
    let ahead = ahead(s, t, player);
    let mut creatures: Taps<L> = Table::filled(0);
    for (i, c) in sources.classes().iter().enumerate() {
        // A card in a hand that makes mana there is no creature that could attack or block.
        if c.is_hand() {
            continue;
        }
        let creatures_of = c
            .members
            .filter(|m| s.derived(m).types.intersects(Types::CREATURE));
        creatures[i] = u8::try_from(creatures_of.count()).unwrap_or(u8::MAX);
    }
    let mut extra_creatures = [0u8; CLASSES];
    for (i, e) in sources.extras.iter().enumerate() {
        let creatures_of = e
            .members
            .filter(|m| s.derived(m).types.intersects(Types::CREATURE));
        extra_creatures[i] = u8::try_from(creatures_of.count()).unwrap_or(u8::MAX);
    }
    let mut memo = Memo::default();
    let mut best: L::Queue<Outlook, 64> = Default::default();
    for k in kept.iter() {
        best.push(outlook(
            sources,
            k,
            &ahead,
            &creatures,
            &extra_creatures,
            &mut memo,
        ))?;
    }
    let mut consider = |plan: &Plan<L>, sequence: Option<Sequence<L::Mana>>| {
        let p = PlanRef {
            plan,
            sequence: sequence.as_ref(),
        };
        let outcome = sources.outcome(p);
        let same = kept
            .iter()
            .position(|k| k.left == p.left && sources.outcome(k) == outcome);
        if let Some(i) = same {
            let o = outlook(sources, p, &ahead, &creatures, &extra_creatures, &mut memo);
            if o > best.as_slice()[i] && accepted(p) {
                best.as_mut_slice()[i] = o;
                kept.replace(i, plan.clone(), sequence);
            }
        }
    };
    each_plan(cost, s.player(player).mana().amounts(), sources, &mut |p| {
        consider(p, None);
        true
    })?;
    if !sources.extras.is_empty() {
        super::rich::each_plan(s, player, cost, sources, false, &mut |plan, sequence| {
            consider(&plan, Some(sequence));
            true
        })?;
    }
    Ok(())
}

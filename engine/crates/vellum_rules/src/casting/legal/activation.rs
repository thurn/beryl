//! Whether a player may begin to activate an ability (CR 602.5), and so which activations a
//! priority decision offers.
//!
//! Implements: CR 606.3, CR 606.6

use crate::bitboard::Bitboard;
use crate::card::{
    Ability, AbilityKind, CostAction, CostPart, FaceAbility, Keywords, Limit, ObjectAbility,
    Timing, Types, Words,
};
use crate::continuous::rule_change;
use crate::decision::{Candidates, OPTIONS, Opt};
use crate::engine::collapse;
use crate::fixed::Full;
use crate::game::life;
use crate::ids::{Seat, SlotId};
use crate::layout::{Layout, Queue};
use crate::mana;
use crate::state::{State, Tracker, Zone, ZoneKey};
use crate::table::{Capability, GameTable};

use super::super::activation_payment::{self, ActivationPayment};
use super::super::parts;
use super::super::targets::{Itself, targetable_through};
use super::super::timing::{activated, sorcery_timing};
use super::others::{ActivationRows, activation_rows, granted, has_others, has_others_derived};
use super::{Situation, split_second};

/// The permanents that pay for an ability with themselves, and so cannot also tap for its
/// mana.
pub(in crate::casting) fn spent_by_cost<S: SlotId>(slot: S, a: &Ability) -> Bitboard<S> {
    let mut b = Bitboard::EMPTY;
    if a.cost().does(CostAction::Tap) || a.cost().does(CostAction::Sacrifice) {
        b.insert(slot);
    }
    b
}

/// A level bar can only be activated from the preceding level (see CR 717.2a).
#[cold]
fn at_previous_level<L: Layout>(s: &State<L>, slot: L::Slot, a: &Ability) -> bool {
    if let vellum_card::Designation::LevelUp(level) = a.designation() {
        s.class_level(slot) == level - 1
    } else {
        true
    }
}

/// Whether `player` may activate `ability` now, after selecting sources they can activate.
///
/// [CR 602.5](https://yawgatog.com/resources/magic-rules/#R6025): "A player can't begin to
/// activate an ability that's prohibited from being activated."
#[allow(
    clippy::disallowed_methods,
    reason = "reads an activated ability by its place on the face `activated` names"
)]
pub(super) fn activatable<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    ability: ObjectAbility,
) -> bool {
    let Some((source, index)) = activated(s, t, slot, ability) else {
        return false;
    };
    let a = source.face(t).ability(index);
    a.kind() == AbilityKind::Activated
        && activatable_printed::<L, TARGETS, true>(s, t, now, slot, ability, a)
}

fn activatable_printed<L: Layout, const TARGETS: bool, const CHECK_LIMIT: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    ability: ObjectAbility,
    a: &Ability,
) -> bool {
    let player = now.player;
    let o = s.object(slot);
    // See CR 113.6b: "An ability that states which zones it functions in functions only from
    // those zones."
    if !a.zones().contains(o.zone()) {
        return false;
    }
    // CR 602.5b: "the restriction continues to apply to that object even if its
    // controller changes."
    if CHECK_LIMIT
        && (a.limit() != Limit::None || a.condition().is_some())
        && t.can(Capability::AbilityUsedThisTurn)
        && !limit_allows(s, t, slot, ability, a)
    {
        return false;
    }
    if a.cost().does(CostAction::Tap) {
        // CR 118.3: "a permanent that's already tapped can't be tapped to pay a cost". CR
        // 602.5a: "A creature's activated ability with the tap symbol ... in its activation
        // cost can't be activated unless the creature has been under its controller's control
        // since the start of their most recent turn."
        if o.is_tapped()
            || (s.derived(slot).types.intersects(Types::CREATURE)
                && o.is_summoning_sick()
                && !s.derived(slot).keywords.contains(Keywords::HASTE))
        {
            return false;
        }
    }
    // CR 118.3: "A player can't pay a cost without having the necessary resources to pay it
    // fully."
    if a.cost().chooses()
        && !ability_payable(
            s,
            t,
            player,
            slot,
            a.cost().parts(),
            s.ability_words(slot, ability),
        )
    {
        return false;
    }
    if a.cost().pays_player_resources_or_chooses()
        && !player_resources_payable(s, t, player, a.cost().parts())
    {
        return false;
    }
    // See CR 118.3: "A player can't pay a cost without having the necessary resources to pay
    // it fully." A cost that removes counters from the permanent needs that many on it.
    if let Some((kind, n)) = a.cost().removes()
        && vellum_kernel::Number::to_i64(s.counters_of(slot, kind)) < i64::from(n)
    {
        return false;
    }
    let timely = if let Some(loyalty) = a.cost().loyalty_change() {
        // CR 606.6: "A loyalty ability with a negative loyalty cost ... can't be activated
        // unless the permanent has at least that many loyalty counters on it."
        let payable = vellum_kernel::Number::to_i64(o.counters().loyalty) + i64::from(loyalty) >= 0;
        // CR 606.3: "A player may activate a loyalty ability of a permanent they control any
        // time they have priority and the stack is empty during a main phase of their turn,
        // but only if no player has previously activated a loyalty ability of that permanent
        // that turn." The timing first, so that most decisions read no tracker. A rule
        // change may put "any time they could cast an instant" where the rule has the main
        // phase.
        payable
            && (sorcery_timing(s, player) || rule_change::loyalty_as_instant(s, t, slot))
            && !s.tracked(Tracker::LoyaltyActivated, slot)
    } else {
        // CR 602.5d: "Activated abilities that read 'Activate only as a sorcery' mean the
        // player must follow the timing rules for casting a sorcery spell".
        match a.timing() {
            Timing::Sorcery => {
                sorcery_timing(s, player)
                    && (!t.can(Capability::DesignatedAbilities) || at_previous_level(s, slot, a))
            }
            // CR 602.5: "A player can't begin to activate an ability that's prohibited
            // from being activated." The restriction follows the player taking the turn.
            Timing::YourTurn => s.turn().active() == player,
            Timing::Instant | Timing::AsInstant => true,
            // A special action that may be taken only when its card could be cast (see
            // CR 116.2f): suspend's.
            Timing::AsCastable => super::castable::could_begin_to_cast(s, t, player, slot),
        }
    };
    if !timely {
        return false;
    }
    // Check the mana before finding targets.
    let paid = activation_mana_payable(s, t, now, slot, ability, a)
        || (t.can(Capability::Phyrexian) && phyrexian_payable(s, t, player, slot, a));
    paid && (!TARGETS
        || targetable_through(
            s,
            t,
            Some(a),
            player,
            Itself::default(),
            0,
            Some(s.object_ref(slot)),
            || s.ability_words(slot, ability),
        ))
}

/// Whether the ability's activation limit ([`Limit`]) and its "Activate only if" condition let
/// it be activated now. Out of line: only a game with such an ability asks.
#[cold]
#[inline(never)]
fn limit_allows<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
    a: &Ability,
) -> bool {
    let (_, index) = activated(s, t, slot, ability).expect("an activated ability");
    let index = index.number();
    let allowed = match a.limit() {
        Limit::None => true,
        Limit::OnceEachTurn => !s.ability_used_this_turn(slot, index),
        // See CR 702.142a: "Activate only if this creature attacked this turn and only once
        // each turn." Only a creature declared as an attacker attacked (see CR 508.4), which
        // the tracker notes.
        Limit::Boast => {
            s.tracked(Tracker::AttackedThisTurn, slot) && !s.ability_used_this_turn(slot, index)
        }
        // See CR 702.177a: "Activate only once." See CR 702.193a: "Activate this ability only
        // once." The memo ends with the object, so a permanent that returns is a new object
        // that may activate it again (see CR 400.7).
        Limit::Exhaust | Limit::PowerUp => !s.ability_used_once(slot, index),
    };
    // See CR 602.5: "A player can't begin to activate an ability that's prohibited from being
    // activated", as one whose "Activate only if" condition is false is.
    allowed
        && a.condition().is_none_or(|condition| {
            crate::interpret::holds_for_source(
                s,
                t,
                slot,
                condition,
                s.ability_words(slot, ability),
            )
        })
}

/// Whether the activation can fund its mana and any part paid in place of generic mana.
#[inline]
fn activation_mana_payable<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    ability: ObjectAbility,
    a: &Ability,
) -> bool {
    let player = now.player;
    let Ok(cost) = super::super::costs::activation_mana(s, t, player, slot, a) else {
        return false;
    };
    let cost = cost.with_x(0);
    // The activation's nonmana costs have already been checked. A zero mana cost needs
    // no source scan, even if some of its other costs consume potential mana sources.
    if cost.is_zero() {
        return true;
    }
    let color_rule = activation_payment::has_rule(t)
        && s.object(slot).on_battlefield()
        && activation_payment::has_colored_symbols(cost);
    let checks_remaining_costs = color_rule
        || (t.can(Capability::ActivationSacrifice) && a.cost().chosen_sacrifice().is_some());
    let spent = spent_by_cost(slot, a);
    let paying = mana::Paying::activating(s, t, slot);
    let substitute = if a.cost().chooses() {
        parts::substitute(a.cost().parts())
    } else {
        None
    };
    now.funds(s, t).is_some_and(|funds| {
        let payment = checks_remaining_costs.then(|| {
            ActivationPayment::new(
                s.object_ref(slot),
                player,
                spent,
                a,
                s.ability_words(slot, ability),
            )
        });
        if let Some((_, action, chosen, most)) = substitute {
            let words = s.ability_words(slot, ability);
            let objects = parts::candidates_through(s, t, player, slot, action, chosen, words);
            let reduced = parts::after_free_substitutes(
                s,
                t,
                funds,
                cost.map_generic(L::Mana::from)
                    .try_map_symbols()
                    .expect("printed symbols fit"),
                most,
                objects,
                spent,
                paying,
            );
            reduced.map_or(true, |cost| match &payment {
                Some(payment) => payment.payable_with_funds(s, t, funds, cost),
                None => funds.pays_for(s, t, cost, spent, paying),
            })
        } else if let Some(payment) = payment {
            payment.payable_with_funds(
                s,
                t,
                funds,
                cost.map_generic(L::Mana::from)
                    .try_map_symbols()
                    .expect("printed symbols fit"),
            )
        } else {
            funds.pays_for(s, t, cost, spent, paying)
        }
    })
}

/// Whether `player` can pay the mana cost of `a`, an ability of the object in `slot`, once some
/// of its Phyrexian symbols, as many as their life allows, are paid with 2 life each (see
/// CR 107.4f). The cost with all of them paid with mana was checked already
/// ([`activation_mana_payable`]). The rest of the cost is checked against the player's mana
/// alone: no card with Phyrexian mana in an ability's cost also pays part of that cost with
/// objects or is under a rule about the colors an activation spends.
#[cold]
#[inline(never)]
fn phyrexian_payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    a: &Ability,
) -> bool {
    phyrexian_symbols(s, t, player, slot, a).is_some()
}

/// The least number of Phyrexian symbols (at least 1) `player` must pay with 2 life each to
/// pay the mana cost of `a` on `slot`, or `None` if no such life payment makes it payable.
#[cold]
#[inline(never)]
fn phyrexian_symbols<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    a: &Ability,
) -> Option<u8> {
    let cost = super::super::costs::activation_mana(s, t, player, slot, a)
        .ok()?
        .with_x(0);
    let spent = spent_by_cost(slot, a);
    (1..=mana::life_symbols(s, t, player, cost.phyrexian())).find(|&life| {
        mana::payable(
            s,
            t,
            player,
            cost.paying_life(life),
            spent,
            mana::Paying::NOTHING,
        )
        .unwrap_or(false)
    })
}

/// The least life `player` must pay for Phyrexian symbols in the cost of activating `ability`
/// on `slot` with the mana they have now (see CR 107.4f).
#[cold]
#[inline(never)]
#[allow(
    clippy::disallowed_methods,
    reason = "reads an activated ability by its place on the face `activated` names"
)]
pub(super) fn phyrexian_activation_life<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    ability: ObjectAbility,
) -> u8 {
    let Some((source, index)) = activated(s, t, slot, ability) else {
        return 0;
    };
    let a = source.face(t).ability(index);
    if a.cost().mana.phyrexian() == 0 {
        return 0;
    }
    let now = Situation::<L, false>::of(player);
    if activation_mana_payable(s, t, &now, slot, ability, a) {
        return 0;
    }
    phyrexian_symbols(s, t, player, slot, a).map_or(0, |symbols| 2 * symbols)
}

/// Whether activating `ability` of the object in `slot` now would do nothing, as its effect
/// says ([`Ability::needs`]): its cost would be paid and its effect find nothing to act on.
/// The activation is still legal (CR 602.2);
/// [`Profile::hides_pointless`](crate::profile::Profile) says who isn't offered it.
#[allow(
    clippy::disallowed_methods,
    reason = "reads an activated ability by its place on the face `activated` names"
)]
pub fn pointless<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    ability: ObjectAbility,
) -> bool {
    let Some((source, index)) = activated(s, t, slot, ability) else {
        return false;
    };
    has_no_effect(s, t, slot, ability, source.face(t).ability(index))
}

fn has_no_effect<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    id: ObjectAbility,
    ability: &Ability,
) -> bool {
    ability.needs().is_some_and(|objects| {
        crate::interpret::names_nothing(s, t, slot, objects, s.ability_words(slot, id))
    })
}

/// Appends the abilities `player` can activate now. see CR 117.1b: "A player may activate an
/// activated ability any time they have priority."
#[expect(
    clippy::inline_always,
    reason = "keeps the common activation scan in the priority decision's hot path"
)]
#[inline(always)]
pub(super) fn activation_options<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    // Split second shares this test, which already reads the capabilities' second word, so
    // the common path costs no more for it.
    if t.can_any([
        Capability::Grants,
        Capability::Merges,
        Capability::AbilityUsedThisTurn,
        Capability::StackStatics,
    ]) {
        return special_activation_options(s, t, now, out);
    }
    activation_options_for::<L, TARGETS, false>(s, t, now, out)
}

/// Only games with acquired abilities, per-ability limits or split second need the extended
/// scan. While a spell with split second is on the stack, it takes back the casts the options
/// hold and adds no activation ([`split_second`]); mana abilities and special actions are
/// added to the decision after these.
#[cold]
#[inline(never)]
fn special_activation_options<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    if split_second::locks(s, t) {
        out.retain(|o| !matches!(o, Opt::Cast { .. }));
        return Ok(());
    }
    activation_options_for::<L, TARGETS, true>(s, t, now, out)
}

#[allow(
    clippy::disallowed_methods,
    reason = "reads each own activated ability by its index from `FaceFacts::activated`"
)]
#[expect(
    clippy::inline_always,
    reason = "keeps the common activation scan in the priority decision's hot path"
)]
#[inline(always)]
fn activation_options_for<L: Layout, const TARGETS: bool, const CHECK_EXTRAS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let player = now.player;
    // Activations that would do nothing, left out for the player the profile hides them from,
    // where a card of the game has one.
    let prunes = TARGETS && s.profile().hides_pointless.contains(player) && t.needy();
    // Most objects have no activated ability; leaving them out before collapsing saves
    // comparing them. Whether one has is part of what collapsing compares (its card, face
    // and granted abilities), so the result is the same.
    let facts = |slot: L::Slot| s.definition(slot).facts(t);
    // Abilities that are not those of the face up: granted ones, and those of the cards under
    // a merged permanent, in a game with a card that grants one or merges.
    let others = CHECK_EXTRAS && t.can_either(Capability::Grants, Capability::Merges);
    let rows = if others {
        activation_rows(s, t)
    } else {
        ActivationRows::default()
    };
    let extra = |slot| others && has_others(s, t, slot, rows);
    // Only a permanent has abilities other objects granted it or cards under it, so the scan
    // of the battlefield reads them from the layer results it has in hand, and no object in
    // another zone has them.
    let activates = |slot, d: &crate::state::Derived<L>| {
        facts(slot).activates() || (others && has_others_derived(s, t, slot, d.granted, rows))
    };
    // CR 602.5: "A player can't begin to activate an ability that's prohibited from being
    // activated." Simple type locks use the same layer results as the controller check.
    let prohibited = rule_change::prohibitions(s, t, player);
    let types = if prohibited.is_empty() {
        Some(Types::NONE)
    } else {
        rule_change::simple_lock_types(t, prohibited)
    };
    let permanents = match types {
        Some(Types::NONE) | None => activators_on_battlefield(s, player, activates),
        Some(types) => activators_on_battlefield(s, player, |slot, d| {
            !d.types.intersects(types) && activates(slot, d)
        }),
    };
    let mut other_zones = s.zone(ZoneKey::Of(player, Zone::Hand));
    if t.can(Capability::ActivatesFromGraveyardOrExile) {
        other_zones |= graveyard_and_exile(s, player);
    }
    let objects = permanents | other_zones.filter(|slot| facts(slot).activates());
    let objects = if types.is_none() {
        rule_change::unprohibited(s, t, prohibited, player, objects)
    } else {
        objects
    };
    Candidates::<L>::extend_options(out, collapse(s, objects), |out, slot| {
        // Of its own abilities, only the activated ones can be activated (see CR 602.1), so the
        // rest are not checked; granted ones and those of the cards under a merged permanent
        // are checked out of line only when present. One it has lost
        // can't be activated (see CR 613.1f): asked once of a permanent that has them all, as
        // most have.
        let def = s.definition(slot);
        let face = def.face(t);
        let lost = !s.has_every_ability(slot);
        for i in def.facts(t).activated() {
            let ability = ObjectAbility::Own(i);
            let a = face.ability(FaceAbility::Own(i));
            debug_assert_eq!(a.kind(), AbilityKind::Activated);
            if (!lost || s.has(slot, ability))
                && activatable_printed::<L, TARGETS, CHECK_EXTRAS>(s, t, now, slot, ability, a)
                && !(prunes && has_no_effect(s, t, slot, ability, a))
            {
                out.push(Opt::Activate { slot, ability })?;
            }
        }
        if extra(slot) {
            extra_activation_options(s, t, now, slot, rows, prunes, out)?;
        }
        Ok(())
    })
}

/// CR 602.2: "Only an object's controller (or its owner, if it doesn't have a controller)
/// can activate its activated ability unless the object specifically says otherwise."
/// Read each permanent's controller alongside its derived characteristics.
#[inline]
fn activators_on_battlefield<L: Layout>(
    s: &State<L>,
    player: Seat,
    activates: impl Fn(L::Slot, &crate::state::Derived<L>) -> bool,
) -> Bitboard<L::Slot> {
    s.permanents_with_derived()
        .filter(|&(slot, d)| d.controller == player && activates(slot, d))
        .map(|(slot, _)| slot)
        .collect()
}

/// Out of line: appends granted and merged activated abilities of `slot`, only in games with
/// `Capability::Grants` or `Capability::Merges`.
#[allow(
    clippy::disallowed_methods,
    reason = "reads an activated ability by its place on the face `activated` names"
)]
#[cold]
#[inline(never)]
#[allow(clippy::too_many_arguments)]
fn extra_activation_options<L: Layout, const TARGETS: bool>(
    s: &State<L>,
    t: &GameTable,
    now: &Situation<L, TARGETS>,
    slot: L::Slot,
    rows: ActivationRows,
    prunes: bool,
    out: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let lost = !s.has_every_ability(slot);
    let def = s.definition(slot);
    let face = def.face(t);
    for (ability, printed) in granted(s, t, slot, true, rows) {
        // A copy of a Thespian's Stage that is given "this ability" has two instances of it
        // (see [CR 113.2c]): "If an object has multiple instances of the same ability, each
        // instance functions independently." Activating one is activating the same ability
        // as the other, so a grant of what the face already says is not offered again.
        //
        // [CR 113.2c]: https://yawgatog.com/resources/magic-rules/#R1132c
        if printed.is_some_and(|granted| {
            def.facts(t)
                .activated()
                .any(|i| face.ability(FaceAbility::Own(i)).repeats(granted))
        }) {
            continue;
        }
        let legal = if let Some(a) = printed {
            activatable_printed::<L, TARGETS, true>(s, t, now, slot, ability, a)
        } else {
            (!lost || s.has(slot, ability)) && activatable(s, t, now, slot, ability)
        };
        if legal
            && !(prunes
                && printed.map_or_else(
                    || pointless(s, t, slot, ability),
                    |a| has_no_effect(s, t, slot, ability, a),
                ))
        {
            out.push(Opt::Activate { slot, ability })?;
        }
    }
    Ok(())
}

/// The cards `player` owns in the graveyard and exile. Only a game with an ability
/// that works in one of these zones needs to look there (see [CR 113.6b]):
/// "An ability that states which zones it functions in functions only from those zones."
///
/// [CR 113.6b]: https://yawgatog.com/resources/magic-rules/#R1136b
#[cold]
#[inline(never)]
fn graveyard_and_exile<L: Layout>(s: &State<L>, player: Seat) -> Bitboard<L::Slot> {
    s.zone(ZoneKey::Of(player, Zone::Graveyard)) | s.zone(ZoneKey::Of(player, Zone::Exile))
}

/// Whether `player` has the objects to pay every part of the cost of an ability of the object
/// in `slot` that is paid with objects.
fn ability_payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    slot: L::Slot,
    parts: &'static [CostPart],
    words: Words,
) -> bool {
    parts.iter().all(|part| match part {
        CostPart::Chosen(action, chosen) => {
            parts::payable_through(s, t, player, slot, *action, chosen, words)
        }
        CostPart::Materials(chosen) => parts::materials_payable(s, t, player, slot, chosen, words),
        CostPart::This(_)
        | CostPart::Loyalty(_)
        | CostPart::Life(_)
        | CostPart::PayCounters(..)
        | CostPart::OneOf(_)
        | CostPart::DiscardHand => true,
    })
}

/// Whether `player` can pay the parts that cost life or counters. [`life::can_pay`]
/// checks payments of life (see [CR 119.4](https://yawgatog.com/resources/magic-rules/#R1194)): "If a
/// cost or effect allows a player to pay an amount of life greater than 0, the player may do
/// so only if their life total is greater than or equal to the amount of the payment."
fn player_resources_payable<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    player: Seat,
    parts: &[CostPart],
) -> bool {
    parts.iter().all(|part| match part {
        CostPart::Life(n) => life::can_pay(s, t, player, *n),
        CostPart::PayCounters(kind, _) => {
            parts::counter_parts_fit(s, t, player, *kind, || parts.iter())
        }
        CostPart::This(_)
        | CostPart::Chosen(..)
        | CostPart::Loyalty(_)
        | CostPart::OneOf(_)
        | CostPart::DiscardHand
        | CostPart::Materials(_) => true,
    })
}

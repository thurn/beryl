//! Restriction profiles at work (architecture §12.3, §15): where a [`Profile`], which is the
//! kernel's data (`vellum_kernel::profile`), stops a player in the game as it stands.
//! `crate::profile` re-exports these beside the kernel's types.
//!
//! Implements: none. Applies the player's stop settings.

use vellum_kernel::{StepPosition, StepTarget};

use crate::bitboard::Bitboard;
use crate::card::{Part, Purpose};
use crate::combat;
use crate::decision::{Decision, DecisionKind};
use crate::ids::Seat;
use crate::layout::Layout;
use crate::mana::Paying;
use crate::observation::Observation;
use crate::profile::{Profile, StepStops, Stops};
use crate::replacement::event::EventKind;
use crate::state::{Pending, State, TurnStep};
use crate::table::GameTable;
use crate::turn::any_attacking;
use vellum_card::TriggerEvent;

/// Whether `player`'s priority now is a decision, given they have a legal action.
pub fn stops_for<L: Layout>(profile: Profile, s: &State<L>, player: Seat) -> bool {
    match profile.stops {
        Stops::Exact | Stops::Forced => true,
        Stops::Smart => {
            is_smart_stop(s, player, profile.step_stops(player))
                && !passes_quiet_main(profile, s, player)
        }
    }
}

/// Whether `player` passes their postcombat main phase without being asked: their profile
/// says so ([`Profile::passes_quiet_main`]), and they passed their precombat main phase with
/// the stack empty, with no player acting and no creature attacking since
/// ([`crate::state::Turn::quiet_main`]).
fn passes_quiet_main<L: Layout>(profile: Profile, s: &State<L>, player: Seat) -> bool {
    let turn = s.turn();
    turn.step() == TurnStep::PostcombatMain
        && turn.active() == player
        && turn.quiet_main()
        && s.stack().is_empty()
        && profile.passes_quiet_main.contains(player)
}

/// Whether the player making this mana payment must confirm a lone plan.
pub(crate) fn asks_payment<L: Layout>(s: &State<L>, player: crate::ids::Seat) -> bool {
    s.profile()
        .asks_payment
        .is_some_and(|seat| seat == s.decider(player))
}

/// Whether `d`, a decision with one candidate, is still asked: a target of a spell its
/// player casts or an ability they activate, while [`Profile::asks_targets`] names them,
/// or a costed mode or payment even when only one is available to the human.
/// A triggered ability's lone target stays silent, as nothing can take it back
/// (see [CR 603.3d](https://yawgatog.com/resources/magic-rules/#R6033d)).
pub(crate) fn asks_lone<L: Layout>(profile: Profile, s: &State<L>, d: &Decision<L>) -> bool {
    (profile.taps_mana == Some(d.player)
        && (matches!(
            d.prompt.purpose,
            Purpose::Waterbend | Purpose::ReturnToHandCost
        ) || matches!(d.prompt.part, Part::CostedMode)))
        || (profile
            .asks_payment
            .is_some_and(|seat| seat == s.decider(d.player))
            && d.kind == DecisionKind::PaymentPlan
            && d.prompt.purpose == Purpose::Mana)
        || d.kind == DecisionKind::Target
            && profile.asks_targets == Some(d.player)
            && (matches!(s.pending(), Pending::Casting(c) if !c.triggered())
                // A lone retarget is already answered inside the resolution. A paused
                // lone target here belongs to a cast asking under this stop setting.
                || matches!(s.pending(), Pending::Resolving(_)))
}

/// Whether `d`, a target of a triggered ability its controller is putting on the stack, is
/// answered for them with its first candidate because no answer can matter: the ability does
/// nothing unless they pay a mana cost as it resolves ([`vellum_card::Ability::rests_on`],
/// "you may pay {1}{C}. If you do, ..."), and they can't pay it now. A player who can't pay is
/// never asked to (see [CR 118.3]): "A player can't pay a cost without having the necessary
/// resources to pay it fully." The target is still chosen, as the rules require (see
/// [CR 603.3d]), and the ability resolves doing nothing. Only a player the profile hides
/// pointless choices from is spared it ([`Profile::hides_pointless`],
/// [`Profile::quiet_pointless`]); full control and the exact stops ask. A game with a card that
/// the choice could make trigger ([`ability_targets_heard`]: ward, say) or that hears a crime
/// always asks, since there the choice can matter.
///
/// [CR 118.3]: https://yawgatog.com/resources/magic-rules/#R1183
/// [CR 603.3d]: https://yawgatog.com/resources/magic-rules/#R6033d
pub(crate) fn pointless_trigger_target<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    d: &Decision<L>,
) -> bool {
    if !matches!(d.kind, DecisionKind::Target | DecisionKind::TargetCount)
        || !matches!(s.pending(), Pending::Casting(c) if c.triggered())
    {
        return false;
    }
    let profile = s.profile();
    if !(profile.hides_pointless.contains(d.player) || profile.quiet_pointless == Some(d.player)) {
        return false;
    }
    let Some(cost) = s
        .stack()
        .last()
        .and_then(|entry| entry.ability_in(t))
        .and_then(vellum_card::Ability::rests_on)
    else {
        return false;
    };
    !t.listens_anywhere().hears(EventKind::Crime)
        && !ability_targets_heard::<L>(t)
        // A list too full to tell asks, as the rules do.
        && matches!(
            crate::mana::payable(s, t, d.player, cost, Bitboard::EMPTY, Paying::NOTHING),
            Ok(false)
        )
}

/// Whether a card of the game has a triggered ability that a triggered ability's target can
/// make trigger: "whenever this becomes the target of a spell or ability" (ward among them), or
/// one a continuous effect grants. One that hears only spells, as Reality Smasher's does, can't
/// trigger then (see [CR 603.2e]): "Some trigger events use the word 'becomes' ... These
/// trigger only at the time the named event happens".
///
/// [CR 603.2e]: https://yawgatog.com/resources/magic-rules/#R6032e
fn ability_targets_heard<L: Layout>(t: &GameTable) -> bool {
    if !t.listens_anywhere().hears(EventKind::Targeted) {
        return false;
    }
    if t.listens_granted().hears(EventKind::Targeted) {
        return true;
    }
    t.indices::<L::Card>().any(|card| {
        t.def(card)
            .faces
            .iter()
            .flat_map(|face| face.abilities)
            .filter_map(vellum_card::Ability::trigger)
            .any(|trigger| {
                matches!(
                    trigger.event,
                    TriggerEvent::BecomesTarget | TriggerEvent::BecomesTargetOfSpellOrAbility
                )
            })
    })
}

/// The smart stops (§15): "their own main phases, after attackers and after blockers are
/// declared, the opponent's end step, and whenever the stack is non-empty", with the steps
/// the player's `steps` name in place of those.
fn is_smart_stop<L: Layout>(s: &State<L>, player: Seat, steps: StepStops) -> bool {
    !s.stack().is_empty()
        || steps.stops_in(s.turn().step(), s.turn().active() == player, || {
            any_attacking(s)
        })
}

/// Where passing priority now takes the viewer, as the pass button says (decision D13).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NextStop {
    /// The top of the stack resolves.
    Resolve,
    /// Combat damage is dealt.
    CombatDamage,
    /// The viewer next gets priority, or declares attackers, in this step of the turn.
    Step(TurnStep, StepTarget),
    /// The turn ends.
    NextTurn,
}

/// Where passing priority now takes the viewer of `obs` under `stops`, if the other player
/// passes too: the resolution of the top of the stack; combat damage once blockers are
/// declared; under smart stops, the next step of the turn that is one of the viewer's `step_stops`
/// ([`is_smart_stop`]), counting the combat in which the viewer, as the active player, can
/// declare attackers; otherwise the next step.
pub fn next_stop<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    stops: Stops,
    step_stops: StepStops,
) -> NextStop {
    let s = obs.shown();
    if !s.stack().is_empty() {
        return NextStop::Resolve;
    }
    if combat_damage_is_next(s) {
        return NextStop::CombatDamage;
    }
    if stops != Stops::Smart {
        return s.later_steps(t.format()).next().map_or_else(
            || {
                NextStop::Step(
                    TurnStep::Untap,
                    StepTarget::Standard(StepPosition {
                        turn: s.turn().number() + 1,
                        ordinal: 1,
                    }),
                )
            },
            |(step, target)| NextStop::Step(step, target),
        );
    }
    next_step_stop(t, obs, step_stops, None)
}

/// Whether the next step is one in which combat damage is dealt: blockers are declared or
/// first-strike damage was dealt, a creature is still attacking, and no change to the turn puts
/// another step before the damage step.
fn combat_damage_is_next<L: Layout>(s: &State<L>) -> bool {
    any_attacking(s)
        && matches!(
            s.turn().step(),
            TurnStep::DeclareBlockers | TurnStep::FirstStrikeDamage
        )
        && (!s.has_turn_plan()
            || matches!(
                s.planned_next_step(),
                Some((TurnStep::FirstStrikeDamage | TurnStep::CombatDamage, false))
            ))
}

/// The next step of the turn after `after` that is one of the viewer's `steps` under the smart
/// stops with the stack empty, counting the combat in which the viewer, as the active player,
/// can declare attackers.
pub fn next_step_stop<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    steps: StepStops,
    after: Option<StepTarget>,
) -> NextStop {
    let s = obs.shown();
    let active = s.turn().active() == obs.viewer();
    let mut after = after;
    let mut attacking = any_attacking(s);
    for (step, target) in s.later_steps(t.format()) {
        let declares = step == TurnStep::BeginningOfCombat
            && active
            && combat::can_attack_in_later_combat(s, t);
        if step == TurnStep::BeginningOfCombat {
            attacking = declares;
        }
        if after.is_some() {
            if after == Some(target) {
                after = None;
            }
            continue;
        }
        if declares || steps.stops_in(step, active, || attacking) {
            return NextStop::Step(step, target);
        }
    }
    NextStop::NextTurn
}

/// Whether the defending player in the position `obs` shows has a creature that can block
/// now, so that declaring blockers would be a decision of theirs.
pub fn can_declare_blockers<L: Layout>(obs: Observation<'_, L>, t: &GameTable) -> bool {
    combat::can_declare_blockers(obs.shown(), t)
}

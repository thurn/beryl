//! Whether one triggered ability fires on one classified event, and with what object, player
//! and amount ([`fires`]).
//!
//! Implements: none. The trigger module declares the rules of trigger events (CR 603.2).

use vellum_kernel::Number as _;
use vellum_kernel::listener::{CastTrigger, ClassifiedTrigger, EntersTrigger, TargetedTrigger};

use super::subject::MatchSubject;
use super::{attack, begins, blocked, cast_number, counters, damage, graveyard};
use crate::card::{CastingKinds, Castings, Trigger, Words};
use crate::filter::is_for;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::Layout;
use crate::replacement::event::{MatchedEvent, Reason};
use crate::state::TriggeredAbility;
use crate::state::{AbilityRef, ObjectRef, State, TriggerInfo};
use crate::table::{Capability, GameTable};

/// Whether a trigger of a source controlled by `you` fires on `e`, an event of the kind it
/// listens to, and with what: the event's object if it is the trigger's subject, the
/// event's player if the trigger is for them, and an amount. A trigger of the spell being
/// cast also keeps its source's paid costs in `of`.
///
/// Each kind of event says what it is about, and the subject and the players are read the
/// same way for every one ([`MatchSubject`], [`is_for`]). The card table has refused
/// every trigger this would not match ([`vellum_kernel::listener::listens_to`]).
#[allow(clippy::too_many_lines)]
pub(super) fn fires<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    trigger: &Trigger,
    of: &mut AbilityRef<L, TriggeredAbility>,
    e: &MatchedEvent<L>,
    words: Option<Words>,
) -> Result<Option<TriggerInfo<L>>, Full> {
    let Ok(classified) = ClassifiedTrigger::classify(trigger.event) else {
        return Ok(None);
    };
    // An "enters or transforms into" ability is indexed under entries and also matched
    // against a transform.
    debug_assert!(
        classified.kind() == e.kind()
            || matches!(
                (classified, e),
                (
                    ClassifiedTrigger::Enters(EntersTrigger::EntersOrTransforms),
                    MatchedEvent::Transformed { .. }
                )
            )
    );
    let this = of.source.map(|r| r.slot);
    let you = of.controller.seat();
    let info = |object: Option<ObjectRef<L>>, player: Seat, amount: L::Count| {
        TriggerInfo::new(object, player, amount)
    };
    let whose = |player: Seat| is_for(&trigger.whose, player, you);
    let words = || words.unwrap_or_else(|| this.map_or(Words::NONE, |slot| s.words_of(slot)));
    let subject = MatchSubject {
        state: s,
        table: t,
        subject: &trigger.subject,
        source: this,
        controller: you,
    };
    Ok(match *e {
        MatchedEvent::ClassLevel { object, level } => {
            let ClassifiedTrigger::ClassLevel(wanted) = classified else {
                return Ok(None);
            };
            (wanted == level && subject.matches(object, words))
                .then(|| info(Some(object), you, level.into()))
        }
        // The amount is the monstrosity's N, the X of the ability (see CR 701.37c).
        MatchedEvent::BecomesMonstrous { object, count } => {
            let ClassifiedTrigger::BecomesMonstrous = classified else {
                return Ok(None);
            };
            subject
                .matches(object, words)
                .then(|| info(Some(object), you, count))
        }
        MatchedEvent::Enters { object, reason, .. } => {
            let ClassifiedTrigger::Enters(kind) = classified else {
                return Ok(None);
            };
            match kind {
                // A land played (see CR 305.1), never one put onto the battlefield (see CR 305.4).
                EntersTrigger::PlaysLand => {
                    let player = s.controller(object.slot);
                    (reason == Reason::Play && whose(player) && subject.matches(object, words))
                        .then(|| info(Some(object), player, L::Count::ZERO))
                }
                // The amount is the X its spell was cast with
                // ([CR 107.3m](https://yawgatog.com/resources/magic-rules/#R1073m)): "If an object's
                // enters-the-battlefield triggered ability ... refers to X, and the spell that became
                // that object as it resolved had a value of X chosen for any of its costs, the value
                // of X for that ability is the same as the value of X for that spell".
                EntersTrigger::Enters | EntersTrigger::EntersOrTransforms => subject
                    .matches(object, words)
                    .then(|| info(Some(object), you, s.x_of(object.slot))),
                // Triggers are matched as the move finishes, before anything else can tap or untap
                // the permanent, so whether it is tapped now is whether it entered tapped (CR 603.2).
                EntersTrigger::EntersUntapped => (!s.object(object.slot).is_tapped()
                    && subject.matches(object, words))
                .then(|| info(Some(object), you, s.x_of(object.slot))),
            }
        }
        MatchedEvent::Attack { player, attackers } => {
            let ClassifiedTrigger::Attack(kind) = classified else {
                return Ok(None);
            };
            attack::attack_trigger(&subject, trigger, kind, you, player, attackers, words)?
        }
        MatchedEvent::Block { blocker } => {
            let ClassifiedTrigger::Block = classified else {
                return Ok(None);
            };
            subject
                .matches(blocker, words)
                .then(|| info(Some(blocker), you, L::Count::ZERO))
        }
        MatchedEvent::Damage {
            source,
            to,
            amount,
            combat,
        } => {
            let ClassifiedTrigger::Damage(kind) = classified else {
                return Ok(None);
            };
            let dealt = damage::Dealt {
                source,
                to,
                amount,
                combat,
            };
            damage::source_side(s, &subject, &trigger.whose, you, kind, dealt, words)
        }
        MatchedEvent::DealtDamage {
            source,
            to,
            amount,
            combat,
        } => {
            let ClassifiedTrigger::DealtDamage {
                to: taker,
                combat: combat_only,
            } = classified
            else {
                return Ok(None);
            };
            let dealt = damage::Dealt {
                source,
                to,
                amount,
                combat,
            };
            damage::recipient_side(
                s,
                &subject,
                &trigger.whose,
                you,
                taker,
                combat_only,
                dealt,
                words,
            )
        }
        MatchedEvent::DesignationTaken {
            player,
            designation,
        } => {
            let ClassifiedTrigger::DesignationTaken(wanted) = classified else {
                return Ok(None);
            };
            (wanted == designation && whose(player)).then(|| info(None, player, L::Count::ZERO))
        }
        MatchedEvent::CombatDamageBatch {
            controller,
            player,
            sources,
        } => {
            let ClassifiedTrigger::CombatDamageBatch = classified else {
                return Ok(None);
            };
            if !whose(player) {
                return Ok(None);
            }
            let dealing = subject.count(sources, &words());
            if dealing > 0 {
                let count = i64::try_from(dealing)
                    .ok()
                    .and_then(L::Count::try_from_i64)
                    .ok_or(Full::here())?;
                Some(info(None, controller, count))
            } else {
                None
            }
        }
        // The face with the ability is the face up now, as the listeners were found by it.
        MatchedEvent::Transformed { object } => {
            let (ClassifiedTrigger::Transformed
            | ClassifiedTrigger::Enters(EntersTrigger::EntersOrTransforms)) = classified
            else {
                return Ok(None);
            };
            subject
                .matches(object, words)
                .then(|| info(Some(object), you, L::Count::ZERO))
        }
        MatchedEvent::TurnedFaceUp { object } => {
            let ClassifiedTrigger::TurnedFaceUp = classified else {
                return Ok(None);
            };
            subject
                .matches(object, words)
                .then(|| info(Some(object), you, L::Count::ZERO))
        }
        MatchedEvent::Step { step, active } => {
            let ClassifiedTrigger::Step(kind) = classified else {
                return Ok(None);
            };
            if !begins(kind, step, || s.current_step_is_first()) {
                return Ok(None);
            }
            // See CR 303.4b: "The object or player an Aura is attached to is called enchanted."
            let matches = if trigger.whose == vellum_card::Players::Enchanted {
                this.and_then(|slot| s.object(slot).enchanted_player()) == Some(active)
            } else {
                whose(active)
            };
            matches.then(|| info(None, active, L::Count::ZERO))
        }
        MatchedEvent::Tokens { controller, tokens } => {
            let ClassifiedTrigger::Tokens = classified else {
                return Ok(None);
            };
            if !whose(controller) {
                return Ok(None);
            }
            let matching = subject.count(tokens, &words());
            if matching > 0 {
                let count = i64::try_from(matching)
                    .ok()
                    .and_then(L::Count::try_from_i64)
                    .ok_or(Full::here())?;
                Some(info(None, controller, count))
            } else {
                None
            }
        }
        MatchedEvent::Cast {
            spell,
            controller,
            costs,
            from,
            replicates,
        } => {
            let ClassifiedTrigger::Cast(kind) = classified else {
                return Ok(None);
            };
            let from_matches = match kind {
                CastTrigger::Casts => true,
                CastTrigger::CastsFrom(origin) => origin == from,
            };
            if !from_matches || !whose(controller) {
                return Ok(None);
            }
            let matches = if t.can(Capability::ManaValueAmount) {
                subject.matches_cast(spell, words)?
            } else {
                subject.matches(spell, words)
            };
            if matches && cast_number::matches(s, controller, trigger.cast_number) {
                if of.source == Some(spell)
                    && let Some(paid) = paid_kinds(t, of, costs)
                {
                    of.controller = of.controller.with_cast_costs(paid);
                }
                let amount = if t.can_either(Capability::SpellsCast, Capability::Replicate) {
                    crate::casting::cast_amount(s, t, of, spell, replicates)?
                } else {
                    L::Count::ZERO
                };
                let info = info(Some(spell), controller, amount);
                Some(if !replicates.is_zero() && of.source == Some(spell) {
                    info.with_replicate_paid()
                } else {
                    info
                })
            } else {
                None
            }
        }
        MatchedEvent::Discard { object, .. } => {
            let ClassifiedTrigger::Discard = classified else {
                return Ok(None);
            };
            let discarder = s.object(object.slot).owner();
            discarder
                .filter(|&discarder| whose(discarder) && subject.matches(object, words))
                .map(|discarder| info(Some(object), discarder, L::Count::ZERO))
        }
        MatchedEvent::PutIntoGraveyard { object, from, .. } => {
            let ClassifiedTrigger::PutIntoGraveyard { from: wanted } = classified else {
                return Ok(None);
            };
            if trigger.batched || !wanted.is_none_or(|zone| zone == from) {
                return Ok(None);
            }
            graveyard::arrival(s, object, &trigger.whose, &subject, words)
        }
        MatchedEvent::LeavesGraveyard { object, .. } => {
            let ClassifiedTrigger::LeavesGraveyard = classified else {
                return Ok(None);
            };
            graveyard::owner(s, object, you, true)
                .filter(|&owner| {
                    whose(owner)
                        && !s.object(object.slot).is_token()
                        && subject.matches(object, words)
                })
                .map(|owner| info(Some(object), owner, L::Count::ZERO))
        }
        MatchedEvent::Draw { player, .. } => {
            let ClassifiedTrigger::Draw(_) = classified else {
                return Ok(None);
            };
            whose(player).then(|| info(None, player, L::Count::ZERO))
        }
        MatchedEvent::Targeted {
            object,
            controller,
            spell,
            place,
        } => {
            let ClassifiedTrigger::Targeted(kind) = classified else {
                return Ok(None);
            };
            if !whose(controller) || !subject.matches(object, words) {
                return Ok(None);
            }
            let zero = L::Count::ZERO;
            match (kind, spell) {
                (TargetedTrigger::BecomesTarget, _) => Some(info(Some(object), controller, zero)),
                (TargetedTrigger::BecomesTargetOfSpell, None) => None,
                (_, Some(spell)) => Some(info(Some(spell), controller, zero)),
                // An ability is no object: the trigger records its place on the stack.
                (TargetedTrigger::BecomesTargetOfSpellOrAbility, None) => {
                    Some(info(None, controller, zero).with_stack_entry(place.into()))
                }
            }
        }
        MatchedEvent::Mutated { object, controller } => {
            let ClassifiedTrigger::Mutated = classified else {
                return Ok(None);
            };
            (whose(controller) && subject.matches(object, words))
                .then(|| info(Some(object), controller, L::Count::ZERO))
        }
        MatchedEvent::Blocked {
            attacker,
            blocker,
            first_for_attacker,
            first_for_blocker,
        } => {
            let ClassifiedTrigger::Blocked(kind) = classified else {
                return Ok(None);
            };
            let pair = blocked::Pair {
                attacker,
                blocker,
                first_for_attacker,
                first_for_blocker,
            };
            blocked::blocked(&subject, kind, pair, words)
        }
        MatchedEvent::CountersRemoved { object, kind, .. } => {
            let ClassifiedTrigger::CountersRemoved(wanted) = classified else {
                return Ok(None);
            };
            blocked::last_counter(&subject, wanted, object, kind, words)
        }
        // A permanent the subject accepts as it is now, just after it turned: a creature that
        // stopped being a Dwarf before it became tapped does not trigger "whenever a Dwarf you
        // control becomes tapped". The player is its controller.
        MatchedEvent::Tapped { object } | MatchedEvent::Untapped { object } => {
            let ((ClassifiedTrigger::Tapped, MatchedEvent::Tapped { .. })
            | (ClassifiedTrigger::Untapped, MatchedEvent::Untapped { .. })) = (classified, e)
            else {
                return Ok(None);
            };
            subject
                .matches(object, words)
                .then(|| info(Some(object), s.controller(object.slot), L::Count::ZERO))
        }
        MatchedEvent::Crime { player } => {
            let ClassifiedTrigger::Crime = classified else {
                return Ok(None);
            };
            whose(player).then(|| info(None, player, L::Count::ZERO))
        }
        // The player the Ring tempted.
        MatchedEvent::RingTempted { player } => {
            let ClassifiedTrigger::RingTempted = classified else {
                return Ok(None);
            };
            whose(player).then(|| info(None, player, L::Count::ZERO))
        }
        // A spell cast, or a copy of one put on the stack (see CR 707.10), which its
        // controller copied.
        MatchedEvent::Copied {
            spell, controller, ..
        } => {
            let ClassifiedTrigger::CastOrCopy = classified else {
                return Ok(None);
            };
            (whose(controller) && subject.matches(spell, words))
                .then(|| info(Some(spell), controller, L::Count::ZERO))
        }
        // A player who gains 0 life has no life gain event (see CR 119.9).
        MatchedEvent::LifeGained { player, amount } => {
            let ClassifiedTrigger::LifeGained = classified else {
                return Ok(None);
            };
            if !whose(player) || amount <= L::Life::ZERO {
                return Ok(None);
            }
            // More life than the trigger's amount holds continues the game in `Large`.
            let amount = amount.to_layout::<L::Count>().ok_or_else(Full::here)?;
            Some(info(None, player, amount))
        }
        // A player who loses 0 life has no life loss event, as one who gains 0 has no life gain
        // event (see CR 119.9).
        MatchedEvent::LifeLost { player, amount } => {
            let ClassifiedTrigger::LifeLost = classified else {
                return Ok(None);
            };
            if !whose(player) || amount <= L::Life::ZERO {
                return Ok(None);
            }
            // More life than the trigger's amount holds continues the game in `Large`.
            let amount = amount.to_layout::<L::Count>().ok_or_else(Full::here)?;
            Some(info(None, player, amount))
        }
        MatchedEvent::CountersPut {
            object,
            kind,
            count,
        } => {
            let ClassifiedTrigger::CountersPut(wanted) = classified else {
                return Ok(None);
            };
            counters::put(&subject, wanted, object, kind, count, words)
        }
        // The cycled card where it now is, the cycler, and the X paid in the cycling cost (see
        // CR 702.29c). "This card" is the card's own ability, found where the card went.
        MatchedEvent::Cycled { player, card, x } => {
            let ClassifiedTrigger::Cycled = classified else {
                return Ok(None);
            };
            (whose(player) && subject.matches(card, words)).then(|| info(Some(card), player, x))
        }
    })
}

/// Whether a triggered ability that triggers only once each turn
/// ([`crate::card::Ability::triggers_once_each_turn`]) may trigger now, recording that it has
/// if so: its source has not had it trigger this turn. The record is the one an activated
/// ability's "Activate only once each turn" keeps, which the turn clears. An ability with no
/// source object has nothing to keep it on and always triggers. Asked only in a game whose
/// table has [`Capability::AbilityUsedThisTurn`], which such an ability sets.
///
/// No rule defines the sentence; speed's ability uses it (see [CR 702.179d]): "This ability
/// triggers only once each turn."
///
/// [CR 702.179d]: https://yawgatog.com/resources/magic-rules/#R702179d
#[cold]
#[inline(never)]
pub(super) fn first_this_turn<L: Layout>(
    s: &mut State<L>,
    of: &AbilityRef<L, TriggeredAbility>,
) -> Result<bool, Full> {
    let Some(source) = of.source.filter(|&source| s.is_current(source)) else {
        return Ok(true);
    };
    let ability = of.ability.number();
    if s.ability_used_this_turn(source.slot, ability) {
        return Ok(false);
    }
    s.mark_ability_used(source.slot, ability)?;
    Ok(true)
}

/// Reads the source spell's paid costs for the intervening condition (see [CR 603.4]).
/// The trigger retains the costs in case the spell leaves the stack before the trigger
/// resolves (see [CR 608.2h]): "the effect uses the object's last known information."
///
/// [CR 603.4]: https://yawgatog.com/resources/magic-rules/#R6034
/// [CR 608.2h]: https://yawgatog.com/resources/magic-rules/#R6082h
#[allow(
    clippy::disallowed_methods,
    reason = "reads the casting options printed on the face the source spell was cast as"
)]
fn paid_kinds<L: Layout>(
    t: &GameTable,
    of: &AbilityRef<L, TriggeredAbility>,
    costs: Castings,
) -> Option<CastingKinds> {
    let face = t.def(of.card).face(of.face);
    // With neither printed options nor a granted cost, no condition can read a paid cost.
    if face.casting.is_empty() && costs.is_empty() {
        return None;
    }
    Some(costs.kinds(face))
}

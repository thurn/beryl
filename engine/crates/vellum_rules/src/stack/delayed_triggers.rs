//! Delayed triggered abilities
//! ([CR 603.7](https://yawgatog.com/resources/magic-rules/#R6037)), and the reflexive ones
//! that follow their rules
//! ([CR 603.12](https://yawgatog.com/resources/magic-rules/#R60312)).
//!
//! Implements: CR 603.7, CR 603.12

use std::num::NonZeroU16;

use vellum_card::{Amount, Condition, Objects};

use crate::bitboard::Bitboard;
use crate::card::{AbilityIx, TriggerEvent};
use crate::continuous::layers;
use crate::filter::is_for;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use crate::resolution::Resolution;
use crate::stack::trigger;
use crate::state::{
    AbilityRef, DelayedTrigger, Duration, PendingTrigger, State, TriggerInfo, TriggeredAbility,
    TurnStep, Zone,
};
use crate::table::GameTable;

/// The delayed ability and its source as the spell or ability that creates it resolves
/// (see CR 603.7d and CR 603.7e).
pub fn source<L: Layout>(
    resolution: &Resolution<'_, L>,
    ability: AbilityIx,
) -> AbilityRef<L, TriggeredAbility> {
    source_of(resolution, TriggeredAbility::own(ability))
}

/// [`source`] for a delayed ability no face lists, as earthbend's.
pub(crate) fn source_of<L: Layout>(
    resolution: &Resolution<'_, L>,
    ability: TriggeredAbility,
) -> AbilityRef<L, TriggeredAbility> {
    let entry = &resolution.entry;
    AbilityRef {
        source: entry.object(),
        // Text spliced onto a spell is its own card's, and so are its abilities (see CR 702.47c).
        card: resolution.text_of.map_or(entry.card(), |(card, _)| card),
        face: resolution.text_of.map_or(entry.face(), |(_, face)| face),
        ability,
        controller: entry.controller().into(),
    }
}

/// Drops unfired abilities whose stated turn has ended.
/// Under [CR 603.7b]: "A delayed triggered ability will trigger only once—the next time its
/// trigger event occurs—unless it has a stated duration, such as “this turn.”"
///
/// [CR 603.7b]: https://yawgatog.com/resources/magic-rules/#R6037b
pub(crate) fn end_turn<L: Layout>(s: &mut State<L>) {
    let ending = s.turn().number();
    s.retain_delayed(|d| d.turn.is_none_or(|turn| turn.get() > ending));
}

/// [`Effect::Delay`](vellum_card::Effect::Delay): "[When], [effect]", said by a resolving
/// spell or ability
/// ([CR 603.7a](https://yawgatog.com/resources/magic-rules/#R6037a)): "Delayed triggered
/// abilities are created during the resolution of spells or abilities". The number it
/// carries is settled now
/// (see [CR 608.2h](https://yawgatog.com/resources/magic-rules/#R6082h)): "the answer is
/// determined only once, when the effect is applied." So are the
/// objects the expression names, as they are now. An object an instruction before moved
/// is the new object it became
/// (see [CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007)): "An object that moves
/// from one zone to another becomes a new object". It acts on nothing, so its outcome is
/// nothing.
#[cold]
#[inline(never)]
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    ability: AbilityIx,
    carrying: Option<Amount>,
    object: Option<Objects>,
) -> Result<Outcome<L>, Full> {
    let amount = carrying.map_or(Ok(L::Count::default()), |carrying| {
        run.scene().amount(carrying)
    })?;
    let objects = object.map_or(Bitboard::EMPTY, |objects| run.scene().objects(objects));
    // "That creature" names what the instruction before acted on. If it acted on nothing there is
    // nothing the delayed ability could do later (see CR 603.7: "An effect may create a delayed
    // triggered ability that can do something at a later time."), so none is created:
    // "Sacrifice that creature at the beginning of the next end step" after no creature was put
    // onto the battlefield. A delay that names its object some other way, as Animate Dead's
    // does, is created whatever the object turns out to be.
    if object == Some(Objects::Those) && objects == Bitboard::EMPTY {
        return Ok(Outcome::NOTHING);
    }
    let (game, resolution) = run.resolving();
    let of = source(resolution, ability);
    // See CR 614.10a: "Anything scheduled for the “next” occurrence of something waits for
    // the first occurrence that isn’t skipped." Only a turn that actually begins gets a number.
    let turn = trigger::ability(game.table, &of)
        .trigger()
        .filter(|trigger| trigger.next_turn)
        .and_then(|_| NonZeroU16::new(game.state.turn().number() + 1));
    game.state.delay_trigger(of, amount, objects, turn)?;
    Ok(Outcome::NOTHING)
}

/// [`Effect::GrantTrigger`](vellum_card::Effect::GrantTrigger): "Until [duration], whenever
/// [event], [effect]", said by a resolving spell or ability: a delayed triggered ability with a
/// stated duration ([CR 603.7b]): "A delayed triggered ability will trigger only once—the next
/// time its trigger event occurs—unless it has a stated duration, such as “this turn.”" It
/// waits in the delayed-trigger store with no expiry of its own: it triggers on every event its
/// trigger matches (`trigger::delayed`), and [`expire`] removes it as its duration ends. It acts
/// on nothing, so its outcome is nothing.
///
/// [CR 603.7b]: https://yawgatog.com/resources/magic-rules/#R6037b
#[cold]
#[inline(never)]
pub(crate) fn grant<L: Layout>(
    run: &mut Run<'_, '_, L>,
    ability: AbilityIx,
) -> Result<Outcome<L>, Full> {
    let (game, resolution) = run.resolving();
    let of = source(resolution, ability);
    game.state
        .delay_trigger(of, L::Count::default(), Bitboard::EMPTY, None)?;
    Ok(Outcome::NOTHING)
}

/// Removes the delayed abilities whose stated duration ([`Trigger::until`]) is `ended`, as the
/// continuous effects of that duration end ([`State::expire`]): "until end of turn" in the
/// cleanup step, and "until your next turn" as the next turn of the ability's controller
/// begins (see CR 603.7b, and see CR 611.2a).
///
/// [`Trigger::until`]: vellum_card::Trigger::until
#[cold]
#[inline(never)]
pub(crate) fn expire<L: Layout>(s: &mut State<L>, t: &GameTable, ended: Duration) {
    s.retain_delayed(|d| {
        let Some(until) = trigger::ability(t, &d.of).trigger().and_then(|t| t.until) else {
            return true;
        };
        let lasts = match until {
            vellum_card::Duration::EndOfTurn => Duration::EndOfTurn,
            vellum_card::Duration::UntilYourNextTurn => {
                Duration::UntilYourNextTurn(d.of.controller.seat())
            }
            vellum_card::Duration::Indefinite => Duration::Indefinite,
            // The definition check refuses it until suspend's haste is built.
            duration @ (vellum_card::Duration::WhileControlled
            | vellum_card::Duration::WhileAttached) => crate::interpret::no_primitive(&duration),
        };
        lasts != ended
    });
}

/// [`Effect::Reflexive`](vellum_card::Effect::Reflexive): "When [something happens] this way,
/// [effect]", said by a resolving spell or ability: a reflexive triggered ability
/// ([CR 603.12]): "These reflexive triggered abilities follow the rules for delayed triggered
/// abilities (see rule 603.7), except that they're checked immediately after being created and
/// trigger based on whether the trigger event or events occurred earlier during the resolution
/// of the spell or ability that created them." So its condition is read now, of what the
/// instructions before did, and if it holds the ability waits at once with the other triggers,
/// with the controller and source a delayed ability has (CR 603.7d, CR 603.7e). It is put on
/// the stack the next time a player would receive priority and chooses its targets then, and
/// one with no legal target is removed from the stack (see [CR 603.3d]): "If a choice is required
/// when the triggered ability goes on the stack but no legal choices can be made for it ...
/// the ability is simply removed from the stack." The number it carries, as "up to that many
/// target creatures" reads it, is settled now, like a delayed ability's (see [CR 608.2h]):
/// "the answer is determined only once, when the effect is applied." It acts on nothing, so
/// its outcome is nothing.
///
/// [CR 603.12]: https://yawgatog.com/resources/magic-rules/#R60312
/// [CR 603.3d]: https://yawgatog.com/resources/magic-rules/#R6033d
/// [CR 608.2h]: https://yawgatog.com/resources/magic-rules/#R6082h
#[cold]
#[inline(never)]
pub(crate) fn reflexive<L: Layout>(
    run: &mut Run<'_, '_, L>,
    condition: Option<Condition>,
    ability: AbilityIx,
    carrying: Option<&'static Amount>,
) -> Result<Outcome<L>, Full> {
    let (game, resolution) = run.resolving();
    let of = source(resolution, ability);
    if condition.is_some() || trigger::ability(game.table, &of).condition().is_some() {
        // The conditions read the layers, which the instructions before (an exile out of a
        // graveyard that a permanent reads, say) may have made stale, so they are brought up
        // to date first, as `Run::remember` does before it reads a controller.
        layers::refresh(game.state, game.table, game.sink)?;
    }
    let occurrences = match condition {
        // A condition naming what the previous instruction acted on describes an event for
        // each matching object. Token-creation replacements can change that set or its size.
        Some(Condition::Is(Objects::Those, filter)) => {
            let matching = run
                .scene()
                .objects(Objects::Matching(&Objects::Those, filter));
            run.state().count_objects(matching)
        }
        Some(condition) => u64::from(run.scene().try_holds(&condition)?),
        None => 1,
    };
    let info = match carrying {
        Some(carrying) if occurrences > 0 => TriggerInfo {
            amount: run.scene().amount(*carrying)?,
            ..TriggerInfo::default()
        },
        _ => TriggerInfo::default(),
    };
    let game = run.game();
    for _ in 0..occurrences {
        let reflexive = PendingTrigger {
            of,
            info,
            words: None,
            batch: Default::default(),
        };
        // See CR 603.4: "The ability triggers only if it is; otherwise it does nothing."
        // The intervening condition belongs to the reflexive ability itself.
        trigger::enqueue(game.state, game.table, reflexive)?;
    }
    Ok(Outcome::NOTHING)
}

/// Fires the delayed triggers that wait for their own source to leave the battlefield, of the
/// permanents of one event about to leave it: each once ([CR 603.7b]): "A delayed triggered
/// ability will trigger only once—the next time its trigger event occurs". It keeps the object
/// it carries.
///
/// It also fires or ends earthbend's (see [CR 701.66a]): "When that land dies or is put into
/// exile, return it to the battlefield tapped under your control." Each of a land's fires as it
/// goes to a graveyard or exile, and carries the card the land becomes there, which the
/// ability can find (see [CR 400.7e]): "Abilities that trigger when an object moves from one
/// zone to another ... can find the new object that it became in the zone it moved to when the
/// ability triggered, if that zone is a public zone." If that card moves on before the ability
/// resolves, or is a token that ceases to exist, the ability finds nothing (see CR 603.7c).
/// A land going anywhere else never triggers it, so the ability ends with it.
///
/// [CR 603.7b]: https://yawgatog.com/resources/magic-rules/#R6037b
/// [CR 701.66a]: https://yawgatog.com/resources/magic-rules/#R70166a
/// [CR 400.7e]: https://yawgatog.com/resources/magic-rules/#R4007e
#[cold]
#[inline(never)]
pub(crate) fn fire_on_leaving<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    leaving: impl Iterator<Item = (L::Slot, Zone)>,
) -> Result<(), Full> {
    for (left, to) in leaving {
        let object = s.object_ref(left);
        let earthbent =
            |d: &DelayedTrigger<L>| d.of.ability.is_earthbend() && d.info.object == Some(object);
        if matches!(to, Zone::Graveyard | Zone::Exile) {
            let card = s.moved_ref(left);
            s.fire_delayed_with(|d| {
                earthbent(d).then_some(TriggerInfo {
                    object: Some(card),
                    ..d.info
                })
            })?;
        } else {
            s.retain_delayed(|d| !earthbent(d));
        }
        s.fire_delayed(|d| {
            d.of.source == Some(object)
                && !d.of.ability.is_earthbend()
                && trigger::ability(t, &d.of)
                    .trigger()
                    .is_some_and(|trigger| trigger.is_this(TriggerEvent::Leaves))
        })?;
    }
    Ok(())
}

/// Fires the delayed triggers waiting for this step, each once (see [CR 603.7b]).
/// Each step occurrence has its own beginning event. A trigger created during one
/// occurrence can fire at the next occurrence of the same step.
///
/// [CR 603.7b]: https://yawgatog.com/resources/magic-rules/#R6037b
pub(crate) fn fire_step<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    step: TurnStep,
    active: Seat,
) -> Result<(), Full> {
    let turn = s.turn().number();
    s.fire_delayed(|d| match trigger::ability(t, &d.of).trigger() {
        Some(trigger) if trigger.delayed => {
            d.turn.is_none_or(|due| turn == due.get())
                && matches!(
                    vellum_kernel::listener::ClassifiedTrigger::classify(trigger.event),
                    Ok(vellum_kernel::listener::ClassifiedTrigger::Step(kind))
                        if trigger::begins(kind, step, || false)
                )
                && is_for(&trigger.whose, active, d.of.controller.seat())
        }
        _ => unreachable!("a delayed trigger's ability is a delayed one"),
    })
}

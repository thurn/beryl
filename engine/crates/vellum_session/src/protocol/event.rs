//! The game events a view carries, built from the engine's events.

use super::{
    GameEvent, ObjectId, ObjectView, StackItem, TargetRef, ZoneName, side, slots, stack_item,
    stack_item_cast,
};
use crate::protocol::SeenCard;
use crate::script::{AffectTone, Copied, Heard, Move, Said, Subject};
use vellum_engine::event::{Event, Impact, Recipient};
use vellum_engine::stacks::TokenMultiplicity as _;
use vellum_engine::state::{self, StackEntry};
use vellum_engine::{GameTable, Layout, Observation, SlotId, SlotPlace};

/// What damage was dealt to, as the viewer names it.
pub(super) fn recipient<L: Layout>(obs: Observation<'_, L>, to: Recipient<L>) -> TargetRef {
    match to {
        Recipient::Player(player) => TargetRef::Player {
            player: side(obs, player),
        },
        Recipient::Permanent(o) => TargetRef::Object {
            slot: ObjectId(o.slot.num()),
        },
    }
}

/// An [`Event::Ability`] as the viewer of `obs` is told it: as the stack showed it.
fn ability_event<L: Layout>(t: &GameTable, obs: Observation<'_, L>, e: &Event<L>) -> GameEvent {
    let Event::Ability { entry } = e else {
        unreachable!("an ability's event");
    };
    GameEvent::Ability {
        item: stack_item(t, obs, entry),
        loyalty: entry.ability_in(t).and_then(|a| a.cost().loyalty_change()),
    }
}

/// The spell an [`Event::Cast`] put on the stack, as the stack showed it then. Its card is
/// public on the stack ([CR 601.2a](https://yawgatog.com/resources/magic-rules/#R6012a): "a
/// player first moves that card ... from where it is to the stack"), and `obs` names it while
/// it stays public.
fn cast_item<L: Layout>(t: &GameTable, obs: Observation<'_, L>, e: &Event<L>) -> StackItem {
    let Event::Cast {
        spell,
        controller,
        targets,
        x,
        costs,
        flashback,
        ..
    } = e.clone()
    else {
        unreachable!("a cast's event");
    };
    // A spell gone back to a hidden zone since (bounced to its owner's hand) keeps its slot,
    // its targets and X; the costs its card was cast with are its card's to say.
    let (card, face, costs) = match obs.card(spell.slot) {
        Some(card) => (card, obs.object(spell.slot).face(), costs),
        None => Default::default(),
    };
    let entry = StackEntry {
        item: state::StackItem::Spell {
            object: spell,
            controller,
            card,
            face,
            costs,
        },
        targets,
        x,
        words: state::AS_PRINTED,
        spent: Default::default(),
        batch: Default::default(),
    };
    stack_item_cast(t, obs, &entry, flashback && obs.card(spell.slot).is_some())
}

/// The [`GameEvent::CommanderDamage`] that follows the [`GameEvent::Damage`] of `e`, when `e` is
/// combat damage to a player from a commander ([CR 903.10a]).
///
/// [CR 903.10a]: https://yawgatog.com/resources/magic-rules/#R90310a
fn commander_hit<L: Layout>(obs: Observation<'_, L>, e: &Event<L>) -> Option<GameEvent> {
    let &Event::Damage {
        source,
        to: Recipient::Player(player),
        amount,
        combat: true,
    } = e
    else {
        return None;
    };
    obs.is_commander(source.slot)
        .then(|| GameEvent::CommanderDamage {
            player: side(obs, player),
            from: ObjectId(source.slot.num()),
            amount: vellum_engine::UnsignedNumber::to_u64(amount),
        })
}

/// An [`Event::CountersAdded`] or [`Event::CountersRemoved`] as the viewer is told it.
fn counters_event<L: Layout>(e: &Event<L>) -> GameEvent {
    match *e {
        Event::CountersAdded {
            object,
            kind,
            amount,
            amass,
        } => GameEvent::CountersAdded {
            slot: ObjectId(object.slot.num()),
            counter: kind.into(),
            amount: vellum_engine::UnsignedNumber::to_u64(amount),
            amass,
        },
        Event::CountersRemoved {
            object,
            kind,
            amount,
        } => GameEvent::CountersRemoved {
            slot: ObjectId(object.slot.num()),
            counter: kind.into(),
            amount: vellum_engine::UnsignedNumber::to_u64(amount),
        },
        _ => unreachable!("a counters event"),
    }
}

/// An [`Event::Mana`] as the viewer of `obs` is told it: who made it, from what, all public
/// ([CR 605.3b](https://yawgatog.com/resources/magic-rules/#R6053b): a mana ability
/// "resolves immediately after it is activated", in view of both players).
fn mana_event<L: Layout>(obs: Observation<'_, L>, e: &Event<L>) -> GameEvent {
    let &Event::Mana {
        player,
        source,
        color,
        amount,
        ..
    } = e
    else {
        unreachable!("a mana event")
    };
    GameEvent::Mana {
        player: side(obs, player),
        source: source.map(|o| ObjectId(o.slot.num())),
        color: color.into(),
        amount: vellum_engine::UnsignedNumber::to_u64(amount),
    }
}

fn block_event<L: Layout>(obs: Observation<'_, L>, e: &Event<L>) -> GameEvent {
    let Event::Block {
        player,
        blocker,
        attacker,
    } = *e
    else {
        unreachable!("a block")
    };
    GameEvent::Block {
        player: side(obs, player),
        blocker: ObjectId(blocker.slot.num()),
        attacker: ObjectId(attacker.slot.num()),
    }
}

fn library_event<L: Layout>(obs: Observation<'_, L>, e: &Event<L>) -> GameEvent {
    let side = |p| side(obs, p);
    match *e {
        Event::Draw { player, cards } => GameEvent::Draw {
            player: side(player),
            cards: vellum_engine::UnsignedNumber::to_u64(cards),
            slots: None,
        },
        Event::Scry {
            player,
            top,
            bottom,
        } => GameEvent::Scry {
            player: side(player),
            top: u32::try_from(vellum_engine::Number::to_i64(top)).unwrap_or(u32::MAX),
            bottom: u32::try_from(vellum_engine::Number::to_i64(bottom)).unwrap_or(u32::MAX),
        },
        Event::Surveil {
            player,
            top,
            graveyard,
        } => GameEvent::Surveil {
            player: side(player),
            top: u32::try_from(vellum_engine::Number::to_i64(top)).unwrap_or(u32::MAX),
            graveyard: u32::try_from(vellum_engine::Number::to_i64(graveyard)).unwrap_or(u32::MAX),
        },
        Event::TopOrBottom { player, top } => GameEvent::TopOrBottom {
            player: side(player),
            top,
        },
        Event::LibraryShuffled { player } => GameEvent::LibraryShuffled {
            player: side(player),
        },
        Event::LibraryCardPlacedOnTop { player, slot } => GameEvent::LibraryCardPlacedOnTop {
            player: side(player),
            slot: ObjectId(slot.num()),
        },
        _ => unreachable!("not a library event"),
    }
}

/// Combine the individual public handles with the draw count the rules listen to.
pub(super) fn game_events<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    events: &[Event<L>],
) -> Vec<GameEvent> {
    let mut drawn = Vec::new();
    events
        .iter()
        .flat_map(|e| {
            let hit = commander_hit(obs, e);
            let told = (|| {
                if let Event::DrawCard { slot } = e {
                    drawn.push(ObjectId(slot.num()));
                    return None;
                }
                // Said for whoever follows the stack through the events, which a seat's screen
                // does ([`heard`]): a view shows the stack itself.
                if let Event::StackArrival { .. }
                | Event::StackDeparture { .. }
                | Event::ManaTapPayment { .. }
                | Event::TurnPlanChanged(_)
                | Event::GameRestarted = e
                {
                    return None;
                }
                if let Event::LookedAt(look) = e
                    && !look.visible_to(obs.viewer())
                {
                    return None;
                }
                let mut event = game_event(t, obs, e);
                if let GameEvent::Draw { slots, .. } = &mut event {
                    *slots = (!drawn.is_empty()).then(|| std::mem::take(&mut drawn));
                }
                Some(event)
            })();
            told.into_iter().chain(hit)
        })
        .collect()
}

/// What the engine said of `events` beyond what [`game_events`] tells the viewer of `obs`
///, for their screen to build its script from: what each of the view's events came
/// from, as `said` has it of each of `events`, and the abilities that arrived on the stack
/// and left it between them. `stack` names the entries of the view's stack
/// ([`Heard::stack`]).
pub fn heard<L: Layout>(
    t: &GameTable,
    obs: Observation<'_, L>,
    events: &[Event<L>],
    said: &[Said],
    stack: Vec<Subject>,
) -> Heard {
    let mut heard = Heard {
        stack,
        ..Heard::default()
    };
    // The engine's group of each event, numbered as [`vellum_engine::event::Tag::groups`]
    // does, and that of the latest event the view tells.
    let mut group = 0_u32;
    let mut told = None;
    for (i, (event, said)) in events.iter().zip(said).enumerate() {
        if i > 0 && !said.together {
            group += 1;
        }
        let cause = said.cause.of(|player| side(obs, player));
        let before = heard.causes.len();
        match (event, said.moved) {
            (Event::StackArrival { entry }, Some(Subject::Ability { id })) => {
                let item = stack_item(t, obs, entry);
                heard
                    .moves
                    .push((before, Move::Arrival { id, item, cause }));
            }
            (Event::StackDeparture { .. }, Some(Subject::Ability { id })) => {
                heard.moves.push((before, Move::Departure { id, cause }));
            }
            (Event::StackArrival { entry }, Some(Subject::Object { .. }))
                if entry
                    .spell()
                    .is_some_and(|spell| matches!(spell.slot.place(), SlotPlace::Pool(_))) =>
            {
                heard.copies.push((before, copied(t, obs, entry)));
            }
            // A view's draw says its cards, and a spell arrives and leaves as its card moves.
            (
                Event::DrawCard { .. }
                | Event::StackArrival { .. }
                | Event::StackDeparture { .. }
                | Event::ManaTapPayment { .. }
                | Event::TurnPlanChanged(_)
                | Event::GameRestarted,
                _,
            ) => {}
            (Event::LookedAt(look), _) if !look.visible_to(obs.viewer()) => {}
            _ => {
                if let Event::Reveal {
                    slot, card, face, ..
                } = *event
                {
                    let def = t.def(card);
                    heard.revealed.push((
                        ObjectId(slot.num()),
                        def.face_name(face).to_owned(),
                        def.other_face_name(face).map(str::to_owned),
                    ));
                }
                if let Event::StepBegins { turn, .. } = *event {
                    heard.step_turns.push((before, turn));
                }
                heard.causes.push(cause);
                heard.together.push(told == Some(group));
                told = Some(group);
                // The commander damage the view tells after this damage is one more of its
                // events, of the same group.
                if commander_hit(obs, event).is_some() {
                    heard.causes.push(cause);
                    heard.together.push(true);
                }
            }
        }
    }
    heard
}

/// The copy of a spell that `entry` puts on the stack, as every player sees it there: a copy
/// in a slot of the shared pool, owned and controlled by the player who put it on the stack,
/// with the name of the card it copies
/// ([CR 707.10](https://yawgatog.com/resources/magic-rules/#R70710)): "A copy of a spell is
/// owned by the player under whose control it was put on the stack."
fn copied<L: Layout>(t: &GameTable, obs: Observation<'_, L>, entry: &StackEntry<L>) -> Copied {
    let item = stack_item(t, obs, entry);
    let StackItem::Spell { slot, .. } = item else {
        unreachable!("a copy of a spell is a spell");
    };
    let player = side(obs, entry.controller());
    let def = t.def(entry.card());
    Copied {
        record: ObjectView {
            name: Some(def.face_name(entry.face()).to_owned()),
            other_face: def.other_face_name(entry.face()).map(str::to_owned),
            token: true,
            ..ObjectView::hidden(slot, ZoneName::Stack, player, player)
        },
        item,
    }
}

/// An engine event as the viewer of `obs` is told it. Public events name objects by slot
/// and take card identities from `obs`. A private look gives its authorized viewer the
/// identity captured before any later movement or shuffle.
#[allow(clippy::too_many_lines)] // A line or five per event, in one exhaustive match.
fn game_event<L: Layout>(t: &GameTable, obs: Observation<'_, L>, e: &Event<L>) -> GameEvent {
    let side = |p| side(obs, p);
    if let Event::LookedAt(look) = e {
        assert!(
            look.visible_to(obs.viewer()),
            "a private face is projected only to its viewers"
        );
        let def = t.def(look.card);
        return GameEvent::LookedAt {
            card: SeenCard {
                slot: ObjectId(look.slot.num()),
                name: def.face_name(look.face).to_owned(),
                other_face: def.other_face_name(look.face).map(str::to_owned),
            },
            first: look.first,
        };
    }
    match *e {
        Event::LookedAt(_) => unreachable!(),
        Event::ZoneChange {
            object,
            from,
            to,
            reason,
            library_top,
            multiplicity,
        } => GameEvent::ZoneChange {
            slot: ObjectId(object.slot.num()),
            from: from.into(),
            to: to.into(),
            reason: reason.into(),
            library_top,
            count: multiplicity.get(),
        },
        Event::Damage {
            source,
            to,
            amount,
            combat,
        } => GameEvent::Damage {
            source: ObjectId(source.slot.num()),
            to: recipient(obs, to),
            amount: vellum_engine::UnsignedNumber::to_u64(amount),
            combat,
        },
        Event::Draw { .. }
        | Event::Scry { .. }
        | Event::Surveil { .. }
        | Event::TopOrBottom { .. }
        | Event::LibraryShuffled { .. }
        | Event::LibraryCardPlacedOnTop { .. } => library_event(obs, e),
        Event::DrawCard { .. } => unreachable!("draw slots are grouped with their draw"),
        Event::Reveal { player, slot, .. } => GameEvent::Reveal {
            player: side(player),
            slot: ObjectId(slot.num()),
        },
        Event::ValueChosen { player, value } => GameEvent::ValueChosen {
            player: side(player),
            value: value.name(t),
        },
        Event::PermanentAffected {
            object,
            controller,
            source_controller,
            impact,
        } => GameEvent::PermanentAffected {
            slot: ObjectId(object.slot.num()),
            controller: side(controller),
            source_controller: side(source_controller),
            impact: impact.map(|impact| match impact {
                Impact::Helpful => AffectTone::Helpful,
                Impact::Harmful => AffectTone::Harmful,
            }),
        },
        Event::Attached { slot, host } => GameEvent::Attached {
            slot: ObjectId(slot.num()),
            host: ObjectId(host.num()),
        },
        Event::LifeGain { player, amount } => GameEvent::LifeGain {
            player: side(player),
            amount: u64::try_from(vellum_engine::Number::to_i64(amount)).unwrap_or(0),
        },
        Event::LifeLoss { player, amount } => GameEvent::LifeLoss {
            player: side(player),
            amount: vellum_engine::Number::to_i64(amount),
        },
        Event::CountersAdded { .. } | Event::CountersRemoved { .. } => counters_event(e),
        Event::PlayerCounters {
            player,
            kind,
            count,
        } => GameEvent::PlayerCounters {
            player: side(player),
            name: kind.name().to_owned(),
            count: vellum_engine::UnsignedNumber::to_u64(count),
        },
        Event::Tap { object } => GameEvent::Tap {
            slot: ObjectId(object.slot.num()),
        },
        Event::Untap { object } => GameEvent::Untap {
            slot: ObjectId(object.slot.num()),
        },
        Event::Mana { .. } => mana_event(obs, e),
        Event::ResolutionPayment { player, ref item } => GameEvent::ResolutionPayment {
            player: side(player),
            item: stack_item(t, obs, item),
        },
        Event::ClassLevel { object, level } => GameEvent::ClassLevel {
            slot: ObjectId(object.slot.num()),
            level,
        },
        Event::DesignationTaken {
            player,
            designation,
        } => GameEvent::DesignationTaken {
            player: side(player),
            designation: super::build::players::viewed(designation),
        },
        Event::CombatDamageBatch { .. } => {
            unreachable!("a batch of combat damage is matched by triggers and kept from the sink")
        }
        Event::AbilityFinished => GameEvent::AbilityFinished,
        Event::GameRestarted => unreachable!("a restart is shown by the script's reset"),
        Event::StackArrival { .. } | Event::StackDeparture { .. } => {
            unreachable!("the stack's arrivals and departures are in no view")
        }
        Event::Block { .. } => block_event(obs, e),
        Event::TokensCreated { controller, tokens } => GameEvent::TokensCreated {
            controller: side(controller),
            tokens: slots(crate::protocol::slots_by_id(tokens)),
            count: obs.shown().count_objects(tokens),
        },
        Event::Cast {
            spell, controller, ..
        } => GameEvent::Cast {
            slot: ObjectId(spell.slot.num()),
            controller: side(controller),
            item: cast_item(t, obs, e),
        },
        Event::Ability { .. } => ability_event(t, obs, e),
        Event::Attack { player, attackers } => GameEvent::Attack {
            player: side(player),
            attackers: slots(crate::protocol::slots_by_id(attackers)),
        },
        Event::TurnPlanChanged(_) | Event::ManaTapPayment { .. } => {
            unreachable!("the event is kept for engine consumers")
        }
        Event::StepBegins { step, active, .. } => GameEvent::StepBegins {
            step: step.into(),
            active: side(active),
        },
        Event::GainControl { object, player } => GameEvent::GainControl {
            slot: ObjectId(object.slot.num()),
            player: side(player),
        },
        Event::CoinFlip {
            player,
            won,
            source,
        } => GameEvent::CoinFlip {
            player: side(player),
            won,
            source: ObjectId(source.slot.num()),
        },
        Event::DieRolled {
            player,
            sides,
            result,
            source,
        } => GameEvent::DieRolled {
            player: side(player),
            sides,
            result,
            source: source.map(|source| ObjectId(source.slot.num())),
        },
        Event::Lose { player, .. } => GameEvent::Lose {
            player: side(player),
        },
        Event::LeftGame { player, cause } => GameEvent::LeftGame {
            player: side(player),
            cause: super::outcome::loss_reason(&cause),
        },
        Event::Win { player } => GameEvent::Win {
            player: side(player),
        },
        Event::Targeted { .. }
        | Event::Mutated { .. }
        | Event::TurnedFaceUp { .. }
        | Event::BecomesMonstrous { .. }
        | Event::Blocked { .. }
        | Event::Cycled { .. }
        | Event::Crime { .. }
        | Event::RingTempted { .. }
        | Event::SpellCopied { .. }
        | Event::Transformed { .. } => {
            unreachable!("only trigger matching reads this event")
        }
    }
}

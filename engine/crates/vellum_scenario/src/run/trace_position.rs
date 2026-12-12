//! Records what an oracle exporter needs about the position before each scripted action.

use vellum_engine::card::{FaceIx, Purpose, Types};
use vellum_engine::chance::Random;
use vellum_engine::event::Event;
use vellum_engine::state::{CastStep, Pending};
use vellum_engine::{Choice, DecisionKind, GameTable, Layout, State, Step, view};

use super::{Runner, answer};
use crate::{CoinFlip, DieRoll, ManaMade, ManaTapPayment, Position};

#[derive(Default)]
struct PositionEvents {
    flips: Vec<CoinFlip>,
    rolls: Vec<DieRoll>,
    taps: Vec<&'static str>,
    mana: Vec<ManaMade>,
    tap_payments: Vec<ManaTapPayment>,
}

impl<L: Layout> Runner<L> {
    /// The coin flips, the die rolls, the taps and the mana made since the last position, from
    /// the recorded events and outcomes, for [`Self::describe_position`].
    fn take_events(&mut self) -> PositionEvents {
        let mut events = PositionEvents::default();
        let mut taps = Vec::new();
        let mut made = Vec::new();
        self.note_mana_sources();
        self.events_read = 0;
        for e in self.x.events.drain() {
            match e {
                Event::CoinFlip { player, won, .. } => events.flips.push(CoinFlip { player, won }),
                Event::Tap { object } => taps.push(object),
                Event::ManaTapPayment { source, spent } => {
                    if let Some(tap) = taps.iter().rposition(|&object| object == source) {
                        events.tap_payments.push(ManaTapPayment { tap, spent });
                    }
                }
                Event::Mana {
                    source: Some(object),
                    color,
                    amount,
                    restricted,
                    ..
                } => {
                    let tap = taps.iter().rposition(|&source| source == object);
                    made.push((object, tap, color, amount, restricted));
                }
                _ => {}
            }
        }
        if let Some(chance) = self.x.events.chance.as_deref() {
            let happened = chance
                .happened()
                .get(self.outcomes_read..)
                .unwrap_or_default();
            self.outcomes_read = chance.happened().len();
            events.rolls = (happened.iter())
                .filter_map(|&outcome| match outcome {
                    Random::Roll {
                        player,
                        sides,
                        result,
                    } => Some(DieRoll {
                        player,
                        sides,
                        result,
                    }),
                    _ => None,
                })
                .collect();
        }
        // A permanent by the name it had when the previous action began, should it have left
        // the battlefield since, as a source that sacrifices itself for mana.
        let named = |object| {
            let was = self.permanents.iter().find(|&&(r, _)| r == object);
            match was {
                Some(&(_, name)) if !self.s.is_current(object) => name,
                _ => self.name(object.slot),
            }
        };
        events.taps = taps.into_iter().map(named).collect();
        let indexed = !events.tap_payments.is_empty();
        events.mana = made
            .into_iter()
            .map(|(object, tap, color, amount, restricted)| ManaMade {
                source: named(object),
                tap: tap.filter(|_| indexed),
                color,
                amount: vellum_engine::UnsignedNumber::to_u8_saturating(amount),
                restricted,
            })
            .collect();
        events
    }

    /// The position an action begins from, for [`super::trace`]. It takes the coin flips, taps and
    /// mana since the last position from the recorded events.
    pub(super) fn describe_position(&mut self, step: &Step<L>) -> Position {
        let automatic_takes = self.automatic_takes();
        let events = self.take_events();
        self.permanents = self
            .s
            .battlefield()
            .iter()
            .map(|&slot| (self.s.object_ref(slot), self.name(slot)))
            .collect();
        let turn = self.s.turn();
        let stack = self.stack_items().collect();
        let (decider, decides_for, kind, prompt) = match step {
            Step::Decide(d) => (
                Some(d.decider),
                (d.player != d.decider).then_some(d.player),
                Some(d.kind),
                Some(&d.prompt),
            ),
            Step::Over(_) => (None, None, None, None),
        };
        // A copy's first target option keeps its existing target. A spell cast during
        // resolution asks for a fresh target, with the cast visible in the replayed state.
        let shown = view(&self.s, &self.t, &mut self.x);
        let shown_pending = shown.pending().clone();
        let mode_costs = answer::mode_costs(shown, &self.t, prompt.map(|p| p.purpose)).collect();
        let surveil_look = Self::surveil_look(shown, &self.t, step);
        let kept = match step {
            Step::Decide(d)
                if d.kind == DecisionKind::Target
                    && matches!(self.s.pending(), Pending::Resolving(_))
                    && !matches!(shown_pending, Pending::Casting(_)) =>
            {
                self.pick_for(d, Choice(0))
            }
            _ => None,
        };
        let flashback = self
            .s
            .cast_permissions()
            .filter(|p| p.terms.is_flashback())
            .map(|p| self.name(p.card.slot))
            .collect();
        let face_down = self
            .s
            .battlefield()
            .iter()
            .filter(|&&slot| self.s.object(slot).face() == FaceIx::DOWN)
            .map(|&slot| self.name(slot))
            .collect();
        let morphed = self
            .s
            .battlefield()
            .iter()
            .filter(|&&slot| self.s.object(slot).face() == FaceIx::DOWN && self.s.morphed(slot))
            .map(|&slot| self.name(slot))
            .collect();
        let creatures = self.creature_counts(step);
        Position {
            subgame_depth: self.s.subgame_depth(),
            damage_choice: self.damage_choice(step),
            forced: self.forced.drain(..).map(|(_, answer)| answer).collect(),
            automatic_takes,
            creatures,
            flashback,
            face_down,
            morphed,
            turn: turn.number(),
            step: turn.step(),
            active: turn.active(),
            decider,
            decides_for,
            kind,
            purpose: prompt.map(|p| p.purpose),
            sole_unless_candidate: self.sole_unless_candidate(step),
            pairs_entering: prompt.is_some_and(|p| p.purpose == Purpose::Pair && p.count == 1),
            take_by_type_limit: prompt
                .filter(|p| p.purpose == Purpose::TakeByType)
                .map(|p| u8::try_from(p.most).unwrap_or(u8::MAX)),
            hand_picks_remaining: prompt.and_then(answer::hand_picks_remaining),
            keep_by_type_category: answer::kept_category(prompt),
            surveil_look,
            mode_max: prompt
                .filter(|p| p.purpose == Purpose::Modes)
                .map(|p| u8::try_from(p.count).unwrap_or(u8::MAX)),
            mode_costs,
            // A resolving single-color effect of several mana has no distribution counter.
            // Export one answer through the same oracle path as a one-mana combination.
            mana_choices_remaining: prompt
                .filter(|p| p.purpose == Purpose::ManaColor && p.count != 0)
                .map(|p| u8::try_from(p.most.max(1)).unwrap_or(u8::MAX)),
            convoke_color: None,
            convoke_pair: None,
            cast_from: None,
            paying_objects: matches!(shown_pending, Pending::Casting(cast) if matches!(cast.step, CastStep::Objects(_))),
            graveyard_cards: self.graveyard_counts(),
            stack,
            enter_as_copy: self.enter_as_copy,
            kept,
            flips: events.flips,
            rolls: events.rolls,
            taps: events.taps,
            mana: events.mana,
            tap_payments: events.tap_payments,
        }
    }

    fn creature_counts(&self, step: &Step<L>) -> Vec<u8> {
        let mut creatures = vec![0u8; self.s.seated().in_seat_order().count()];
        if let Step::Decide(_) = step {
            for &slot in self.s.battlefield() {
                if self.s.derived(slot).types.contains(Types::CREATURE) {
                    let count = &mut creatures[self.s.controller(slot).index()];
                    let mult = u8::try_from(self.s.multiplicity(slot)).unwrap_or(u8::MAX);
                    *count = count.saturating_add(mult);
                }
            }
        }
        creatures
    }

    fn sole_unless_candidate(&self, step: &Step<L>) -> Option<&'static str> {
        match step {
            Step::Decide(d)
                if d.prompt.purpose == Purpose::UnlessPays
                    || (d.prompt.purpose == Purpose::Discard
                        && d.prompt.part == vellum_card::Part::Instead) =>
            {
                d.about.sole().map(|slot| self.name(slot))
            }
            _ => None,
        }
    }

    fn graveyard_counts(&self) -> Vec<usize> {
        self.s
            .seated()
            .in_seat_order()
            .map(|player| {
                self.s
                    .graveyard(player)
                    .iter()
                    .filter(|&&slot| self.s.card_behind(slot).is_some())
                    .count()
            })
            .collect()
    }

    fn surveil_look(shown: &State<L>, table: &GameTable, step: &Step<L>) -> Vec<&'static str> {
        match step {
            Step::Decide(d)
                if d.kind == DecisionKind::ChooseUpTo && d.prompt.purpose == Purpose::Surveil =>
            {
                shown
                    .library(d.player)
                    .iter()
                    .rev()
                    .take(usize::from(d.prompt.count))
                    .map(|&slot| shown.name(table, slot))
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    fn damage_choice(&self, step: &Step<L>) -> Option<crate::DamageChoice> {
        let (Pending::ExactCombatDamage(dividing), Step::Decide(d)) = (self.s.pending(), step)
        else {
            return None;
        };
        let recipient = d.about.sole()?;
        Some(crate::DamageChoice {
            source: self.name(dividing.source),
            recipient: self.name(recipient),
            remaining: u32::try_from(vellum_engine::UnsignedNumber::to_u64(dividing.remaining))
                .unwrap_or(u32::MAX),
            recipients: dividing.recipients.count(),
        })
    }
}

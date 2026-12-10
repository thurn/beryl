//! Builds a seat's script by playing each event on a working table. `settle.rs` accounts for
//! changes the events did not describe. [`Heard`] identifies causes, mana payments, stack
//! entries and simultaneous events. `staging.rs` orders their presentation.

mod cycling;

use std::collections::BTreeMap;

use super::Table;
use super::hear::{Cause, Copied, Heard, Move};
use super::moves::{counted, set_counters};
use super::spans;
use super::stack::Held;
use super::staging::{self, Told};
use super::{
    Act, AffectTone, Fact, Notice, Open, Reset, Script, Step, Stream, Subject, Tally, check,
};
use crate::protocol::ObjectId;
use crate::protocol::{
    CardType, Counter, GameEvent, ObjectView, PlayerView, Players, Side, StackItem,
    Step as TurnStep, TargetRef, Why, ZoneName, own_number,
};

/// What one seat's screen last showed: the session keeps one per seat it sends views to, and
/// asks it for the script beside each view.
#[derive(Clone, Debug, Default)]
pub struct Screen {
    /// None before the seat's first view, and once forgotten.
    table: Option<Table>,
    /// The abilities the engine said arrived on the stack that the seat's views have not
    /// shown yet.
    held: Vec<Held>,
    /// The cards the latest view had the seat looking at.
    looked: Vec<ObjectId>,
    /// The arrows, lines and lifts its scripts have begun and not ended: the next script
    /// ends them.
    spans: Vec<Open>,
    /// The arrows ended for good while their spell or ability is still on the stack, by
    /// their ends ([`Builder::part`]): no guess, but what a later view's stack cannot say,
    /// its targets naming slots alone. One is the engine's word that the target is a new
    /// object, a zone change told of it
    /// ([CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007): "An object that moves
    /// from one zone to another becomes a new object"); the other is staging, a spell or
    /// ability done with its target pointing at it no more.
    broken: Vec<(Subject, Subject)>,
    /// The attackers whose target the latest view had still to be chosen
    /// ([`PlayerView::pending_attackers`]).
    aimless: Vec<ObjectId>,
    /// Cycling abilities whose resolution cue has already played.
    cycled: Vec<u32>,
}

impl Screen {
    /// The next script starts over: the view it comes with does not follow from the one
    /// before (an answer taken back).
    pub fn forget(&mut self) {
        self.table = None;
    }

    /// The script that takes the seat from the view it last showed to `view`, which is then
    /// what it shows. `heard`: what the engine said of the view's events and of its stack.
    ///
    /// # Panics
    ///
    /// In a debug build, if the script does not replay to `view`'s table.
    pub fn script(&mut self, view: &PlayerView, heard: &Heard) -> Script {
        let mut after = Table::named(view, &heard.stack);
        // An ability nothing named is told apart by its place, which no script's number is:
        // a view whose stack the engine's events were not followed to.
        for (at, entry) in after.stack.iter_mut().enumerate() {
            let unnamed = matches!(entry.item, StackItem::Ability { .. }) && entry.id.is_none();
            if unnamed {
                entry.id = Some(u32::MAX - u32::try_from(at).unwrap_or(0));
            }
        }
        let script = match self.table.take() {
            None => self.reset(&mut after, view, heard),
            Some(before) => {
                #[cfg(debug_assertions)]
                let shown = (before.clone(), self.spans.clone());
                let pregame = before.turn.number == 0;
                let start = before.clone();
                let mut builder = Builder::new(before, &after, view, heard, self);
                let told = staging::tell(view, heard, &builder.causes, &self.looked, pregame);
                builder.lower(spans::lift_of(view.handling));
                builder.walk(&told, view, heard.stack.last().copied());
                if matches!(&view.status, crate::protocol::Status::Deciding { decision } if decision.resolving.is_some())
                    && let Some(subject) = heard.stack.last().copied()
                {
                    builder.cycle(subject);
                }
                builder.settle();
                builder.close(view);
                builder
                    .cycled
                    .retain(|id| after.stack.iter().any(|entry| entry.id == Some(*id)));
                let beats = builder.beats();
                let Builder {
                    table,
                    spans,
                    broken,
                    held,
                    cycled,
                    ..
                } = builder;
                let script = Script {
                    reset: None,
                    beats,
                    timing: Vec::new(),
                };
                // Timed last, once nothing adds, removes or reorders a step.
                let script = script.timed(&start);
                #[cfg(debug_assertions)]
                verify(shown, &script, &after, &spans);
                // A release build starts the stage over rather than leave it out of step.
                if table.shows(&after) {
                    (self.spans, self.broken, self.held) = (spans, broken, held);
                    self.cycled = cycled;
                    after = table;
                    script
                } else {
                    self.reset(&mut after, view, heard)
                }
            }
        };
        self.looked = staging::looked(view);
        self.aimless = view.pending_attackers.clone().unwrap_or_default();
        self.table = Some(after);
        script
    }

    /// The script that starts over from `table`, saying the numbers of the abilities on its
    /// stack and beginning at once the spans `view` calls for.
    fn reset(&mut self, table: &mut Table, view: &PlayerView, heard: &Heard) -> Script {
        let abilities = table.stack.iter().filter_map(|e| e.id).collect();
        self.held.clear();
        self.cycled.clear();
        let aimless = view.pending_attackers.as_deref().unwrap_or(&[]);
        self.spans = spans::wanted(table, aimless, spans::casting(view));
        self.spans
            .extend(spans::lift_of(view.handling).map(|handling| Open::Lift { handling }));
        self.broken.clear();
        let mut beats = spans::shown(&self.spans);
        let top = heard.stack.last().copied();
        beats.extend(heard.causes.iter().enumerate().filter_map(|(at, cause)| {
            let mut step = super::seen::step(view, at, cause.subject(), top)?;
            step.cause = None;
            Some(vec![step])
        }));
        let script = Script {
            reset: Some(Reset { abilities }),
            beats,
            timing: Vec::new(),
        }
        .timed(table);
        debug_assert_eq!(
            check::carried(table.clone(), &[], &script).as_ref(),
            Ok(&self.spans),
            "a reset shows its screen's spans"
        );
        debug_assert_eq!(
            check::timed(&script),
            Ok(()),
            "a reset is timed step for step"
        );
        script
    }
}

/// The checks every script a debug build makes is held to: it replays from the
/// table `shown` to the view's, and it keeps the rule invariants over the spans `shown`
/// had open, leaving open the ones the builder says it does, and it carries one timing for each
/// of its steps.
#[cfg(debug_assertions)]
fn verify((before, open): (Table, Vec<Open>), script: &Script, after: &Table, spans: &[Open]) {
    if let Some(failure) = super::replay::check(before.clone(), script, after) {
        panic!("a script does not replay to its view: {failure}");
    }
    if let Err(untimed) = check::timed(script) {
        panic!("a script is not timed step for step: {untimed}\nin the script\n{script}");
    }
    match check::carried(before, &open, script) {
        Err(broken) => panic!("a script breaks a rule: {broken}\nin the script\n{script}"),
        Ok(carried) => assert!(
            carried == spans,
            "a script leaves open {carried:?}, and its screen holds {spans:?}\n{script}"
        ),
    }
}

/// A script in the making.
pub(super) struct Builder<'a> {
    /// The table as the steps so far leave it.
    pub(super) table: Table,
    /// The table of the view the script comes with.
    pub(super) after: &'a Table,
    pub(super) events: &'a [GameEvent],
    /// What the engine said each event came from, in step with them.
    pub(super) causes: Vec<Cause>,
    pub(super) moves: &'a [(usize, Move)],
    /// The turn number of each step-beginning event ([`Heard::step_turns`]).
    step_turns: &'a [(usize, u16)],
    /// The players as the view the script comes with leaves them.
    pub(super) players: &'a Players,
    /// The copies of spells put on the stack ([`Heard::copies`]).
    pub(super) copies: &'a [(usize, Copied)],
    /// Card faces revealed before a shuffle in the same step ([`Heard::revealed`]).
    pub(super) revealed: &'a [(ObjectId, String, Option<String>)],
    pub(super) beats: Vec<Vec<Step>>,
    /// For each beat, the spans that end in a beat of their own before it.
    pub(super) ends: Vec<Vec<Step>>,
    /// Whether the next step joins the latest beat.
    pub(super) open: bool,
    pub(super) held: Vec<Held>,
    cycled: Vec<u32>,
    /// The spans open as the steps so far leave them, and the arrows ended for good
    /// ([`Screen`]'s, carried through this script).
    pub(super) spans: Vec<Open>,
    pub(super) broken: Vec<(Subject, Subject)>,
    /// What the open beat has moved; of that, what it put on the stack; and the spans it
    /// began and ended.
    pub(super) moved: Vec<Subject>,
    pub(super) landed: Vec<Subject>,
    pub(super) begun: Vec<Open>,
    pub(super) ended: Vec<Open>,
    /// The attackers with no line: what they attack is not yet chosen as the view ends, or
    /// was not as the view before ended and no event has declared it since, so their
    /// records may say no more than that they attack and a line drawn from one would point
    /// at the player before the planeswalker (by-m0wf).
    pub(super) aimless: Vec<ObjectId>,
    /// The attackers whose target is still to be chosen as the view ends.
    pub(super) pending: &'a [ObjectId],
    /// The card of the spell or ability the viewer is still casting as the view ends
    /// ([`spans::casting`]).
    pub(super) casting: Option<ObjectId>,
    /// The players whose pools' losses have gone into what they paid for, and whether a
    /// step ends in the script, which empties every pool.
    drained: Vec<Side>,
    empties: bool,
    /// Where the latest step that carries each object's record is: its beat and its place there.
    pub(super) touched: BTreeMap<ObjectId, (usize, usize)>,
    /// The lift of a look that is over, held until the cards the look sends out of its
    /// library have left from where they are held ([`Builder::lower`]).
    pub(super) lowering: Option<Open>,
    /// Opposing cards put onto the battlefield from hidden choices in the current beat,
    /// showcased once the beat's simultaneous arrivals have been written.
    pub(super) hidden_showcases: Vec<(ObjectView, Option<Subject>)>,
}

impl<'a> Builder<'a> {
    fn new(
        table: Table,
        after: &'a Table,
        view: &'a PlayerView,
        heard: &'a Heard,
        screen: &Screen,
    ) -> Self {
        let pending = view.pending_attackers.as_deref().unwrap_or(&[]);
        let mut aimless = screen.aimless.clone();
        aimless.extend(pending);
        // An event nothing was said of is the rules'.
        let mut causes = heard.causes.clone();
        causes.resize(view.events.len(), Cause::Rules);
        let begins = |e: &GameEvent| matches!(e, GameEvent::StepBegins { .. });
        Builder {
            table,
            after,
            events: &view.events,
            causes,
            moves: &heard.moves,
            copies: &heard.copies,
            revealed: &heard.revealed,
            step_turns: &heard.step_turns,
            players: &view.players,
            beats: Vec::new(),
            ends: Vec::new(),
            open: false,
            held: screen.held.clone(),
            cycled: screen.cycled.clone(),
            spans: screen.spans.clone(),
            broken: screen.broken.clone(),
            moved: Vec::new(),
            landed: Vec::new(),
            begun: Vec::new(),
            ended: Vec::new(),
            aimless,
            pending,
            casting: spans::casting(view),
            drained: Vec::new(),
            empties: view.events.iter().any(begins),
            touched: BTreeMap::new(),
            lowering: None,
            hidden_showcases: Vec::new(),
        }
    }

    /// The beat the next step joins: the open one, or a new one.
    pub(super) fn beat(&mut self) -> usize {
        if !self.open {
            self.beats.push(Vec::new());
            self.ends.push(Vec::new());
            self.open = true;
            self.moved.clear();
            self.landed.clear();
            self.begun.clear();
            self.ended.clear();
        }
        self.beats.len() - 1
    }

    /// Writes a step and plays it on the table, with the spans it ends and begins
    /// (`spans.rs`). A step the table cannot take is left out: what it would have shown is
    /// then settled at the end.
    pub(super) fn emit(&mut self, act: Act, cause: Option<Subject>) {
        self.drop_lift(Some(&act));
        let moving = check::moves(&act);
        let lands = check::lands(&self.table, &act);
        let zone = |table: &Table| match moving {
            Some(Subject::Object { slot }) => table.objects.get(&slot).map(|o| o.zone),
            _ => None,
        };
        let was = zone(&self.table);
        if self.table.apply(&act).is_err() {
            return;
        }
        if let Some(subject) = moving {
            self.part(subject, was != zone(&self.table), cause);
        }
        let beat = self.beat();
        if let Some(object) = act.object() {
            self.touched
                .insert(object.slot, (beat, self.beats[beat].len()));
        }
        self.beats[beat].push(Step { act, cause });
        if let Some(subject) = moving {
            self.moved.push(subject);
            if lands {
                self.landed.push(subject);
            }
        }
        self.sync();
    }

    /// Whether what `player`'s pool lost since the view before goes into what they now pay
    /// for: the first of theirs in a script, with no step ending in it to empty the pool
    /// ([CR 500.5](https://yawgatog.com/resources/magic-rules/#R5005): "As a step or phase
    /// ends ... any unspent mana left in a player's mana pool empties"). The engine has no
    /// event for mana spent.
    pub(super) fn drains(&mut self, player: Side) -> bool {
        let drains = !self.empties && !self.drained.contains(&player);
        if drains {
            self.drained.push(player);
        }
        drains
    }

    #[allow(clippy::too_many_lines)] // One exhaustive match, a line or five per event.
    fn event(&mut self, i: usize, told: Told) {
        let said = self.causes[i];
        self.unhold(said);
        let cause = said.subject();
        let still = told.still;
        let events = self.events;
        match &events[i] {
            &GameEvent::ZoneChange {
                slot,
                from,
                to,
                reason,
                library_top,
                count: _,
            } => self.zone_change(i, slot, (from, to), reason, library_top, still, cause),
            GameEvent::Draw {
                player,
                cards,
                slots,
            } => self.draw(i, *player, *cards, slots.as_deref(), still, cause),
            &GameEvent::Tap { slot } => self.tap(slot, true, cause),
            &GameEvent::Untap { slot } => self.tap(slot, false, cause),
            &GameEvent::CountersAdded {
                slot,
                counter,
                amount,
                amass,
            } => {
                let by = i64::try_from(amount).unwrap_or(i64::MAX);
                self.counters(slot, counter, by, amass, cause);
            }
            &GameEvent::CountersRemoved {
                slot,
                counter,
                amount,
            } => {
                let by = -i64::try_from(amount).unwrap_or(i64::MAX);
                self.counters(slot, counter, by, false, cause);
            }
            GameEvent::PlayerCounters {
                player,
                name,
                count,
            } => {
                self.player_counters(*player, name, *count, said);
            }
            &GameEvent::LifeGain { player, amount } => {
                self.life(player, i64::try_from(amount).unwrap_or(i64::MAX), cause);
            }
            &GameEvent::LifeLoss { player, amount } => {
                self.life(player, amount.saturating_neg(), cause);
            }
            GameEvent::Damage {
                source,
                to,
                amount,
                combat,
            } => self.damage(*source, to, *amount, *combat, cause),
            GameEvent::Cast {
                slot,
                item,
                controller,
            } => self.cast(*slot, *controller, item, cause),
            GameEvent::Ability { item, .. } => self.announce(item, said),
            &GameEvent::ClassLevel { slot, level } => self.level_class(slot, level, cause),
            GameEvent::Attack { attackers, .. } => self.attack(attackers, cause),
            &GameEvent::Block {
                blocker, attacker, ..
            } => self.block(blocker, attacker, cause),
            &GameEvent::StepBegins { step, active } => self.step_begins(i, step, active),
            &GameEvent::GainControl { slot, player } => self.gain_control(slot, player, cause),
            &GameEvent::Attached { slot, host } => self.move_attachment(slot, Some(host), cause),
            &GameEvent::PermanentAffected {
                slot,
                controller,
                source_controller,
                impact,
            } => self.affect(slot, impact, controller == source_controller, cause),
            GameEvent::CoinFlip { .. }
            | GameEvent::Scry { .. }
            | GameEvent::Surveil { .. }
            | GameEvent::TopOrBottom { .. }
            | GameEvent::ValueChosen { .. } => {
                if let Some(notice) = notice(&events[i]) {
                    self.emit(Act::Announce { notice }, cause);
                }
            }
            &GameEvent::LibraryShuffled { player } => self.shuffle(i, player, cause),
            &GameEvent::LibraryCardPlacedOnTop { player, slot } => {
                self.place_on_library(player, slot, cause);
            }
            &GameEvent::Reveal { player, slot } => self.reveal(i, player, slot, cause),
            &GameEvent::Mana {
                player,
                source,
                color,
                amount,
            } => self.mana(said, (player, source), color, amount),
            GameEvent::ResolutionPayment { player, .. } => {
                let into = said.entry().filter(|&entry| self.stacked(entry));
                if let (true, Some(to)) = (self.drains(*player), into) {
                    self.drain(*player, to, cause);
                }
            }
            &GameEvent::DesignationTaken {
                player,
                designation,
            } => self.take_designation(player, designation, cause),
            // An ability's departure says it finished ([`Move::Departure`]), and how the game
            // ended is chrome.
            GameEvent::LookedAt { .. }
            | GameEvent::AbilityFinished
            | GameEvent::TokensCreated { .. }
            | GameEvent::Lose { .. }
            | GameEvent::LeftGame { .. }
            | GameEvent::CommanderDamage { .. }
            | GameEvent::Win { .. } => {}
        }
    }

    fn draw(
        &mut self,
        i: usize,
        player: Side,
        cards: u64,
        slots: Option<&[ObjectId]>,
        still: bool,
        cause: Option<Subject>,
    ) {
        let inferred;
        let slots = if let Some(slots) = slots {
            slots
        } else {
            // The top of the library is the end of its list.
            inferred = self
                .table
                .piles(player)
                .library
                .iter()
                .rev()
                .take(usize::try_from(cards).unwrap_or(usize::MAX))
                .copied()
                .collect::<Vec<_>>();
            &inferred
        };
        for &slot in slots {
            let zones = (ZoneName::Library, ZoneName::Hand);
            self.zone_change(i, slot, zones, Why::Draw, None, still, cause);
        }
    }

    fn affect(
        &mut self,
        slot: ObjectId,
        impact: Option<AffectTone>,
        same_controller: bool,
        cause: Option<Subject>,
    ) {
        let tone = impact.unwrap_or(if same_controller {
            AffectTone::Helpful
        } else {
            AffectTone::Harmful
        });
        self.emit(
            Act::Affect {
                subject: Subject::Object { slot },
                tone,
            },
            cause,
        );
    }

    /// The spell in `slot` is announced: as its cast completed it, if the table has it another
    /// way.
    fn cast(&mut self, slot: ObjectId, controller: Side, item: &StackItem, cause: Option<Subject>) {
        let subject = Subject::Object { slot };
        let entry = self.table.stack.iter().find(|e| e.subject() == subject);
        let Some(entry) = entry else { return };
        if entry.item != *item {
            let item = item.clone();
            let fact = Fact::Item { subject, item };
            self.emit(Act::Set { fact }, cause);
        }
        if self.drains(controller) {
            self.drain(controller, subject, cause);
        }
        self.dwell(controller, subject);
    }

    fn gain_control(&mut self, slot: ObjectId, player: Side, cause: Option<Subject>) {
        if let Some(mut object) = self.permanent(slot) {
            object.controller = player;
            self.emit(
                Act::Fly {
                    from: ZoneName::Battlefield,
                    why: Why::Effect,
                    object,
                    at: None,
                    item: None,
                    origin: None,
                },
                cause,
            );
        }
    }

    /// `player`'s library in the view's end's order, with the cards that leave it meanwhile
    /// on top, where a draw takes them from. A card that comes to it later is not in it yet.
    pub(super) fn library_ahead(&self, player: Side) -> Vec<ObjectId> {
        let end = &self.after.piles(player).library;
        let now = &self.table.piles(player).library;
        let stay = end.iter().filter(|s| now.contains(s));
        let leave = now.iter().filter(|s| !end.contains(s));
        stay.chain(leave).copied().collect()
    }

    /// The opponent's spell or ability, gone by the time the view shows, is left to be read,
    /// in a beat of its own.
    pub(super) fn dwell(&mut self, controller: Side, subject: Subject) {
        let stays = self.after.stack.iter().any(|e| e.subject() == subject);
        if controller != Side::YOU && !stays {
            self.open = false;
            self.emit(
                Act::Dwell {
                    subject,
                    loss: None,
                },
                None,
            );
            self.open = false;
        }
    }

    pub(super) fn permanent(&self, slot: ObjectId) -> Option<ObjectView> {
        self.table
            .objects
            .get(&slot)
            .filter(|o| o.zone == ZoneName::Battlefield)
            .cloned()
    }

    fn player_counters(&mut self, player: Side, name: &str, count: u64, said: Cause) {
        let mut counters = self.table.player(player).named_counters.clone();
        let index = counters.binary_search_by(|counter| counter.name.as_str().cmp(name));
        let previous = index.map_or(0, |i| counters[i].count);
        let count_i64 = i64::try_from(count).unwrap_or(i64::MAX);
        match index {
            Ok(i) if count == 0 => {
                counters.remove(i);
            }
            Ok(i) => counters[i].count = count_i64,
            Err(i) if count > 0 => counters.insert(
                i,
                vellum_protocol::protocol::NamedCounter {
                    name: name.to_owned(),
                    count: count_i64,
                },
            ),
            Err(_) => return,
        }
        let cause = said.subject();
        if name == "energy"
            && previous != count_i64
            && let Some(source) = said.entry().filter(|source| self.stacked(*source))
        {
            let pool = Subject::Player { player };
            let (from, to) = if previous < count_i64 {
                (source, pool)
            } else {
                (pool, source)
            };
            self.emit(
                Act::Streak {
                    from: Some(from),
                    to,
                    stream: Stream::Energy,
                    amount: previous.abs_diff(count_i64),
                    object: None,
                },
                cause,
            );
        }
        let tally = Tally::PlayerCounters { player, counters };
        self.emit(Act::Count { tally }, cause);
    }

    fn life(&mut self, player: Side, by: i64, cause: Option<Subject>) {
        let life = self.table.player(player).life.saturating_add(by);
        let tally = Tally::Life { player, life };
        self.emit(Act::Count { tally }, cause);
    }

    fn damage(
        &mut self,
        source: ObjectId,
        to: &TargetRef,
        amount: u64,
        combat: bool,
        cause: Option<Subject>,
    ) {
        // Damage is marked on a creature and takes loyalty off a planeswalker
        // ([CR 120.3](https://yawgatog.com/resources/magic-rules/#R1203)); neither has an
        // event of its own, nor has the life a player loses to it.
        let delta = i64::try_from(amount).unwrap_or(i64::MAX);
        let (to, object) = match *to {
            TargetRef::Player { player } => (Subject::Player { player }, None),
            TargetRef::Ability { .. } => unreachable!("damage is dealt to no ability"),
            TargetRef::Object { slot } => {
                let mut object = self.table.objects.get(&slot).cloned();
                if let Some(object) = &mut object {
                    if object.pt.is_some() {
                        object.damage = object.damage.saturating_add(delta);
                    }
                    if object.types.contains(&CardType::Planeswalker) {
                        let loyalty = counted(&object.counters, Counter::Loyalty);
                        let loyalty = loyalty.saturating_sub(delta).max(0);
                        set_counters(&mut object.counters, Counter::Loyalty, loyalty);
                    }
                }
                (Subject::Object { slot }, object)
            }
        };
        let act = if combat {
            Act::Strike {
                source,
                to,
                amount,
                object,
            }
        } else {
            let on_table = self.table.objects.contains_key(&source);
            Act::Streak {
                from: cause.or(on_table.then_some(Subject::Object { slot: source })),
                to,
                stream: Stream::Damage,
                amount,
                object,
            }
        };
        self.emit(act, cause);
        if let Subject::Player { player } = to {
            self.life(player, delta.saturating_neg(), cause);
        }
    }

    fn step_begins(&mut self, i: usize, step: TurnStep, active: Side) {
        let combat = matches!(
            step,
            TurnStep::BeginningOfCombat
                | TurnStep::DeclareAttackers
                | TurnStep::DeclareBlockers
                | TurnStep::FirstStrikeDamage
                | TurnStep::CombatDamage
                | TurnStep::EndOfCombat
        );
        if !combat || step == TurnStep::BeginningOfCombat {
            self.end_combat();
        }
        let was = self.table.turn.number;
        let number = self
            .step_turns
            .iter()
            .find_map(|&(index, turn)| (index == i).then_some(turn))
            .unwrap_or_else(|| {
                // Synthetic views can omit the engine's event metadata.
                if self.events[i + 1..]
                    .iter()
                    .any(|e| matches!(e, GameEvent::StepBegins { .. }))
                {
                    was + u16::from(step == TurnStep::Untap)
                } else {
                    self.after.turn.number
                }
            });
        let fact = Fact::Turn {
            number,
            own_number: own_number(number),
            active,
            step,
        };
        self.emit(Act::Set { fact }, None);
        if number != was {
            let notice = Notice::Turn { active };
            self.emit(Act::Announce { notice }, None);
        }
    }
}

/// What a pill or a banner says of `event`, if it is one that is announced.
fn notice(event: &GameEvent) -> Option<Notice> {
    match *event {
        GameEvent::CoinFlip {
            player,
            won,
            source,
        } => Some(Notice::Coin {
            player,
            won,
            source,
        }),
        GameEvent::Scry {
            player,
            top,
            bottom,
        } => Some(Notice::Scry {
            player,
            top,
            bottom,
        }),
        // Arena shows the opponent's surveil only as the trigger and the cards' moves, with
        // no result pill; the viewer's own surveil keeps its pill.
        GameEvent::Surveil {
            player: player @ Side::YOU,
            top,
            graveyard,
        } => Some(Notice::Surveil {
            player,
            top,
            graveyard,
        }),
        // The viewer's own choice needs no telling.
        GameEvent::TopOrBottom { player, top } if player != Side::YOU => {
            Some(Notice::TopOrBottom { player, top })
        }
        GameEvent::ValueChosen { player, ref value } => Some(Notice::Chosen {
            player,
            value: value.clone(),
        }),
        _ => None,
    }
}

/// Who put the ability `item` on the stack by their own action: the controller of an
/// activated one. A triggered one the rules put there.
pub(super) fn activator(item: &StackItem) -> Option<Subject> {
    match *item {
        StackItem::Ability {
            triggered: false,
            controller,
            ..
        } => Some(Subject::Player { player: controller }),
        _ => None,
    }
}

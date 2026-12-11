//! Combo shortcuts: loops of the human's cards that the session repeats for them, each a
//! `vellum_card::ComboDef` from `vellum_cards::COMBOS`, which the app passes to
//! [`crate::Sessions::with_combos`].
//!
//! At each of the human's priorities, the game offers each combo whose pieces are in place and
//! whose trial run, on a copy of the game, reaches its outcome ([`Game::combo_offers`]). A run
//! the human starts ([`Game::combo`]) plays each iteration as real casts, resolutions and
//! answers, with the session answering the human's decisions from the combo's definition. The
//! agent decides as usual through the first iteration, and the run stops if it does anything
//! but pass. After that, the session passes the agent's priorities for it, and the events of
//! those iterations are not reported one by one: the view after the run shows their net change
//! once, as the script settles what the events did not describe.

use serde_json::json;
use vellum_card::{ComboDef, ComboOutcome};
use vellum_engine::event::{Event, Tagged};
use vellum_engine::{
    Choice, Decision, DecisionKind, Large, LargeCardIx, Opt, Relayout, Seat, Zone, ZoneKey,
};

use super::{At, Boards, Game, Open, OpenDecision, on_board};
use crate::protocol::{ComboOffer, ComboRun, DecisionId};
use crate::replay::Entry;
use crate::save::ComboEntry;
use crate::{SessionError, journal};

mod run;

use run::{Progress, Stop};

/// What a game knows of its combo shortcuts.
#[derive(Default)]
pub(super) struct Combos {
    /// The combos whose every piece is in some decklist of the game ([`Game::keep_combos`]).
    kept: Vec<&'static ComboDef>,
    /// The combos offered at the human's open decision, worked out once for it.
    offers: Option<(DecisionId, Vec<ComboOffer>)>,
    /// The run under way, if any.
    running: Option<Running>,
    /// The events of a run's first iteration, which the next view reports, and of the
    /// iterations after it those that end a player's game.
    pub(super) held: Vec<Tagged<Large>>,
    /// Decisions that runs made in a turn, by its number: the session does not report them as
    /// passing the engine's budget of decisions per turn ([`Game::check_stalls`]).
    excused: (u16, u16),
    /// The card of the run that ended since the last view, and how many iterations it ran:
    /// the game log's line for it ([`Combos::take_told`]).
    told: Option<(&'static str, u32)>,
    /// The run the latest view reports the end of, as [`Combos::told`] was then.
    shown: Option<(&'static str, u32)>,
}

/// A run under way.
struct Running {
    /// Its place in [`Combos::kept`].
    combo: usize,
    /// How many iterations it plays; none until the game ends.
    count: Option<u32>,
    progress: Progress,
    /// Its entry in the choice log.
    entry: usize,
    /// The turn it began in, and how many decisions that turn had made by then.
    began: (u16, u16),
}

impl Combos {
    /// How many of the decisions made in turn `turn` were made by combo runs.
    pub(super) fn excused(&self, turn: u16) -> u16 {
        if self.excused.0 == turn {
            self.excused.1
        } else {
            0
        }
    }

    /// Makes the run that ended since the last view, if one did, the one the views now drawn
    /// report.
    pub(super) fn show_told(&mut self) {
        self.shown = self.told.take();
    }

    /// Forgets the events a run held for the next view and the run it would report: the
    /// game went back to before it (an Undo).
    pub(super) fn forget_held(&mut self) {
        self.held.clear();
        self.told = None;
        self.shown = None;
    }

    /// The offers at decision `id` as [`OpenDecision::combos`] holds them.
    pub(super) fn offered(&self, id: DecisionId) -> u64 {
        match &self.offers {
            Some((at, offers)) if *at == id => (offers.iter())
                .filter(|o| o.offer < 64)
                .fold(0, |bits, o| bits | 1 << o.offer),
            _ => 0,
        }
    }

    /// Whether a run is under way.
    pub(super) fn running(&self) -> bool {
        self.running.is_some()
    }
}

impl OpenDecision {
    /// Checks that the human may start combo shortcut `offer` from this decision, named `id`.
    pub fn combo(self, id: DecisionId, offer: u16) -> Result<(), SessionError> {
        if id != self.id {
            return Err(SessionError::StaleDecision {
                decision: id,
                open: self.id,
            });
        }
        if offer < 64 && self.combos & (1 << offer) != 0 {
            Ok(())
        } else {
            Err(SessionError::NoCombo { offer })
        }
    }
}

impl Game {
    /// Keeps of `combos` those whose every piece card is in some seat's decklist or sideboard,
    /// as the game starts. Pieces are named cards, so no other game can ever offer one, and a
    /// game that keeps none checks nothing for combos.
    pub fn keep_combos(&mut self, combos: &'static [&'static ComboDef]) {
        let table = &self.table;
        let in_some_list = |card: &str| {
            (0..Seat::MAX)
                .filter_map(|seat| Seat::try_new(u8::try_from(seat).ok()?))
                .any(|seat| {
                    (table.deck::<LargeCardIx>(seat).chain(table.sideboard(seat)))
                        .any(|c| table.def(c).name == card)
                })
        };
        self.combos.kept = (combos.iter().copied())
            .filter(|combo| combo.pieces.iter().all(|&(card, _)| in_some_list(card)))
            .collect();
        self.combos.offers = None;
    }

    /// The combo shortcuts this game may offer ([`Game::keep_combos`]).
    pub(crate) fn combos(&self) -> &[&'static ComboDef] {
        &self.combos.kept
    }

    /// The combo shortcuts the human may start at their open decision `id`, a priority: each
    /// kept combo whose pieces are in place and whose trial run reaches its outcome
    /// ([`run::trial`]). A combo that runs until the game ends must end it with the human
    /// winning; one the human runs some number of times must complete two iterations. Worked
    /// out once for each decision.
    pub(super) fn combo_offers(&mut self, id: DecisionId) -> Vec<ComboOffer> {
        if let Some((at, offers)) = &self.combos.offers
            && *at == id
        {
            return offers.clone();
        }
        let offers = match &self.at {
            At::Human(open, Open::Decision(d))
                if *open == id
                    && d.kind == DecisionKind::Priority
                    && !self.combos.kept.is_empty()
                    && !self.combos.running()
                    && !self.reviewing()
                    && self.human_decides(d.decider) =>
            {
                let d = d.clone();
                (0..self.combos.kept.len())
                    .filter_map(|i| self.offer(i, &d))
                    .collect()
            }
            _ => Vec::new(),
        };
        self.combos.offers = Some((id, offers.clone()));
        offers
    }

    /// The offer of kept combo `i` at the human's priority `d`, if they may start it there.
    #[allow(
        clippy::clone_on_copy,
        reason = "the trial's copy of the state, which only `Small`'s is `Copy`"
    )]
    fn offer(&mut self, i: usize, d: &Decision<Large>) -> Option<ComboOffer> {
        let combo = self.combos.kept[i];
        let (human, seen) = (self.human, self.seen);
        let (count, outcome) = match combo.outcome {
            ComboOutcome::Win => (None, ComboRun::Win),
            ComboOutcome::Times { default, max } => (Some(2), ComboRun::Times { default, max }),
        };
        let reaches = on_board!(&self.board, b => {
            let s = &b.state;
            let placed = combo.pieces.iter().all(|&(card, zone)| {
                s.zone(ZoneKey::Of(human, zone)).any(|slot| {
                    s.name(&self.table, slot) == card
                        && (zone != Zone::Battlefield || s.controller(slot) == human)
                })
            });
            placed
                && run::trial(&self.table, s.clone(), d.relayout(), human, seen, combo, count)
                    .unwrap_or_else(|| {
                        // The copy ran out of the capacity of `Small`.
                        let wide: vellum_engine::State<Large> = s.relayout();
                        run::trial(&self.table, wide, d.clone(), human, seen, combo, count)
                            .unwrap_or(false)
                    })
        });
        reaches.then(|| ComboOffer {
            offer: u16::try_from(i).unwrap_or(u16::MAX),
            card: combo.card.to_owned(),
            outcome,
        })
    }

    /// Whether the human's open decision offers combo `offer`, from the offers its view
    /// listed.
    pub(super) fn offers_combo(&self, offer: u16) -> bool {
        matches!((&self.combos.offers, &self.at), (Some((id, offers)), At::Human(open, _))
            if id == open && offers.iter().any(|o| o.offer == offer))
    }

    /// Starts the combo shortcut `offer` of the human's open priority, for `count` iterations
    /// if the offer lets them choose how many, from 1 to its most. [`Game::next_view`] plays
    /// the run on, and the human decides again where it ends: the game won, the iterations
    /// done, or where the run could go no further, after its last whole iteration. Nothing of
    /// a run that stops early is taken back, though one Undo takes back the whole run.
    ///
    /// # Errors
    ///
    /// [`SessionError::NotDeciding`] or [`SessionError::NoCombo`] where the open decision
    /// offers no such combo.
    pub fn combo(&mut self, offer: u16, count: u32) -> Result<(), SessionError> {
        if self.open().is_none() {
            return Err(SessionError::NotDeciding);
        }
        if !self.offers_combo(offer) {
            return Err(SessionError::NoCombo { offer });
        }
        let index = usize::from(offer);
        if !self.combo_begins(index) {
            return Err(SessionError::NoCombo { offer });
        }
        let count = match self.combos.kept[index].outcome {
            ComboOutcome::Win => None,
            ComboOutcome::Times { max, .. } => Some(count.clamp(1, max.max(1))),
        };
        self.start_combo(index, count);
        Ok(())
    }

    /// Whether kept combo `index` can take its first step at the human's open priority.
    fn combo_begins(&self, index: usize) -> bool {
        let At::Human(_, Open::Decision(d)) = &self.at else {
            return false;
        };
        let combo = self.combos.kept[index];
        d.kind == DecisionKind::Priority
            && on_board!(&self.board, b => run::answer(
                &self.table,
                &b.state,
                &d.relayout(),
                combo,
                None,
                &mut Progress::default(),
            )
            .is_ok())
    }

    /// The view of the human's open decision drawn again, where a command changed nothing.
    pub(crate) fn redraw(&mut self) -> crate::protocol::PlayerView {
        self.events.clear();
        self.said.clear();
        self.draw()
    }

    /// Starts a run of kept combo `index` for `count` iterations at the human's open priority,
    /// recording it in the choice log, and takes its first step there.
    fn start_combo(&mut self, index: usize, count: Option<u32>) {
        let At::Human(_, Open::Decision(d)) = self.at.clone() else {
            unreachable!("a combo starts at the human's priority");
        };
        let combo = self.combos.kept[index];
        self.keep_undo_point(false);
        self.replay
            .log
            .push(Entry::Combo(ComboEntry::new(combo, count)));
        let turn = self.board.turn().number();
        let decisions = on_board!(&self.board, b => b.state.budgets().decisions);
        self.combos.running = Some(Running {
            combo: index,
            count,
            progress: Progress::default(),
            entry: self.replay.log.len() - 1,
            began: (turn, decisions),
        });
        self.combos.offers = None;
        self.passing = None;
        journal::info(
            "session",
            "combo started",
            json!({ "session": self.session.0, "card": combo.card, "count": count }),
        );
        let c = (self.combo_choice(&d)).expect("a combo starts where its first step can be taken");
        self.apply_unrecorded(&d, c);
        self.at = At::Playing;
    }

    /// The answer the run under way gives decision `d`, if it gives one: the human's from the
    /// combo's definition, and the agent's pass after the first iteration. None where the
    /// game plays on as usual: the agent decides itself in the first iteration, and the human
    /// decides where the run ends, which this ends.
    pub(super) fn combo_choice(&mut self, d: &Decision<Large>) -> Option<Choice> {
        let human = self.human_decides(d.decider);
        let running = self.combos.running.as_mut()?;
        if !human {
            let passes = running.progress.ran >= 1 && d.kind == DecisionKind::Priority;
            return passes
                .then(|| Choice(0))
                .filter(|&c| d.candidates.option(c) == Some(Opt::Pass));
        }
        let combo = self.combos.kept[running.combo];
        let ran = running.progress.ran;
        let answer = on_board!(&self.board, b => run::answer(
            &self.table,
            &b.state,
            &d.relayout(),
            combo,
            running.count,
            &mut running.progress,
        ));
        if running.progress.ran > ran {
            self.quiet_iteration(ran == 0);
        }
        match answer {
            Ok(c) => Some(c),
            Err(Stop::Done | Stop::Failed) => {
                self.end_combo();
                None
            }
        }
    }

    /// Holds the events since the last view as an iteration of the run under way ends: all of
    /// them after the `first`, which the next view reports, and of a later one only those
    /// that end a player's game, which the end's view names.
    fn quiet_iteration(&mut self, first: bool) {
        let events = self.board.drain_events();
        if first {
            self.combos.held.extend(events);
        } else {
            let ends =
                |e: &Tagged<Large>| matches!(e.event, Event::Lose { .. } | Event::LeftGame { .. });
            self.combos.held.extend(events.into_iter().filter(ends));
        }
    }

    /// Stops the agent's run where the agent just took decision `d` with `c`, in the first
    /// iteration, if that did anything but pass.
    pub(super) fn combo_answered_by_agent(&mut self, d: &Decision<Large>, c: Choice) {
        let acted = d.kind == DecisionKind::Priority && d.candidates.option(c) != Some(Opt::Pass);
        if acted
            && self
                .combos
                .running
                .as_ref()
                .is_some_and(|r| r.progress.ran == 0)
        {
            self.end_combo();
        }
    }

    /// Ends the run under way, if any: records how many iterations ran, and excuses the
    /// decisions it made from the stall report.
    pub(super) fn end_combo(&mut self) {
        let Some(running) = self.combos.running.take() else {
            return;
        };
        let ran = running.progress.ran;
        if let Some(Entry::Combo(entry)) = self.replay.log.get_mut(running.entry) {
            entry.ran = ran;
        }
        if ran >= 1 {
            self.quiet_iteration(false);
        }
        let turn = self.board.turn().number();
        let decisions = on_board!(&self.board, b => b.state.budgets().decisions);
        if running.began.0 == turn {
            let made = decisions.saturating_sub(running.began.1);
            self.combos.excused = (turn, self.combos.excused(turn).saturating_add(made));
        }
        self.answered = Some(self.board.stack());
        let combo = self.combos.kept[running.combo];
        self.combos.told = Some((combo.card, ran));
        journal::info(
            "session",
            "combo ended",
            json!({ "session": self.session.0, "card": combo.card, "ran": ran }),
        );
    }

    /// Adds to `view` the game log's line for the run that ended since the view before, if
    /// one did: before the line of a player losing or winning, which the run brought about.
    pub(super) fn tell_loop(&self, view: &mut crate::protocol::PlayerView) {
        use crate::protocol::{GameEvent, Side};
        let Some((card, count)) = self.combos.shown else {
            return;
        };
        let told = GameEvent::Loop {
            player: Side::YOU,
            card: card.to_owned(),
            count: u64::from(count),
        };
        let ends = |e: &GameEvent| matches!(e, GameEvent::Lose { .. } | GameEvent::Win { .. });
        let at = view
            .events
            .iter()
            .position(ends)
            .unwrap_or(view.events.len());
        view.events.insert(at, told);
    }

    /// Starts again, in a replay, the run its record has at the human's priority `d`.
    pub(super) fn replay_combo(&mut self, entry: &ComboEntry) -> Result<(), SessionError> {
        let index = (self.combos.kept.iter().position(|c| entry.is_of(c)))
            .filter(|&i| self.combo_begins(i))
            .ok_or_else(|| self.parted("a combo the game can't start"))?;
        self.start_combo(index, entry.count);
        Ok(())
    }

    /// Applies `c` to `d` as the run under way answers it, which the choice log does not
    /// record: replaying the run's entry answers it again.
    pub(super) fn apply_unrecorded(&mut self, d: &Decision<Large>, c: Choice) {
        self.board.apply(&self.table, c, &mut self.chance);
        self.after_apply(d);
    }
}

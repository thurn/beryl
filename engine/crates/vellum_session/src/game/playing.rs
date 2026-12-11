//! Playing the game on between views, and the decisions the session answers for the human.

use vellum_engine::card::Purpose;
use vellum_engine::layout::Queue;
use vellum_engine::rng::SplitMix64;
use vellum_engine::state::StackEntry;
use vellum_engine::table::Capability;
use vellum_engine::{
    Candidates, Choice, Decision, DecisionKind, GameTable, Large, Layout, Opt, Relayout, Replay,
    Scratch, State, Step, TurnStep, apply, observe, view,
};
use vellum_search::{AgentDecision, Budget, GameAgent};

use crate::SessionError;
use crate::ai;
use crate::checkpoint::Checkpoint;
use crate::protocol::PlayerView;
use crate::replay::Entry;

use super::{Answer, At, Boards, ChoiceOrigin, Game, Open, on_board};

impl Game {
    /// Has the agent named `name` answer the human's decisions in their place (UI fixtures):
    /// [`Game::answer_by_stand_in`] plays each using the desktop budget.
    pub fn set_stand_in(&mut self, name: &str) -> Result<(), SessionError> {
        self.set_stand_in_with_budget(name, Budget::DEFAULT)
    }

    /// Lets a stand-in answer with the search budget chosen by its caller.
    pub fn set_stand_in_with_budget(
        &mut self,
        name: &str,
        budget: Budget,
    ) -> Result<(), SessionError> {
        // The stand-in draws from its own stream, apart from the game's and the agent's.
        self.stand_in = Some(ai::new_agent(
            name,
            &self.table,
            SplitMix64::new(self.replay.seed ^ 0x9e37_79b9).next_u64(),
            budget,
        )?);
        self.stand_in_next = AgentDecision(0);
        Ok(())
    }

    /// Answers the human's open decision as the agent of the first AI seat would answer it from
    /// the human's seat, seeing only what the human sees, searching with `budget`: the player's
    /// "Choose for me". The answer is applied as the human's own ([`Game::choose`]), so it can
    /// be undone and the replay records it as theirs, and a replay plays it back from the
    /// record without asking the agent again.
    ///
    /// The agent is made afresh for each answer, from a seed of its own drawn from the game's
    /// seed and the record's length, so that it never changes the seat agents' own searches.
    /// A game with no AI seat named in its record (a prepared one) asks the champion.
    ///
    /// # Errors
    ///
    /// When no decision of the human's is open, or the agent cannot be made, with the view of
    /// the decision still open, drawn again so that the human can answer it themselves.
    pub fn delegate(&mut self, budget: Budget) -> Result<(), Box<(SessionError, PlayerView)>> {
        let At::Human(id, open) = self.at.clone() else {
            return Err(Box::new((SessionError::NotDeciding, self.view())));
        };
        let name = (self.replay.agents.first())
            .map_or(vellum_search::CHAMPION, |(_, name)| name.as_str())
            .to_owned();
        let seed = SplitMix64::new(self.replay.seed ^ 0x6a09_e667 ^ self.replay.log.len() as u64)
            .next_u64();
        let seats = self.agents.len() + 1;
        let mut agent = match ai::seat_agent(&name, &self.table, seed, budget, seats) {
            Ok(agent) => agent,
            Err(e) => {
                // Nothing happened since the previous view.
                self.events.clear();
                self.said.clear();
                return Err(Box::new((e, self.draw())));
            }
        };
        let choice = self.answer_for_human(&open, &mut *agent, AgentDecision(0));
        self.choose(Answer {
            id,
            choice,
            continuation: false,
        });
        Ok(())
    }

    /// The choice `agent` makes at the human's open decision `open`, from the human's seat:
    /// the first candidate of a halt, and the decision without the mana the human may float
    /// ([`without_floating`]), which an agent never does.
    pub(super) fn answer_for_human(
        &mut self,
        open: &Open,
        agent: &mut (dyn GameAgent + Send),
        next: AgentDecision,
    ) -> Choice {
        let Open::Decision(d) = open else {
            return Choice(0);
        };
        on_board!(&mut self.board, b => {
            let d = without_floating(d.relayout());
            // These confirmations are for the human. An agent has only the one ordinary
            // payment choice and is not asked.
            if d.prompt.purpose == Purpose::Waterbend && d.len() == 1 {
                Choice(0)
            } else {
                crate::fault::before_decision();
                let obs = observe(&b.state, &self.table, &mut b.scratch, self.human);
                agent.choose(obs, &d, next)
            }
        })
    }

    /// Plays on from [`At::Playing`] to the next place a view shows: a step beginning, where
    /// the human may be halted, a decision, or the end.
    pub(super) fn play_on(&mut self, replaying: bool) {
        debug_assert!(matches!(self.at, At::Playing));
        loop {
            let depth = self.board.subgame_depth();
            let step = self
                .board
                .next_in_step(&self.table, self.seen, &mut self.chance);
            self.check_stalls(step.as_ref());
            self.log_chance();
            self.note_printings();
            // A combo's run answers its decisions, and ends where the step does.
            if self.combos.running() {
                match &step {
                    Some(Step::Decide(d)) => {
                        if let Some(c) = self.combo_choice(d) {
                            self.apply_unrecorded(d, c);
                            continue;
                        }
                    }
                    _ => self.end_combo(),
                }
            }
            // Once a cast is complete, or another player decides, it can no longer be taken back.
            if !matches!(&step, Some(Step::Decide(d)) if self.human_decides(d.decider) && self.casting())
            {
                self.before_cast = None;
            }
            // Only the human's decisions that follow their answer at once are its prompt's.
            if !matches!(&step, Some(Step::Decide(d)) if self.human_decides(d.decider) || self.reviewing())
            {
                self.run = None;
            }
            self.at = match step {
                None => {
                    let turn = self.board.turn();
                    let began = turn.number() != 0
                        && turn.number() != self.seen.turn
                        && self.board.subgame_depth() == depth;
                    self.seen = self.board.step_position();
                    self.answered = None;
                    if began {
                        let checkpoint =
                            on_board!(&self.board, b => Checkpoint::of(&self.table, &b.state));
                        self.replay
                            .log
                            .push(Entry::Checkpoint(Box::new(checkpoint)));
                    }
                    if self.halts() {
                        self.seq += 1;
                        At::Human(self.decision_id(), Open::Halt)
                    } else {
                        At::Playing
                    }
                }
                Some(Step::Over(outcome)) => At::Over {
                    outcome,
                    cause: None,
                    hurt_by: None,
                },
                Some(Step::Decide(d)) if self.human_decides(d.decider) || self.reviewing() => {
                    if let Some(choice) = self.pick_in_run(&d) {
                        self.seq += 1;
                        let id = self.decision_id();
                        self.at = At::Human(id, Open::Decision(d));
                        let answer = Answer {
                            id,
                            choice,
                            continuation: true,
                        };
                        self.answer_as(answer, true);
                        continue;
                    }
                    if !self.reviewing()
                        && let Some(c) = self.auto_answer(&d, replaying)
                    {
                        self.apply(&d, c, ChoiceOrigin::Auto);
                        self.answered = Some(self.board.stack());
                        continue;
                    }
                    self.seq += 1;
                    At::Human(self.decision_id(), Open::Decision(d))
                }
                Some(Step::Decide(d)) => At::Agent(d),
            };
            if matches!(self.at, At::Human(..)) {
                self.passing = None;
            }
            return;
        }
    }

    /// Notes which printing each card some player knows shows, in the position the players
    /// see ([`crate::printings`]): after each step the engine plays, which a replay plays too,
    /// whether or not a view is drawn there.
    fn note_printings(&mut self) {
        on_board!(&mut self.board, b => {
            self.printings.note(&self.table, view(&b.state, &self.table, &mut b.peek));
        });
    }

    /// The session's own answer to the human's decision `d`, if it gives one: under the
    /// smart stops, it passes their priority while only their own doings sit on the stack
    /// ([`Game::own_top`]) or in combat with nothing new to answer ([`Game::quiet_combat`]),
    /// orders their simultaneous triggers ([`crate::prompt::trigger_to_stack`]), searches
    /// their library whenever they may ([`Game::searches_unasked`]), takes unambiguous
    /// lethal combat assignments ([`vellum_engine::preferred_damage`]), aims at the
    /// opponent's spell where it is all there is to target ([`Game::lone_target`]), and pays
    /// mana with the engine's first plan that costs nothing but tapping, or with its first
    /// plan where no plan sacrifices a source ([`plain_plan`]): Arena pays {1}{B} with two
    /// lands and leaves a spare mana rock untapped without asking (`WCknTZNbraE 1:18:50`). Waterbend
    /// remains a human payment choice even when mana alone could pay it. The Auto Tap and
    /// trigger order settings each control their matching answer.
    /// Like halts, these are the session's alone: the engine's smart stops, which the agent's
    /// search shares, are unchanged, and exact stops ask every one. A function of the position,
    /// the stops and the human's answers, so a replay finds each again; the replay records
    /// each as an [`Entry::Auto`]. Replays play recorded damage assignments and targets
    /// directly, including any manual choices made before the session took them.
    pub(super) fn auto_answer(&self, d: &Decision<Large>, replaying: bool) -> Option<Choice> {
        if d.kind == DecisionKind::Priority && self.passing.is_some_and(|p| self.passes_for(p)) {
            debug_assert_eq!(d.candidates.option(Choice(0)), Some(Opt::Pass));
            return Some(Choice(0));
        }
        if self.stops.full_control {
            return None;
        }
        match d.kind {
            DecisionKind::Priority if self.own_top() || self.quiet_combat(d) => {
                debug_assert_eq!(d.candidates.option(Choice(0)), Some(Opt::Pass));
                Some(Choice(0))
            }
            DecisionKind::TriggerOrder if self.stops.auto_order => {
                Some(on_board!(&self.board, b => {
                    crate::prompt::trigger_to_stack(&b.state, &self.table, &d.relayout())
                }))
            }
            DecisionKind::DamageDivision if !replaying => on_board!(&self.board, b => {
                vellum_engine::preferred_damage(&b.state, &d.relayout())
                    .and_then(|(choice, unambiguous)| unambiguous.then_some(choice))
            }),
            DecisionKind::Target if !replaying => self.lone_target(d),
            DecisionKind::PaymentPlan
                if self.stops.auto_tap && !replaying && d.prompt.purpose == Purpose::Mana =>
            {
                on_board!(&self.board, b => plain_plan(&b.state, &self.table, &d.relayout()))
            }
            // Two or more replacement effects apply to one event and the human chooses which
            // applies first ([CR 616.1]): "If two or more replacement and/or prevention
            // effects are attempting to modify the way an event affects an object or player,
            // the affected object's controller (or its owner if it has no controller) or the
            // affected player chooses one to apply". With "Choose replacement effects" on,
            // the session takes the effect the engine lists first. A replay plays the
            // recorded answer, so it is not chosen again there. Dredge and skipping a turn
            // ask with `ChooseUpTo`, a choice to decline, and stay asked.
            //
            // [CR 616.1]: https://yawgatog.com/resources/magic-rules/#R6161
            DecisionKind::ChooseObject
                if self.stops.auto_replacement
                    && !replaying
                    && d.prompt.purpose == Purpose::Replace =>
            {
                Some(Choice(0))
            }
            DecisionKind::YesNo if Self::searches_unasked(d) => (0..d.len() as u16)
                .map(Choice)
                .find(|&c| d.candidates.option(c) == Some(Opt::Yes)),
            DecisionKind::YesNo => self.may_at_targets_answer(d),
            _ => None,
        }
    }

    /// Auto-answers the `YesNo` on resolution of an optional triggered ability whose "you may"
    /// was already answered at its target prompt (UI Conventions, exception 3).
    fn may_at_targets_answer(&self, d: &Decision<Large>) -> Option<Choice> {
        let stack = self.board.stack();
        let (index, entry) = stack.iter().enumerate().next_back()?;
        let item = entry.item;
        let &(_, _, accepted) = self
            .may_answers
            .iter()
            .rfind(|&&(i, it, _)| i == index && it == item)?;
        let want = if accepted { Opt::Yes } else { Opt::No };
        (0..d.len() as u16)
            .map(Choice)
            .find(|&c| d.candidates.option(c) == Some(want))
    }

    /// Whether `d` asks whether to search the human's library (Trinket Mage's "you may
    /// search"), which the smart stops answer by searching, as Arena does: the search itself
    /// offers taking nothing. Declining differs from searching and finding nothing
    /// ([CR 701.23b](https://yawgatog.com/resources/magic-rules/#R70123b): "If a player is
    /// searching a hidden zone for cards with a stated quality ... that player isn't required
    /// to find some or all of those cards") only by the shuffle
    /// ([CR 701.24a](https://yawgatog.com/resources/magic-rules/#R70124a): "To shuffle a
    /// library ..., randomize the cards within it so that no player knows their order"). That
    /// shuffle loses a player a card they put back on top, a cost not worth a question before
    /// every search: a player who must keep it plays under exact stops, which ask.
    pub(super) fn searches_unasked(d: &Decision<Large>) -> bool {
        d.prompt.purpose == Purpose::MaySearch
    }

    /// The answer to `d`, a choice of one target, where all there is to target is an
    /// opponent's spell on the stack: the session takes it for the human, as Arena puts a
    /// Counterspell at a lone spell straight onto the stack (UI Conventions, "Targeting a
    /// spell"). The spell choosing cannot be its own target
    /// ([CR 115.5](https://yawgatog.com/resources/magic-rules/#R1155): "A spell or ability on
    /// the stack is an illegal target for itself"). The human's own spell is still asked
    /// about (UI Conventions, exception 7).
    pub(super) fn lone_target(&self, d: &Decision<Large>) -> Option<Choice> {
        if d.len() != 1 {
            return None;
        }
        let slot = d.candidates.object(Choice(0))?;
        let theirs = |e: &StackEntry<Large>| {
            e.controller() != self.human && e.spell().is_some_and(|o| o.slot == slot)
        };
        self.board.stack().iter().any(theirs).then_some(Choice(0))
    }

    /// Whether the top of the stack is the human's own spell or ability and, since their
    /// latest answer in this step, nothing of the opponent's came onto the stack: what they
    /// cast, its triggers, and its resolution, or the resolution of an opponent's response
    /// they already passed to, but not a new response, which they get priority to see and
    /// answer. Their priority then would only let them respond to themselves, as an Arena
    /// player auto-passes.
    pub(super) fn own_top(&self) -> bool {
        let own = |e: &StackEntry<Large>| e.controller() == self.human;
        self.board.stack().last().is_some_and(own) && !self.opposed()
    }

    /// Whether something the human does not control came onto the stack since their latest
    /// answer in this step: an opponent's spell or ability they have not yet had priority
    /// over.
    pub(super) fn opposed(&self) -> bool {
        let answered = self.answered.as_deref().unwrap_or_default();
        let now = self.board.stack();
        let kept = answered
            .iter()
            .zip(&now)
            .take_while(|(then, now)| then == now)
            .count();
        now[kept..].iter().any(|e| e.controller() != self.human)
    }

    /// Whether the human's priority, with the stack empty, comes in a combat step where they
    /// have nothing new to answer: after declaring their own attackers, which they chose
    /// knowing all a response could use, or after a declaration of no blockers, which leaves
    /// no block for a trick to change. Players get priority in each of those steps once its
    /// declaration is made
    /// ([CR 117.3a](https://yawgatog.com/resources/magic-rules/#R1173a): "The active player
    /// receives priority at the beginning of most steps and phases, after any turn-based
    /// actions ... have been dealt with"), and the engine's smart stops, which the agent's
    /// search shares, give it to both players whenever creatures attack. Like Arena, the
    /// session stops the human after the opponent's attack, and after blocks.
    ///
    /// Unblocked attackers are what ninjutsu needs ([CR 702.49a]: "[Cost], Reveal this card
    /// from your hand, Return an unblocked attacking creature you control to its owner's
    /// hand"), so after no blocks the session still stops an attacker who can activate ninjutsu
    /// from their hand, in a game with such a card: Arena stops there with the Ninja
    /// playable (`0VsYGs88NXA 27:46`).
    ///
    /// [CR 702.49a]: https://yawgatog.com/resources/magic-rules/#R70249a
    pub(super) fn quiet_combat(&self, d: &Decision<Large>) -> bool {
        if !self.board.stack_is_empty() {
            return false;
        }
        let turn = self.board.turn();
        let attacker = turn.active() == self.human;
        match turn.step() {
            TurnStep::DeclareAttackers => attacker,
            TurnStep::DeclareBlockers => {
                let ninjutsu = attacker
                    && self.table.can(Capability::Ninjutsu)
                    && self.board.offers_ninjutsu(&self.table, self.human, d);
                !self.any_blocking() && !ninjutsu
            }
            _ => false,
        }
    }

    pub(super) fn any_blocking(&self) -> bool {
        self.board.any_blocking()
    }

    /// Whether the human is halted as the step that just began, a session-level stop the
    /// engine knows nothing of: under the smart stops, at their own precombat main phase while
    /// it is one of their stops ([`StopsSetting::yours`]), unless the engine offers them a decision there before anything else is decided. The
    /// game would otherwise pass through it unseen whenever the human can do nothing but
    /// pass, and their turn would end without them. The opponent's turn plays on to theirs
    /// unhalted, as on Arena: the engine stops the human at its end step only when they can
    /// act there. Halts are a function of the position and the stops, so a replay finds them
    /// again; the agent never sees them.
    pub(super) fn halts(&mut self) -> bool {
        let turn = self.board.turn();
        let halting_step = turn.step() == TurnStep::PrecombatMain
            && turn.active() == self.human
            && self.stops.yours.has(TurnStep::PrecombatMain);
        // A human who left the game is asked nothing more.
        if !halting_step
            || self.spectator
            || self.review.is_some()
            || self.stops.full_control
            || self.human_left()
        {
            return false;
        }
        match self.board.ahead(&self.table, self.seen, &self.chance) {
            Some(Step::Decide(d)) => d.decider != self.human,
            Some(Step::Over(_)) => false,
            None => true,
        }
    }

    /// Records candidate `c` of `d` by what it does in the
    /// position it is asked in (in a paused resolution, its body done up to the question: a
    /// card it drew is in the hand), and applies it.
    pub(super) fn apply(&mut self, d: &Decision<Large>, c: Choice, origin: ChoiceOrigin) {
        use vellum_engine::SlotId as _;
        if d.candidates.option(c) == Some(Opt::FreeMulligan) {
            on_board!(&self.board, b => {
                for &slot in &b.state.hand_by_definition(d.player) {
                    let obj = b.state.object(slot);
                    let (card, _) = b.state.definition(slot).record(&self.table);
                    let def = self.table.def(card);
                    self.pending_revealed.push((
                        crate::protocol::ObjectId(slot.num()),
                        def.face_name(obj.face()).to_owned(),
                        def.other_face_name(obj.face()).map(str::to_owned),
                    ));
                }
            });
        }
        let mut chosen = on_board!(&mut self.board, b => crate::save::Chosen::new(
            &self.table,
            vellum_engine::view(&b.state, &self.table, &mut b.peek),
            &d.relayout(),
            c,
        ));
        chosen.continuation = matches!(origin, ChoiceOrigin::Continuation);
        self.replay
            .log
            .push(if matches!(origin, ChoiceOrigin::Auto) {
                Entry::Auto(chosen)
            } else {
                Entry::Choice(chosen)
            });
        self.board.apply(&self.table, c, &mut self.chance);
        self.after_apply(d);
    }

    /// What follows each answer the engine applies to `d`: the human's stops are put back
    /// once their triggers are ordered, and what chance produced is logged.
    pub(super) fn after_apply(&mut self, d: &Decision<Large>) {
        if d.kind == DecisionKind::TriggerOrder {
            let profile = super::with_stops_for(self.board.profile(), self.stops, self.human());
            self.board.set_profile(profile);
        }
        self.log_chance();
    }

    /// Logs what the game's random events produced since the last log, after the entry that
    /// led to them.
    pub(super) fn log_chance(&mut self) {
        for outcome in self.chance.take() {
            self.replay.log.push(Entry::of(&self.table, outcome));
        }
    }
}

/// A payment that v8 completed without a prompt: it needs no benders and none of its
/// optional mana activations were offered at the time.
pub(super) fn only_nonland_mana<L: Layout>(s: &State<L>, d: &Decision<L>) -> bool {
    d.candidates.option(Choice(0)) == Some(Opt::Done)
        && (1..d.len() as u16).all(|i| {
            matches!(d.candidates.option(Choice(i)), Some(Opt::Mana { slot, .. })
                if !s.derived(slot).types.contains(vellum_engine::card::Types::LAND))
        })
}

/// `d` without the optional mana activations offered at human priority or during waterbend
/// ([`Profile::taps_mana`]), for an agent standing in for them: tapping ahead of a payment is
/// dominated by tapping during it (architecture §10), and search never sees them. The engine
/// lists them last, so every other candidate keeps its index. The last ones include the
/// `Opt::Activate` that sacrifices a source for mana (`SacrificeAlternative`), listed after the
/// `Opt::Mana` of the same source.
pub(super) fn without_floating<L: Layout>(mut d: Decision<L>) -> Decision<L> {
    let floats = d.kind == DecisionKind::Priority || d.prompt.purpose == Purpose::Waterbend;
    if let (true, Candidates::Options(list)) = (floats, &mut d.candidates) {
        let kept = list
            .iter()
            .take_while(|o| !matches!(o, Opt::Mana { .. }))
            .count();
        debug_assert!(
            list.as_slice()[kept..]
                .iter()
                .all(|o| matches!(o, Opt::Mana { .. } | Opt::Activate { .. })),
            "mana activations come last"
        );
        let mut index = 0;
        list.retain(|_| {
            index += 1;
            index <= kept
        });
    }
    d
}

/// The plan the session takes for its player in `d`, a choice among payment plans open in
/// `s`, if it takes one. Mana they floated themselves means they are already paying by hand,
/// so it must be none. Otherwise it is the engine's first plan that leaves every permanent on
/// the battlefield and the player's life unchanged: it costs only taps, and the plans it is
/// chosen over can differ from it only in which sources they tap, in the mana they leave
/// floating, which empties at the end of the step ([CR 500.5]: "As a step or phase ends ...
/// any unspent mana left in a player's mana pool empties."), or in a cost on top. With an
/// Island and a land that taps for {U} or is sacrificed for {U}{U}, {U}{U} is paid by
/// tapping both rather than sacrificing the second land.
/// Where no plan is that plain but none sacrifices anything, as when a painland's colored
/// mana is needed, it is the first plan. Where every plan that keeps the permanents costs
/// life and another sacrifices a source, such as a Treasure, the choice is the player's.
///
/// [CR 500.5]: https://yawgatog.com/resources/magic-rules/#R5005
fn plain_plan<L: Layout>(s: &State<L>, t: &GameTable, d: &Decision<L>) -> Option<Choice> {
    let player = s.player(d.player);
    if player
        .mana()
        .amounts()
        .iter()
        .any(|&n| !vellum_engine::Number::is_zero(n))
        || !player.remembered_mana().is_empty()
    {
        return None;
    }
    let life = player.life();
    let mut scratch = Scratch::new();
    let mut sacrifices = false;
    for i in 0..d.len() {
        let choice = Choice(u16::try_from(i).expect("at most 64 plans"));
        let mut copy = crate::prompt::forced(s);
        apply(&mut copy, t, &mut scratch, &mut Replay, choice);
        if !(s.battlefield().iter()).all(|&slot| copy.is_current(s.object_ref(slot))) {
            sacrifices = true;
        } else if copy.player(d.player).life() == life {
            return Some(choice);
        }
    }
    (!sacrifices).then_some(Choice(0))
}

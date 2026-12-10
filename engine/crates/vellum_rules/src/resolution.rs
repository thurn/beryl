//! [`Resolution`]: the spell or ability that is resolving, and the record its questions are
//! answered from (the crate's contract, "Resolution"; architecture §7.3). The functions in
//! [`crate::interpret::choices`] build those questions.
//!
//! Implements: none. Stores a resolution and manages replay of its answers.

use crate::card::{Ability, AbilityKind, CastingIx, FilterIx, ManaColor, Stop, Words};
use crate::casting;
use crate::decision::{
    Answers, Candidates, Choice, Decision, DecisionKind, Opt, Outcome, StallReason,
};
use crate::filter::Filter;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::layout::{Layout, Queue, Small, index};
use crate::observation::Observation;
use crate::profile::Stops;
use crate::state::{
    DamageShares, ObjectRef, PendingTrigger, StackEntry, StackItem, Target, TargetPlace,
    TargetPlaces, TriggerInfo, hidden_pick_of,
};

/// One resolution of a spell or ability: what is resolving, and the record its questions are
/// answered from. A library function takes it, beside the [`Game`], only when what it does
/// makes sense only while something resolves: it reads the source or the controller, or it
/// asks.
pub struct Resolution<'a, L: Layout = Small> {
    /// The stack entry resolving: its source, controller, card, face and ability, its
    /// targets, the costs paid for it, X, and what triggered it.
    pub(crate) entry: StackEntry<L>,
    pub(crate) damage_shares: DamageShares<L>,
    pub(crate) ability: &'static Ability,
    /// Its targets that were legal as the resolution began, settled once for the whole effect
    /// (see [CR 608.2b](https://yawgatog.com/resources/magic-rules/#R6082b)): "If the spell or
    /// ability specifies targets, it checks whether the targets are still legal."
    pub(crate) legal: TargetPlaces<L>,
    /// Target specs local to the mode whose instructions are running.
    pub(crate) mode_specs: Option<&'static [vellum_card::TargetSpec]>,
    /// Where questions go: an inline source answers them, anything else pauses the
    /// resolution. The answers given so far, which a run takes first, are the sink's
    /// ([`vellum_kernel::asking`]): a replacement effect's choice below a body is answered from the
    /// same record, in the order the questions come.
    answers: Option<&'a mut dyn Answers<L>>,
    /// The question that paused this run.
    pub question: Option<Decision<L>>,
    /// For a mana ability that can produce more than one kind of mana, the kind its
    /// activator chose.
    pub mana: ManaColor,
    /// The wording chosen before an immediate mana activation pays its costs.
    pub(crate) direct_words: Option<Words>,
    /// The filter of the ability that chose the candidates of the questions being asked, set
    /// by [`Resolution::described_by`] and given to the question that pauses the run
    /// ([`Decision::filter`]).
    filter: Option<FilterIx>,
    /// While a spell runs the text of a card spliced onto it, that card and its face: a
    /// delayed trigger the text creates is that face's ability, not the spell's own (see
    /// CR 702.47c).
    pub(crate) text_of: Option<(L::Card, crate::card::FaceIx)>,
}

impl<'a, L: Layout> Resolution<'a, L> {
    /// The resolution of `entry`, whose ability is `ability`, answering from the sink's
    /// record and then `answers`.
    pub fn new(
        entry: StackEntry<L>,
        ability: &'static Ability,
        legal: TargetPlaces<L>,
        answers: Option<&'a mut dyn Answers<L>>,
    ) -> Self {
        Resolution {
            entry,
            damage_shares: DamageShares::default(),
            ability,
            legal,
            mode_specs: None,
            answers,
            question: None,
            mana: ManaColor::Colorless,
            direct_words: None,
            filter: None,
            text_of: None,
        }
    }

    /// The resolution of `ability` as what `trigger` describes, with no targets and no
    /// answer source: a question pauses it. A mana ability resolves so, never having been
    /// on the stack (see [CR 605.3b](https://yawgatog.com/resources/magic-rules/#R6053b)).
    pub fn of_trigger(trigger: &PendingTrigger<L>, ability: &'static Ability) -> Self {
        let entry = StackEntry {
            // Never on the stack: its words are its source's as they are now.
            words: crate::state::READ_NOW,
            ..StackEntry::new(StackItem::Triggered {
                of: trigger.of,
                info: trigger.info,
            })
        };
        Resolution::new(entry, ability, TargetPlaces::default(), None)
    }

    /// The same resolution with `answers` as its answer source.
    pub(crate) fn answered_by(mut self, answers: Option<&'a mut dyn Answers<L>>) -> Self {
        self.answers = answers;
        self
    }

    /// `ask` run with its questions' candidates described by `filter`, one of the ability's
    /// filters, so that a question it pauses at can name what it takes
    /// ([`Decision::filter`]).
    pub(crate) fn described_by<T>(
        &mut self,
        filter: Filter,
        ask: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let before = self.filter;
        self.filter = self.ability.filter_index(filter);
        let asked = ask(self);
        self.filter = before;
        asked
    }

    /// The spell's card or the ability's source. An emblem's ability, a designation's and a
    /// dungeon room's (see CR 309.4c) have none.
    pub fn source(&self) -> Option<ObjectRef<L>> {
        self.entry.object()
    }

    /// The source of an instruction that means nothing without one, such as "this deals
    /// damage" or "exile until this leaves the battlefield". With none, as for the ability of
    /// an emblem or a dungeon room, the instruction does nothing: a debug build stops here
    /// instead, naming the instruction's line, and `vellum_card::CardDef::check`
    /// (`Malformed::NeedsSource`) refuses those instructions in sourceless abilities as the
    /// card compiles. Any new caller of `needed_source` belongs in `needs_source` in
    /// `vellum_card`'s `check/instruction.rs`.
    #[track_caller]
    pub(crate) fn needed_source(&self) -> Option<ObjectRef<L>> {
        let source = self.source();
        debug_assert!(
            source.is_some(),
            "an instruction that needs a source, in an ability that has none"
        );
        source
    }

    /// The text changes the color words and subtypes of its text are read through
    /// ([`crate::state::State::entry_words`]): a spell's own, and an ability's source's as
    /// the ability went on the stack. An emblem's ability has no source, and its words read
    /// as printed.
    pub fn words(&self, game: &Game<'_, L>) -> Words {
        self.direct_words
            .unwrap_or_else(|| game.state.entry_words(&self.entry))
    }

    /// The player who controls the spell or ability
    /// (see [CR 608.2c](https://yawgatog.com/resources/magic-rules/#R6082c)): "The controller of
    /// the spell or ability follows its instructions in the order written."
    pub fn controller(&self) -> Seat {
        self.entry.controller()
    }

    /// What a triggered ability triggered on, with last-known information for a look-back
    /// trigger; nothing for a spell or an activated ability.
    pub fn trigger(&self) -> TriggerInfo<L> {
        self.entry.info().copied().unwrap_or_default()
    }

    /// The announced value of X.
    pub fn x(&self) -> L::Count {
        self.entry.x
    }

    /// Whether the casting option at `option` in the face's list was paid.
    pub fn paid(&self, option: CastingIx) -> bool {
        self.entry.costs().contains(option)
    }

    /// The target chosen at `place` if it is legal now, `None` if it was not chosen or is
    /// illegal (see [CR 608.2b](https://yawgatog.com/resources/magic-rules/#R6082b)): "Illegal
    /// targets, if any, won't be affected by parts of a resolving spell's effect for which
    /// they're illegal."
    pub fn target(&self, game: &Game<'_, L>, place: TargetPlace) -> Option<Target<L>> {
        let target = *self.entry.targets.as_slice().get(place.index())?;
        let spec =
            &self.mode_specs.unwrap_or_else(|| self.ability.targets())[target.spec().index()];
        casting::still_legal_for_spec(game.state, game.table, &self.entry, spec, target)
            .then_some(target)
    }

    /// The target at `place` as an object, if it is one and legal now.
    pub fn target_object(&self, game: &Game<'_, L>, place: TargetPlace) -> Option<ObjectRef<L>> {
        self.target(game, place).and_then(Target::as_object)
    }

    /// The target at `place` as a player, if it is one and legal now.
    pub fn target_player(&self, game: &Game<'_, L>, place: TargetPlace) -> Option<Seat> {
        self.target(game, place).and_then(Target::as_player)
    }

    /// The answer to the question `d`, which [`crate::interpret::choices`] made of a prompt (§7.3). A
    /// question with one answer is answered silently unless it is a mana payment the player
    /// wants to confirm or the profile uses [`Stops::Forced`].
    /// Otherwise the choice record answers it, or an inline source does, or the resolution
    /// pauses here. Once the game is over, as when a player won it mid-resolution, it asks
    /// nothing more.
    #[inline]
    pub(crate) fn answer(
        &mut self,
        game: &mut Game<'_, L>,
        d: &Decision<L>,
    ) -> Result<Choice, Stop> {
        let ask_lone = game.state.profile().asks_payment.is_some()
            && d.kind == DecisionKind::PaymentPlan
            && d.prompt.purpose == crate::card::Purpose::Mana
            && crate::turn::stops::asks_payment(game.state, d.player);
        self.answer_with_stop::<false>(game, d, ask_lone)
    }

    /// Answers a choice whose rollout policy also reads the resolving ability's instructions.
    pub(crate) fn answer_with_ability(
        &mut self,
        game: &mut Game<'_, L>,
        d: &Decision<L>,
    ) -> Result<Choice, Stop> {
        self.answer_with_stop::<true>(game, d, false)
    }

    pub(crate) fn answer_range(
        &mut self,
        game: &mut Game<'_, L>,
        d: &Decision<L>,
    ) -> Result<Choice, Stop> {
        if game.state.outcome().is_some() {
            return Err(Stop::Pause);
        }
        let Candidates::NumberRange(max) = d.candidates else {
            unreachable!("a range answer belongs to a numeric range");
        };
        if let Some(choice) = game.sink.asking.recorded_number(max) {
            return Ok(choice);
        }
        self.ask::<true>(game, d)
    }

    #[inline]
    fn answer_with_stop<const WITH_ABILITY: bool>(
        &mut self,
        game: &mut Game<'_, L>,
        d: &Decision<L>,
        ask_lone: bool,
    ) -> Result<Choice, Stop> {
        debug_assert!(
            self.ability.asks(),
            "a body asked a question without declaring that it pauses"
        );
        debug_assert!(!d.is_empty(), "a question with no answer");
        if game.state.outcome().is_some() {
            return Err(Stop::Pause);
        }
        if d.len() == 1 && !ask_lone && game.state.profile().stops != Stops::Forced {
            return Ok(Choice(0));
        }
        if let Some(c) = game.sink.asking.recorded() {
            return Ok(c);
        }
        self.ask::<WITH_ABILITY>(game, d)
    }

    /// Answers one casting step, using the same stop settings as a cast at priority.
    pub(crate) fn answer_cast_step(
        &mut self,
        game: &mut Game<'_, L>,
        d: &Decision<L>,
    ) -> Result<Choice, Stop> {
        let ask_lone = crate::profile::asks_lone(game.state.profile(), game.state, d);
        let answer = self.answer_with_stop::<false>(game, d, ask_lone)?;
        if d.len() > 1 {
            game.state.note_choice();
        }
        Ok(answer)
    }

    /// The answer to `d`, a hidden pick of one of its object options or of none
    /// ([`crate::interpret::choices::hidden_pick`]): never answered silently, and recorded as the slot
    /// picked ([`crate::state::Resolving`], "Hidden picks"), so that a run in a state where
    /// the question has other candidates still reads the card picked.
    pub(crate) fn answer_hidden(
        &mut self,
        game: &mut Game<'_, L>,
        d: &Decision<L>,
    ) -> Result<Option<L::Slot>, Stop> {
        debug_assert!(
            self.ability.asks(),
            "a hidden pick in a body that never asks"
        );
        if game.state.outcome().is_some() {
            return Err(Stop::Pause);
        }
        if let Some(c) = game.sink.asking.recorded() {
            return Ok(hidden_pick_of::<L>(index::<L>(usize::from(c.index()))));
        }
        match self.ask::<false>(game, d) {
            Ok(c) => Ok(picked(d, c)),
            Err(stop) => {
                game.sink.asking.stop_hidden();
                Err(stop)
            }
        }
    }

    /// `d` asked of an inline source, or the pause at it.
    fn ask<const WITH_ABILITY: bool>(
        &mut self,
        game: &mut Game<'_, L>,
        d: &Decision<L>,
    ) -> Result<Choice, Stop> {
        if let Some(answers) = self.answers.as_deref_mut()
            && answers.inline()
        {
            // An inline answer is a decision like any other, so it counts toward the budget
            // as a paused question would when `next` returns it.
            if game.state.budgets().decisions >= game.state.profile().limits.decisions_per_turn {
                game.state
                    .end_game(Outcome::Stalled(StallReason::DecisionsPerTurn));
                return Err(Stop::Pause);
            }
            game.state.count_decision();
            // A body builds its questions for the player each belongs to; the player
            // controlling them answers (see CR 724.5, `engine::controlled`).
            let answer = if WITH_ABILITY {
                let asked = crate::engine::controlled(game.state, d.clone());
                answers.answer_for_ability(
                    Observation::new(game.state, asked.decider),
                    &asked,
                    self.ability,
                )
            } else if game.state.turn().controller().is_some() {
                crate::stack::resolve::answer_controlled(game.state, game.state, answers, d)
            } else {
                answers.answer(Observation::new(game.state, d.player), d)
            };
            debug_assert!(
                answer.is_some(),
                "an inline answer source declined to answer"
            );
            if let Some(c) = answer {
                return Ok(c);
            }
        }
        // The priority payment machine has no transaction to replay for a question
        // inside a mana ability. Payments inside a resolution have a shared record.
        if self.ability.kind() == AbilityKind::Mana && !game.sink.asking.is_open() {
            return Ok(Choice(0));
        }
        self.question = Some(d.clone().described_by(self.filter));
        Err(Stop::Pause)
    }
}

/// Appends the answer in the representation its question uses.
pub(crate) fn record_choice<L: Layout>(
    record: &mut L::Queue<L::Index, 32>,
    question: &Decision<L>,
    choice: Choice,
    hidden: bool,
) -> Result<(), Full> {
    if let Candidates::NumberRange(max) = question.candidates {
        let Some(Opt::Number(number)) = question.candidates.option(choice) else {
            return Err(Full::here());
        };
        let number = crate::layout::UnsignedNumber::to_u64(number);
        if max <= L::Count::from(u8::MAX) {
            return record.push(index::<L>(
                usize::try_from(number).map_err(|_| Full::here())?,
            ));
        }
        for shift in [0, 16, 32, 48] {
            let word = u16::try_from((number >> shift) & u64::from(u16::MAX))
                .expect("the mask leaves one word");
            record.push(index::<L>(usize::from(word)))?;
        }
        return Ok(());
    }
    record.push(crate::stack::resolve::recorded(
        question,
        index::<L>(usize::from(choice.index())),
        hidden,
    ))
}

/// The object a hidden pick's answer `c` picked, or none ([`Resolution::answer_hidden`]).
pub(crate) fn picked<L: Layout>(d: &Decision<L>, c: Choice) -> Option<L::Slot> {
    match d.candidates.option(c) {
        Some(Opt::Object(slot)) => Some(slot),
        _ => None,
    }
}

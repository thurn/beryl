//! Templates for instructions about turns and what happens later in them: a delayed
//! triggered ability, an extra turn, phase or step, an emblem, and control of a player's turn.

use super::Ctx;
use crate::TurnPhase;
use crate::ability::Behavior;
use crate::continuous::Duration;
use crate::definition::CardDef;
use crate::effect::{Amount, Comparison, Condition, Effect, Objects, Players};
use crate::index::AbilityIx;
use crate::trigger::TriggerEvent;

impl Ctx {
    /// The delayed triggered ability an [`Effect::Delay`] makes, from its face.
    pub(super) fn delay(&mut self, ability: AbilityIx, tokens: Option<bool>) -> Vec<String> {
        let delayed = self
            .face
            .and_then(|face| face.abilities.get(ability.index()));
        match delayed {
            Some(delayed) => {
                let saved = std::mem::replace(&mut self.carried_tokens_plural, tokens);
                let clauses = self.delayed(delayed);
                self.carried_tokens_plural = saved;
                clauses
            }
            None => vec!["[delayed ability]".to_owned()],
        }
    }

    /// A delayed triggered ability with a stated duration ([`Effect::GrantTrigger`]), its
    /// duration first: "until your next turn, whenever a creature attacks you or a
    /// planeswalker you control, it gets -1/-0 until end of turn" (CR 603.7b).
    pub(super) fn grant_trigger(&mut self, ability: AbilityIx) -> Vec<String> {
        let granted = self
            .face
            .and_then(|face| face.abilities.get(ability.index()));
        let Some(granted) = granted else {
            return vec!["[delayed ability]".to_owned()];
        };
        let mut clauses = self.delayed(granted);
        let Some(trigger) = granted.trigger() else {
            return clauses;
        };
        let lead = match (trigger.until, trigger.event) {
            // The combat damage condition already includes "this turn".
            (Some(Duration::EndOfTurn), TriggerEvent::CombatDamageBatch)
            | (Some(Duration::Indefinite) | None, _) => return clauses,
            (Some(Duration::EndOfTurn), _) => "until end of turn",
            (Some(Duration::UntilYourNextTurn), _) => "until your next turn",
            (Some(Duration::WhileControlled), _) => {
                "until you lose control of the spell or the permanent it becomes"
            }
            (Some(Duration::WhileAttached), _) => "until it becomes unattached",
        };
        match clauses.first_mut() {
            Some(first) => *first = format!("{lead}, {}", super::words::uncapitalized(first)),
            None => clauses.push(lead.to_owned()),
        }
        clauses
    }

    /// A reflexive triggered ability made in the middle of an effect ([`Effect::Reflexive`]):
    /// "when a creature card is exiled this way, put a +1/+1 counter on target creature you
    /// control" (CR 603.12). The condition is about what the instruction before did, so it is
    /// written before the text turns to the reflexive ability's own targets.
    pub(super) fn reflexive(
        &mut self,
        condition: Option<Condition>,
        ability: AbilityIx,
    ) -> Vec<String> {
        self.reflexive_after(condition, ability, false)
    }

    /// [`Ctx::reflexive`], where `named` says the sentence before named the source, so the
    /// reflexive ability calls it "it", as exert's "When you do, it deals 4 damage".
    pub(super) fn reflexive_after(
        &mut self,
        condition: Option<Condition>,
        ability: AbilityIx,
        named: bool,
    ) -> Vec<String> {
        let lead = match condition {
            Some(condition) => self.reflexive_condition(condition),
            None => "you do".to_owned(),
        };
        let reflexive = self
            .face
            .and_then(|face| face.abilities.get(ability.index()));
        let Some(reflexive) = reflexive else {
            return vec![format!("when {lead}, [reflexive ability]")];
        };
        let saved = (
            self.targets,
            std::mem::take(&mut self.mentioned),
            self.trigger,
            self.subject,
            self.group,
        );
        self.begin(reflexive.targets(), reflexive.trigger());
        let lead = self.trigger_condition(format!("when {lead}"), reflexive);
        let source_was_named = named
            || matches!(
                reflexive.condition(),
                Some(Condition::Compare(Amount::Count(Objects::Other(_)), _, _))
            );
        let saved_this = std::mem::replace(&mut self.this_is_it, source_was_named);
        let mut clauses = self.body(reflexive.body());
        self.this_is_it = saved_this;
        (
            self.targets,
            self.mentioned,
            self.trigger,
            self.subject,
            self.group,
        ) = saved;
        match clauses.first_mut() {
            Some(first) => *first = format!("{lead}, {}", super::words::uncapitalized(first)),
            None => clauses.push(lead),
        }
        clauses
    }

    /// The condition of a reflexive ability: "a creature card is exiled this way" of what the
    /// instruction before moved, "you discard one or more nonland cards this way" of what it
    /// discarded, and otherwise the condition as it follows "if".
    fn reflexive_condition(&mut self, condition: Condition) -> String {
        let kind = super::filters::Kind::Card(None);
        if let (Condition::Is(Objects::Those, filter), Some(done)) = (condition, self.done_this_way)
        {
            let noun = self.noun(filter, kind).indefinite(kind);
            return format!("{noun} is {done} this way");
        }
        if let Condition::Compare(
            Amount::Count(Objects::Matching(Objects::Those, filter)),
            Comparison::AtLeast,
            Amount::Fixed(1),
        ) = condition
            && self.discarded.is_some()
        {
            let noun = self.noun(*filter, kind).plural(kind);
            return format!("you discard one or more {noun} this way");
        }
        self.condition(condition)
    }

    /// A delayed triggered ability made in the middle of an effect: "at the beginning of the
    /// next end step, untap up to two lands" (CR 603.7a).
    fn delayed(&mut self, ability: &'static crate::Ability) -> Vec<String> {
        let saved = (
            self.targets,
            std::mem::take(&mut self.mentioned),
            self.trigger,
            self.subject,
            self.group,
        );
        self.begin(ability.targets(), ability.trigger());
        let clauses = match (ability.trigger(), ability.body()) {
            (Some(trigger), Behavior::Data(effect))
                if names_carried(effect) && matches!(trigger.event, TriggerEvent::Step(_)) =>
            {
                let mut clauses = self.body(ability.body());
                let lead = self.trigger_text(trigger);
                if let Some(last) = clauses.last_mut() {
                    *last = format!("{last} {}", super::words::uncapitalized(&lead));
                }
                clauses
            }
            (Some(_) | None, Behavior::Data(_) | Behavior::Custom(_)) => self.triggered(ability),
        };
        (
            self.targets,
            self.mentioned,
            self.trigger,
            self.subject,
            self.group,
        ) = saved;
        clauses
    }

    /// What the delayed ability being written carries, as a noun: "creature" for the
    /// creature an Aura put onto the battlefield ("that creature's controller sacrifices
    /// it"), and "permanent" when no instruction of the face says what it carries.
    pub(super) fn carried_noun(&self) -> &'static str {
        let carried = std::cell::Cell::new(None);
        if let (Some(face), Some(trigger)) = (self.face, self.trigger) {
            let carries_this = |ix: AbilityIx| {
                face.abilities
                    .get(ix.index())
                    .and_then(crate::Ability::trigger)
                    .is_some_and(|delayed| std::ptr::eq(delayed, trigger))
            };
            for ability in face.abilities {
                if let Behavior::Data(effect) = ability.body() {
                    effect.any(&|instruction| {
                        if let Effect::Delay {
                            ability,
                            object: Some(object),
                            ..
                        } = *instruction
                            && carries_this(ability)
                        {
                            carried.set(Some(object));
                        }
                        false
                    });
                }
            }
        }
        match carried.get() {
            Some(Objects::PutOntoBattlefieldWithThis) => "creature",
            Some(_) | None => "permanent",
        }
    }

    /// "Take an extra turn after this one", and the delayed ability that comes with it, such
    /// as "at the beginning of that turn's end step, you lose the game".
    pub(super) fn extra_turn(
        &mut self,
        player: Players,
        ability: Option<AbilityIx>,
    ) -> Vec<String> {
        let take_turn = self.clause(player, ("take", "takes"), |_| {
            "an extra turn after this one".to_owned()
        });
        let mut clauses = vec![take_turn];
        if let Some(trigger) = ability.and_then(|ability| {
            self.face
                .and_then(|face| face.abilities.get(ability.index()))
        }) {
            clauses.extend(self.delayed(trigger));
        }
        clauses
    }

    /// "You get an emblem with "..."".
    pub(super) fn get_emblem(&mut self, player: Players, emblem: &'static CardDef) -> Vec<String> {
        vec![self.stated(player, ("get", "gets"), |_| {
            format!("an emblem with \"{}\"", emblem_text(emblem))
        })]
    }

    /// "You control target player during that player's next turn".
    pub(super) fn control_player(&mut self, player: Players) -> Vec<String> {
        vec![format!(
            "you control {} during that player's next turn",
            self.player(player)
        )]
    }
}

/// "That player gets an additional combat step after this step".
pub(super) fn additional_step(step: crate::TurnStep) -> Vec<String> {
    vec![format!(
        "that player gets an additional {} after this step",
        super::words::step_noun(step),
    )]
}

/// "After this main phase, there is an additional combat phase followed by an additional
/// main phase".
pub(super) fn additional_phases(after: TurnPhase, phases: &[TurnPhase]) -> Vec<String> {
    if phases.is_empty() {
        return Vec::new();
    }
    let added = phases
        .iter()
        .map(|&phase| format!("an additional {} phase", name(phase)))
        .collect::<Vec<_>>()
        .join(" followed by ");
    vec![format!(
        "after this {} phase, there is {added}",
        name(after)
    )]
}

fn name(phase: TurnPhase) -> &'static str {
    match phase {
        TurnPhase::Beginning => "beginning",
        TurnPhase::Main => "main",
        TurnPhase::Combat => "combat",
        TurnPhase::Ending => "ending",
    }
}

/// Whether a delayed ability's one instruction acts on the object it carries, which Oracle
/// text says before a step's trigger: "Return that card to the battlefield under its owner's
/// control at the beginning of the next end step."
fn names_carried(effect: &Effect) -> bool {
    matches!(
        effect.operands().objects,
        Some(Objects::Carried | Objects::CarriedYouControl)
    )
}

/// The text of an emblem's abilities, as the quoted text of "an emblem with "..."".
fn emblem_text(emblem: &'static CardDef) -> String {
    let Some(face) = emblem.faces.first() else {
        return String::new();
    };
    let mut ctx = Ctx::of_face(face, "this emblem");
    face.abilities
        .iter()
        .map(|ability| ctx.paragraph(ability))
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use crate::continuous::{Duration, Modification};
    use crate::definition::{Face, card};
    use crate::effect::build::{grant_trigger, modify, that_card};
    use crate::trigger::{Subject, Trigger, TriggerEvent};
    use crate::{Ability, CardDef, Types};

    /// A delayed ability with a stated duration says its duration first, and calls the
    /// attacker it is about "it": Tamiyo, Seasoned Scholar's "+2: Until your next turn, whenever
    /// a creature attacks you or a planeswalker you control, it gets -1/-0 until end of turn."
    #[test]
    fn a_delayed_ability_with_a_duration_says_it_first() {
        static WATCH: CardDef = card(
            "Watch",
            &[Face::EMPTY.types(Types::SORCERY).abilities(&[
                Ability::spell().effect(&grant_trigger(1)),
                Ability::triggered(
                    &Trigger::of(
                        TriggerEvent::Attacks,
                        Subject::AttackingYouOrYourPlaneswalkers,
                    )
                    .until(Duration::UntilYourNextTurn),
                )
                .effect(&modify(
                    that_card(),
                    &[Modification::ModifyPt(-1, 0)],
                    Duration::EndOfTurn,
                )),
            ])],
        );
        assert_eq!(
            super::super::render(&WATCH),
            "Until your next turn, whenever a creature attacks you or a planeswalker you \
             control, it gets -1/-0 until end of turn."
        );
    }
}

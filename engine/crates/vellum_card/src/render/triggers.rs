//! The template of when a triggered ability triggers ([`Trigger`]): "when this creature
//! enters", "whenever you cast a noncreature spell", "at the beginning of your upkeep".

use super::Ctx;
use super::designations::roman;
use super::filters::{Kind, names_noncreatures, zone_name};
use super::words::{ordinal, step_name};
use crate::continuous::{Draws, Duration};
use crate::effect::{Amount, Comparison, Condition, Objects, Players};
use crate::ids::{TurnStep, Zone};
use crate::trigger::{CombatDamageRecipient, DamageTaker, Subject, Trigger, TriggerEvent};

impl Ctx {
    /// An intervening condition becomes part of the trigger's introductory clause.
    pub(super) fn trigger_condition(
        &mut self,
        mut lead: String,
        ability: &crate::Ability,
    ) -> String {
        if let (Some(trigger), Some(&condition)) = (ability.trigger(), ability.condition()) {
            // "Whenever this creature attacks while saddled": a status of the object the
            // trigger names is said by its adjective alone.
            if ability.condition_at_trigger_only()
                && matches!(trigger.subject, Subject::This)
                && let crate::Condition::Is(crate::effect::Objects::This, filter) = condition
                && let Some(status) = self
                    .noun(filter, super::filters::Kind::Permanent)
                    .adjectives_only()
            {
                lead.push_str(" while ");
                lead.push_str(&status);
                return lead;
            }
            self.this_is_it = matches!(trigger.subject, Subject::This);
            let condition = self.condition(condition);
            self.this_is_it = false;
            lead.push_str(if ability.condition_at_trigger_only() {
                " while "
            } else {
                ", if "
            });
            lead.push_str(&condition);
        }
        lead
    }

    /// When a triggered ability triggers: "when this creature enters", "whenever you cast a
    /// noncreature spell", "at the beginning of your upkeep"
    /// ([CR 603.2](https://yawgatog.com/resources/magic-rules/#R6032)).
    #[allow(clippy::too_many_lines)] // One arm per trigger event, each a line or few.
    pub(super) fn trigger_text(&mut self, trigger: &Trigger) -> String {
        let (who, third) = self.trigger_player(trigger.whose);
        let player_verb = |base: &str| {
            if third {
                format!("{who} {base}s")
            } else {
                format!("{who} {base}")
            }
        };
        match trigger.event {
            TriggerEvent::ClassLevel(level) => format!("when this Class becomes level {level}"),
            TriggerEvent::Miracle => "when you reveal this card this way".to_owned(),
            TriggerEvent::Room(_) => "when you move your venture marker into this room".to_owned(),
            TriggerEvent::Chapter { first, last } => {
                (first..=last).map(roman).collect::<Vec<_>>().join(", ")
            }
            TriggerEvent::Enters
            | TriggerEvent::EntersUntapped
            | TriggerEvent::Dies
            | TriggerEvent::DiesOrExiled
            | TriggerEvent::Leaves
            | TriggerEvent::Attacks
            | TriggerEvent::Blocks
            | TriggerEvent::BecomesTarget
            | TriggerEvent::BecomesTargetOfSpell
            | TriggerEvent::BecomesTargetOfSpellOrAbility
            | TriggerEvent::Mutates
            | TriggerEvent::Exploits
            | TriggerEvent::DealsDamage
            | TriggerEvent::TurnedFaceUp
            | TriggerEvent::Transforms
            | TriggerEvent::EntersOrTransformsInto
            | TriggerEvent::BecomesMonstrous
            | TriggerEvent::BecomesBlocked { .. }
            | TriggerEvent::BlocksOrBecomesBlocked { .. }
            | TriggerEvent::DealsCombatDamageToPlayer(_)
            | TriggerEvent::DealsDamageToPlayer
            | TriggerEvent::AttacksAlone
            | TriggerEvent::BecomesTapped
            | TriggerEvent::BecomesUntapped
            | TriggerEvent::IsDealtDamage {
                to: DamageTaker::Permanent,
                ..
            } => self.object_trigger_text(trigger),
            // "Whenever you sacrifice another creature", "whenever a player sacrifices a
            // permanent".
            TriggerEvent::Sacrifices => {
                let what = match trigger.subject {
                    Subject::Another(filter) => format!(
                        "another {}",
                        self.noun(filter, Kind::Permanent).singular(Kind::Permanent)
                    ),
                    Subject::A(filter) => self
                        .noun(filter, Kind::Permanent)
                        .indefinite(Kind::Permanent),
                    Subject::This
                    | Subject::AttachedTo
                    | Subject::Carried(_)
                    | Subject::AttackingYouOrYourPlaneswalkers
                    | Subject::ThisOr(_) => self.this.clone(),
                };
                format!("whenever {} {what}", player_verb("sacrifice"))
            }
            // CR 702.29c: "When you cycle this card"; "whenever you cycle another card".
            TriggerEvent::Cycles => match trigger.subject {
                Subject::This => format!("when {} this card", player_verb("cycle")),
                Subject::Another(filter) => {
                    let kind = Kind::Card(None);
                    let card = self.noun(filter, kind).singular(kind);
                    format!("whenever {} another {card}", player_verb("cycle"))
                }
                Subject::A(filter) => {
                    let card = self
                        .noun(filter, Kind::Card(None))
                        .indefinite(Kind::Card(None));
                    format!("whenever {} {card}", player_verb("cycle"))
                }
                Subject::AttachedTo
                | Subject::Carried(_)
                | Subject::AttackingYouOrYourPlaneswalkers
                | Subject::ThisOr(_) => format!("whenever {} a card", player_verb("cycle")),
            },
            TriggerEvent::IsDealtDamage { to, combat } => {
                self.dealt_damage_text(trigger, to, combat)
            }
            TriggerEvent::CountersPut(kind) => self.counters_put_text(trigger, kind),
            TriggerEvent::LastCounterRemoved(kind) => {
                let object = match trigger.subject {
                    Subject::AttachedTo => self.attached_to(),
                    Subject::This
                    | Subject::A(_)
                    | Subject::Another(_)
                    | Subject::Carried(_)
                    | Subject::AttackingYouOrYourPlaneswalkers
                    | Subject::ThisOr(_) => self.this.clone(),
                };
                format!(
                    "when the last {} counter is removed from {object}",
                    kind.name()
                )
            }
            TriggerEvent::PlayerAttacks => match trigger.subject {
                Subject::A(crate::Filter::Any)
                | Subject::This
                | Subject::AttachedTo
                | Subject::Carried(_)
                | Subject::AttackingYouOrYourPlaneswalkers
                | Subject::ThisOr(_) => {
                    format!("whenever {}", player_verb("attack"))
                }
                Subject::A(filter) | Subject::Another(filter) => {
                    let attackers = self.noun(filter, Kind::Permanent).plural(Kind::Permanent);
                    let other = if matches!(trigger.subject, Subject::Another(_)) {
                        "other "
                    } else {
                        ""
                    };
                    format!(
                        "whenever {} with one or more {other}{attackers}",
                        player_verb("attack")
                    )
                }
            },
            TriggerEvent::FirstStep(step) => {
                let step = self.whose_step(trigger, &format!("first {}", step_name(step)));
                format!("at the beginning of {step} each turn")
            }
            TriggerEvent::Step(TurnStep::BeginningOfCombat)
                if trigger.whose == Players::You
                    && !trigger.delayed
                    && !trigger.next_turn
                    && !trigger.exact_turn =>
            {
                "at the beginning of combat on your turn".to_owned()
            }
            // "Destroy that creature at end of combat": the next end of combat step, which Oracle
            // text words without "the beginning of" or "step".
            TriggerEvent::Step(TurnStep::EndOfCombat)
                if trigger.delayed && trigger.whose == Players::EachPlayer =>
            {
                "at end of combat".to_owned()
            }
            TriggerEvent::Step(step) => format!(
                "at the beginning of {}",
                self.whose_step(trigger, step_name(step))
            ),
            TriggerEvent::MainPhase
                if trigger.whose == Players::You
                    && !trigger.delayed
                    && !trigger.next_turn
                    && !trigger.exact_turn =>
            {
                "at the beginning of each of your main phases".to_owned()
            }
            TriggerEvent::MainPhase => format!(
                "at the beginning of {}",
                self.whose_step(trigger, "main phase")
            ),
            TriggerEvent::CreatesTokens => {
                let tokens = match trigger.subject {
                    Subject::A(crate::Filter::Any)
                    | Subject::This
                    | Subject::AttachedTo
                    | Subject::Carried(_)
                    | Subject::AttackingYouOrYourPlaneswalkers
                    | Subject::ThisOr(_) => "tokens".to_owned(),
                    Subject::Another(crate::Filter::Any) => "other tokens".to_owned(),
                    Subject::A(filter) | Subject::Another(filter) => {
                        let noun = self.noun(filter, Kind::Permanent).singular(Kind::Permanent);
                        let other = if matches!(trigger.subject, Subject::Another(_)) {
                            "other "
                        } else {
                            ""
                        };
                        format!("{other}{noun} tokens")
                    }
                };
                format!("whenever {} one or more {tokens}", player_verb("create"))
            }
            TriggerEvent::PlaysLand => {
                // "When you play another land" is City of Traitors' wording, whose ability
                // sacrifices it; the others say "whenever".
                let (word, land) = match trigger.subject {
                    Subject::Another(crate::Filter::Any) => ("when", "another land".to_owned()),
                    Subject::Another(filter) => {
                        let noun = self.noun(filter, Kind::Permanent).singular(Kind::Permanent);
                        ("when", format!("another {noun}"))
                    }
                    Subject::A(crate::Filter::Any)
                    | Subject::This
                    | Subject::AttachedTo
                    | Subject::Carried(_)
                    | Subject::AttackingYouOrYourPlaneswalkers
                    | Subject::ThisOr(_) => ("whenever", "a land".to_owned()),
                    Subject::A(filter) => (
                        "whenever",
                        self.noun(filter, Kind::Permanent)
                            .indefinite(Kind::Permanent),
                    ),
                };
                format!("{word} {} {land}", player_verb("play"))
            }
            TriggerEvent::Casts => self.cast_trigger_text(trigger, &player_verb("cast"), None),
            TriggerEvent::CastsFrom(zone) => {
                self.cast_trigger_text(trigger, &player_verb("cast"), Some(zone))
            }
            TriggerEvent::CastsOrCopies => {
                let verb = if third {
                    format!("{who} casts or copies")
                } else {
                    format!("{who} cast or copy")
                };
                self.cast_trigger_text(trigger, &verb, None)
            }
            TriggerEvent::CommitsCrime => format!("whenever {} a crime", player_verb("commit")),
            TriggerEvent::RingTempts => format!("whenever the Ring tempts {who}"),
            TriggerEvent::Discards => {
                let card = match trigger.subject {
                    Subject::Another(filter) => {
                        let kind = Kind::Card(None);
                        format!("another {}", self.noun(filter, kind).singular(kind))
                    }
                    Subject::This
                    | Subject::AttachedTo
                    | Subject::Carried(_)
                    | Subject::AttackingYouOrYourPlaneswalkers
                    | Subject::ThisOr(_)
                    | Subject::A(_) => "a card".to_owned(),
                };
                format!("whenever {} {card}", player_verb("discard"))
            }
            TriggerEvent::PutIntoGraveyard { .. } | TriggerEvent::LeavesGraveyard => {
                self.graveyard_trigger_text(trigger)
            }
            TriggerEvent::Draws(draws) => {
                let card = drawn_card(draws, trigger.whose);
                format!("whenever {} {card}", player_verb("draw"))
            }
            TriggerEvent::GainsLife => format!("whenever {} life", player_verb("gain")),
            TriggerEvent::LosesLife => format!("whenever {} life", player_verb("lose")),
            // "When Dark Depths has no ice counters on it": the object is the subject.
            TriggerEvent::State(&Condition::Compare(
                Amount::Counters(Objects::This, kind),
                Comparison::Equal | Comparison::AtMost,
                Amount::Fixed(0),
            )) => format!("when {} has no {} counters on it", self.this, kind.name()),
            TriggerEvent::State(&condition) => format!("when {}", self.condition(condition)),
            // Its condition is the instruction's that makes it trigger (`Ctx::reflexive`).
            TriggerEvent::Reflexive => "when you do".to_owned(),
            TriggerEvent::Takes(designation) => {
                let ((base, _), words) = super::conditions::taking(designation);
                format!("whenever {} {words}", player_verb(base))
            }
            TriggerEvent::CombatDamageBatch => {
                let creatures = match trigger.subject {
                    Subject::A(filter) | Subject::Another(filter) => {
                        self.noun(filter, Kind::Permanent).plural(Kind::Permanent)
                    }
                    Subject::This
                    | Subject::AttachedTo
                    | Subject::Carried(_)
                    | Subject::AttackingYouOrYourPlaneswalkers
                    | Subject::ThisOr(_) => "creatures".to_owned(),
                };
                let this_turn = trigger.until == Some(Duration::EndOfTurn);
                let recipient = match (this_turn, trigger.whose) {
                    (true, Players::EachPlayer) => "one or more players",
                    _ => &who,
                };
                let duration = if this_turn { " this turn" } else { "" };
                format!(
                    "whenever one or more {creatures} deal combat damage to {recipient}{duration}"
                )
            }
        }
    }

    /// A trigger whose subject is the object the event happens to or the object that acts.
    fn object_trigger_text(&mut self, trigger: &Trigger) -> String {
        if trigger.batched
            && let Some(subject) = self.batched_subject(trigger, Kind::Permanent)
        {
            return format!("whenever {subject} {}", self.event_verb(trigger));
        }
        let (word, subject) = match trigger.subject {
            Subject::This => (
                if matches!(
                    trigger.event,
                    TriggerEvent::Attacks
                        | TriggerEvent::AttacksAlone
                        | TriggerEvent::Blocks
                        | TriggerEvent::DealsCombatDamageToPlayer(_)
                        | TriggerEvent::DealsDamageToPlayer
                        | TriggerEvent::DealsDamage
                        | TriggerEvent::BecomesTargetOfSpell
                        | TriggerEvent::BecomesTargetOfSpellOrAbility
                        | TriggerEvent::Mutates
                        | TriggerEvent::BecomesBlocked { .. }
                        | TriggerEvent::BlocksOrBecomesBlocked { .. }
                        | TriggerEvent::IsDealtDamage { .. }
                        | TriggerEvent::BecomesTapped
                        | TriggerEvent::BecomesUntapped
                ) {
                    "whenever"
                } else {
                    "when"
                },
                self.this.clone(),
            ),
            Subject::AttachedTo => (
                if trigger.event == TriggerEvent::DiesOrExiled {
                    "when"
                } else {
                    "whenever"
                },
                self.attached_to(),
            ),
            Subject::Carried(filter) => (
                "when",
                format!(
                    "that {}",
                    self.noun(filter, Kind::Permanent).singular(Kind::Permanent)
                ),
            ),
            Subject::AttackingYouOrYourPlaneswalkers => ("whenever", "a creature".to_owned()),
            Subject::A(filter) => (
                "whenever",
                self.noun(filter, Kind::Permanent)
                    .indefinite(Kind::Permanent),
            ),
            Subject::Another(filter) => (
                "whenever",
                format!(
                    "another {}",
                    self.noun(filter, Kind::Permanent).singular(Kind::Permanent)
                ),
            ),
            Subject::ThisOr(filter) => {
                let other = self.noun(filter, Kind::Permanent).singular(Kind::Permanent);
                ("whenever", format!("{} or another {other}", self.this))
            }
        };
        format!("{word} {subject} {}", self.event_verb(trigger))
    }

    /// What the trigger event was about: "that card", "that spell", "that creature"
    /// ([CR 603.2](https://yawgatog.com/resources/magic-rules/#R6032)).
    pub(super) fn triggered_on(&self) -> String {
        let Some(trigger) = self.trigger else {
            return "it".to_owned();
        };
        match trigger.event {
            // "When this creature becomes the target of a spell or ability, sacrifice it."
            TriggerEvent::BecomesTarget if matches!(trigger.subject, Subject::This) => "it",
            // "Whenever a creature attacks you or a planeswalker you control, it gets -1/-0."
            TriggerEvent::Attacks
                if matches!(trigger.subject, Subject::AttackingYouOrYourPlaneswalkers) =>
            {
                "it"
            }
            TriggerEvent::Discards
            | TriggerEvent::Draws(_)
            | TriggerEvent::PutIntoGraveyard { .. }
            | TriggerEvent::LeavesGraveyard
            | TriggerEvent::Cycles
            | TriggerEvent::DiesOrExiled => "that card",
            TriggerEvent::Casts
            | TriggerEvent::CastsFrom(_)
            | TriggerEvent::CastsOrCopies
            | TriggerEvent::BecomesTargetOfSpell => "that spell",
            TriggerEvent::BecomesTargetOfSpellOrAbility => "that spell or ability",
            TriggerEvent::CreatesTokens => "those tokens",
            TriggerEvent::Exploits => "the exploited creature",
            TriggerEvent::PlaysLand => "that land",
            TriggerEvent::Leaves
            | TriggerEvent::BecomesTarget
            | TriggerEvent::BecomesTapped
            | TriggerEvent::BecomesUntapped
            | TriggerEvent::Sacrifices
            | TriggerEvent::ClassLevel(_)
            | TriggerEvent::Chapter { .. } => "that permanent",
            TriggerEvent::Enters
            | TriggerEvent::EntersUntapped
            | TriggerEvent::Dies
            | TriggerEvent::Attacks
            | TriggerEvent::AttacksAlone
            | TriggerEvent::Blocks
            | TriggerEvent::Mutates
            | TriggerEvent::PlayerAttacks
            | TriggerEvent::DealsDamage
            | TriggerEvent::TurnedFaceUp
            | TriggerEvent::Transforms
            | TriggerEvent::EntersOrTransformsInto
            | TriggerEvent::BecomesMonstrous
            | TriggerEvent::DealsCombatDamageToPlayer(_)
            | TriggerEvent::DealsDamageToPlayer
            | TriggerEvent::BecomesBlocked { by: Some(_) }
            | TriggerEvent::BlocksOrBecomesBlocked { .. }
            | TriggerEvent::IsDealtDamage {
                to: DamageTaker::Permanent,
                ..
            } => "that creature",
            TriggerEvent::Step(_)
            | TriggerEvent::FirstStep(_)
            | TriggerEvent::MainPhase
            | TriggerEvent::Reflexive
            | TriggerEvent::Takes(_)
            | TriggerEvent::GainsLife
            | TriggerEvent::LosesLife
            | TriggerEvent::Miracle
            | TriggerEvent::Room(_)
            | TriggerEvent::LastCounterRemoved(_)
            | TriggerEvent::State(_)
            | TriggerEvent::CommitsCrime
            | TriggerEvent::RingTempts
            // "Whenever one or more counters are put on this creature, tap it."
            | TriggerEvent::CountersPut(_)
            // "Whenever a creature deals damage to you, destroy it": the source.
            | TriggerEvent::IsDealtDamage {
                to: DamageTaker::Player | DamageTaker::PlayerBySource,
                ..
            }
            // "Whenever this creature becomes blocked, it gets +1/+1": the attacker itself.
            | TriggerEvent::BecomesBlocked { by: None } => "it",
            TriggerEvent::CombatDamageBatch => "those creatures",
        }
        .to_owned()
    }

    /// "deals combat damage to a player", with the recipient a player or a planeswalker.
    fn combat_damage_verb(&mut self, whose: Players, recipient: CombatDamageRecipient) -> String {
        let (whom, _) = self.trigger_player(whose);
        let planeswalker = match recipient {
            CombatDamageRecipient::Player => "",
            CombatDamageRecipient::PlayerOrPlaneswalker if whose == Players::EachPlayer => {
                " or planeswalker"
            }
            CombatDamageRecipient::PlayerOrPlaneswalker if whose == Players::You => {
                " or a planeswalker you control"
            }
            CombatDamageRecipient::PlayerOrPlaneswalker => " or a planeswalker they control",
        };
        format!("deals combat damage to {whom}{planeswalker}")
    }

    /// "Transforms into [name]" or "enters or transforms into [name]", naming the face with the
    /// ability.
    fn transforms_into(&self, event: TriggerEvent) -> String {
        let enters = if matches!(event, TriggerEvent::EntersOrTransformsInto) {
            "enters or "
        } else {
            ""
        };
        format!("{enters}transforms into {}", self.name)
    }

    /// What happens to the object: "enters", "dies", "leaves the battlefield", "attacks", "deals combat damage to a
    /// player".
    #[allow(clippy::too_many_lines)]
    pub(super) fn event_verb(&mut self, trigger: &Trigger) -> String {
        match trigger.event {
            TriggerEvent::Enters => "enters".to_owned(),
            TriggerEvent::EntersUntapped => "enters untapped".to_owned(),
            TriggerEvent::Dies
                if matches!(trigger.subject, Subject::This)
                    && self
                        .face
                        .is_some_and(|face| !face.types.contains(crate::Types::CREATURE)) =>
            {
                "is put into a graveyard from the battlefield".to_owned()
            }
            // "Whenever another creature or artifact you control is put into a graveyard from
            // the battlefield": "dies" is said of creatures only (see CR 700.4).
            TriggerEvent::Dies
                if !trigger.batched
                    && matches!(
                        trigger.subject,
                        Subject::A(filter) | Subject::Another(filter)
                            if names_noncreatures(&filter) == Some(true)
                    ) =>
            {
                "is put into a graveyard from the battlefield".to_owned()
            }
            TriggerEvent::Dies if trigger.batched => "die".to_owned(),
            TriggerEvent::Dies => "dies".to_owned(),
            TriggerEvent::DiesOrExiled => "dies or is put into exile".to_owned(),
            TriggerEvent::Leaves if trigger.batched => "leave the battlefield".to_owned(),
            TriggerEvent::Leaves => "leaves the battlefield".to_owned(),
            TriggerEvent::Attacks
                if matches!(trigger.subject, Subject::AttackingYouOrYourPlaneswalkers) =>
            {
                "attacks you or a planeswalker you control".to_owned()
            }
            TriggerEvent::Attacks => "attacks".to_owned(),
            TriggerEvent::AttacksAlone => "attacks alone".to_owned(),
            TriggerEvent::Blocks => "blocks".to_owned(),
            TriggerEvent::BecomesBlocked { by } => self.blocked_by("becomes blocked", by),
            TriggerEvent::BlocksOrBecomesBlocked { by } => {
                self.blocked_by("blocks or becomes blocked", by)
            }
            TriggerEvent::BecomesTarget
            | TriggerEvent::BecomesTargetOfSpell
            | TriggerEvent::BecomesTargetOfSpellOrAbility => {
                let mut verb = "becomes the target of a spell".to_owned();
                if trigger.event != TriggerEvent::BecomesTargetOfSpell {
                    verb.push_str(" or ability");
                }
                if trigger.whose == Players::EachOpponent {
                    verb.push_str(" an opponent controls");
                }
                verb
            }
            TriggerEvent::Mutates => "mutates".to_owned(),
            TriggerEvent::BecomesTapped => "becomes tapped".to_owned(),
            TriggerEvent::BecomesUntapped => "becomes untapped".to_owned(),
            TriggerEvent::Sacrifices => "is sacrificed".to_owned(),
            TriggerEvent::Cycles => "is cycled".to_owned(),
            TriggerEvent::Exploits => "exploits a creature".to_owned(),
            TriggerEvent::Miracle => "is revealed this way".to_owned(),
            TriggerEvent::Room(_) => "is entered".to_owned(),
            TriggerEvent::DealsDamage => "deals damage".to_owned(),
            TriggerEvent::IsDealtDamage { combat: false, .. } => "is dealt damage".to_owned(),
            TriggerEvent::IsDealtDamage { combat: true, .. } => "is dealt combat damage".to_owned(),
            TriggerEvent::TurnedFaceUp => "is turned face up".to_owned(),
            TriggerEvent::Transforms | TriggerEvent::EntersOrTransformsInto => {
                self.transforms_into(trigger.event)
            }
            TriggerEvent::BecomesMonstrous => "becomes monstrous".to_owned(),
            TriggerEvent::DealsDamageToPlayer => {
                let (whom, _) = self.trigger_player(trigger.whose);
                format!("deals damage to {whom}")
            }
            TriggerEvent::DealsCombatDamageToPlayer(recipient) => {
                self.combat_damage_verb(trigger.whose, recipient)
            }
            TriggerEvent::PlayerAttacks
            | TriggerEvent::PlaysLand
            | TriggerEvent::Step(_)
            | TriggerEvent::FirstStep(_)
            | TriggerEvent::MainPhase
            | TriggerEvent::CreatesTokens
            | TriggerEvent::Casts
            | TriggerEvent::CastsFrom(_)
            | TriggerEvent::CastsOrCopies
            | TriggerEvent::CommitsCrime
            | TriggerEvent::RingTempts
            | TriggerEvent::Discards
            | TriggerEvent::Draws(_)
            | TriggerEvent::ClassLevel(_)
            | TriggerEvent::Chapter { .. }
            | TriggerEvent::Reflexive
            | TriggerEvent::Takes(_)
            | TriggerEvent::GainsLife
            | TriggerEvent::LosesLife
            | TriggerEvent::CombatDamageBatch
            | TriggerEvent::PutIntoGraveyard { .. }
            | TriggerEvent::LeavesGraveyard
            | TriggerEvent::LastCounterRemoved(_)
            | TriggerEvent::CountersPut(_)
            | TriggerEvent::State(_) => String::new(),
        }
    }

    /// A player dealt damage: "whenever you're dealt damage", "whenever an opponent is dealt
    /// combat damage", and with the source named, "whenever a creature deals damage to you",
    /// "whenever a source deals damage to you". The permanent form is
    /// [`Ctx::object_trigger_text`]'s.
    fn dealt_damage_text(&mut self, trigger: &Trigger, to: DamageTaker, combat: bool) -> String {
        let (whom, third) = self.trigger_player(trigger.whose);
        let damage = if combat { "combat damage" } else { "damage" };
        if to != DamageTaker::PlayerBySource {
            let verb = match (trigger.whose, third) {
                (Players::You, _) => "you're".to_owned(),
                (_, true) => format!("{whom} is"),
                (_, false) => format!("{whom} are"),
            };
            return format!("whenever {verb} dealt {damage}");
        }
        let source = match trigger.subject {
            Subject::A(crate::Filter::Any) => "a source".to_owned(),
            Subject::A(filter) => self
                .noun(filter, Kind::Permanent)
                .indefinite(Kind::Permanent),
            Subject::Another(filter) => format!(
                "another {}",
                self.noun(filter, Kind::Permanent).singular(Kind::Permanent)
            ),
            Subject::AttachedTo => self.attached_to(),
            Subject::This
            | Subject::ThisOr(_)
            | Subject::Carried(_)
            | Subject::AttackingYouOrYourPlaneswalkers => self.this.clone(),
        };
        format!("whenever {source} deals {damage} to {whom}")
    }

    /// "becomes blocked", or "becomes blocked by a non-Wall creature" with the filter the
    /// opposing creature must pass.
    fn blocked_by(&mut self, verb: &str, by: Option<&crate::Filter>) -> String {
        match by {
            None => verb.to_owned(),
            Some(filter) => {
                let creature = self
                    .noun(*filter, Kind::Permanent)
                    .indefinite(Kind::Permanent);
                format!("{verb} by {creature}")
            }
        }
    }

    /// A card arriving in or leaving a graveyard: "when this card is put into your graveyard
    /// from your library", "whenever an instant or sorcery card leaves your graveyard".
    fn graveyard_trigger_text(&mut self, trigger: &Trigger) -> String {
        let kind = Kind::Card(None);
        let (word, card) = match self.batched_subject(trigger, kind) {
            Some(card) => ("whenever", card),
            None => match trigger.subject {
                Subject::A(filter) => ("whenever", self.noun(filter, kind).indefinite(kind)),
                Subject::Another(filter) => (
                    "whenever",
                    format!("another {}", self.noun(filter, kind).singular(kind)),
                ),
                Subject::This
                | Subject::AttachedTo
                | Subject::Carried(_)
                | Subject::AttackingYouOrYourPlaneswalkers
                | Subject::ThisOr(_) => ("when", self.this.clone()),
            },
        };
        let graveyard = format!("{} graveyard", self.zone_owner(trigger.whose));
        let TriggerEvent::PutIntoGraveyard { from } = trigger.event else {
            return format!("{word} {card} leaves {graveyard}");
        };
        let from = match from {
            None => "anywhere".to_owned(),
            Some(zone @ (Zone::Battlefield | Zone::Stack | Zone::Merged | Zone::Command)) => {
                format!("the {}", zone_name(zone))
            }
            Some(zone @ (Zone::Exile | Zone::Nowhere)) => zone_name(zone).to_owned(),
            Some(zone @ (Zone::Library | Zone::Hand | Zone::Graveyard)) => {
                let whose = match trigger.whose {
                    Players::You => "your",
                    Players::EachPlayer => "a",
                    Players::EachOpponent
                    | Players::Target(_)
                    | Players::ControllerOf(_)
                    | Players::OwnerOf(_)
                    | Players::Enchanted
                    | Players::DefendingPlayer
                    | Players::GiftRecipient
                    | Players::ThatPlayer
                    | Players::SubgameNonwinners
                    | Players::EachOther(_) => "their",
                };
                format!("{whose} {}", zone_name(zone))
            }
        };
        let verb = if trigger.batched { "are" } else { "is" };
        format!("{word} {card} {verb} put into {graveyard} from {from}")
    }

    /// The plural subject of a trigger that counts a simultaneous zone change once.
    fn batched_subject(&mut self, trigger: &Trigger, kind: Kind) -> Option<String> {
        if !trigger.batched {
            return None;
        }
        let (other, filter) = match trigger.subject {
            Subject::A(filter) => ("", filter),
            Subject::Another(filter) => ("other ", filter),
            Subject::This
            | Subject::AttachedTo
            | Subject::Carried(_)
            | Subject::AttackingYouOrYourPlaneswalkers
            | Subject::ThisOr(_) => {
                return None;
            }
        };
        let whose = match (trigger.event, trigger.whose) {
            (TriggerEvent::Dies | TriggerEvent::Leaves, Players::You) => " you control",
            (TriggerEvent::Dies | TriggerEvent::Leaves, Players::EachOpponent) => {
                " your opponents control"
            }
            _ => "",
        };
        let objects = self.noun(filter, kind).plural(kind);
        Some(format!("one or more {other}{objects}{whose}"))
    }

    /// The player a trigger is about, and whether the verb after takes an "s": "you",
    /// "an opponent", "a player".
    fn trigger_player(&mut self, whose: Players) -> (String, bool) {
        match whose {
            Players::You => ("you".to_owned(), false),
            Players::EachOpponent => ("an opponent".to_owned(), true),
            Players::EachPlayer => ("a player".to_owned(), true),
            other @ (Players::Target(_)
            | Players::ControllerOf(_)
            | Players::OwnerOf(_)
            | Players::Enchanted
            | Players::DefendingPlayer
            | Players::GiftRecipient
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::EachOther(_)) => (self.player(other), true),
        }
    }

    /// Whose step it is: "your upkeep", "each opponent's upkeep", "each end step", and for
    /// a delayed trigger "the next end step", "your next main phase" or "that turn's end step"
    /// (CR 603.7).
    fn whose_step(&mut self, trigger: &Trigger, step: &str) -> String {
        if trigger.exact_turn {
            return format!("that turn's {step}");
        }
        if trigger.next_turn {
            return format!("the next turn's {step}");
        }
        match (trigger.whose, trigger.delayed) {
            (Players::You, true) => format!("your next {step}"),
            (Players::EachPlayer, true) => format!("the next {step}"),
            (other, true) => format!("{} next {step}", self.possessive(other)),
            (Players::You, false) => format!("your {step}"),
            (Players::EachOpponent, false) => format!("each opponent's {step}"),
            (Players::EachPlayer, false) => format!("each {step}"),
            (other, false) => format!("{} {step}", self.possessive(other)),
        }
    }
}

/// The card a draw trigger is about: "a card", "a card except the first one you draw in each
/// of your draw steps", "your third card each turn".
fn drawn_card(draws: Draws, whose: Players) -> String {
    match (draws, whose) {
        (Draws::Each, _) => "a card".to_owned(),
        (Draws::ExceptFirstInDrawStep, Players::You) => {
            "a card except the first one you draw in each of your draw steps".to_owned()
        }
        (Draws::ExceptFirstInDrawStep, _) => {
            "a card except the first one they draw in each of their draw steps".to_owned()
        }
        (Draws::Nth(n), Players::You) => format!("your {} card each turn", ordinal(n)),
        (Draws::Nth(n), _) => format!("their {} card each turn", ordinal(n)),
    }
}

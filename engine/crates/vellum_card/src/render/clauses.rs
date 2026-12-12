//! How the clauses of an effect are written and joined: a clause about a player
//! ("draw a card", "each opponent loses 2 life"), an instruction you carry out on objects
//! ("destroy target creature"), and two instructions joined by ", then".

use super::Ctx;
use super::filters::Kind;
use super::joins::{joined_by_and, joined_by_then};
use super::words::{colors, list};
use crate::effect::{
    Amount, Condition, Effect, ExileMatch, LibraryPosition, Objects, Players, Regeneration,
};
use crate::filter::Filter;
use crate::ids::{TurnStep, Zone};
use crate::target::TargetKind;
use crate::trigger::{Subject, Trigger, TriggerEvent};

mod chosen;

impl Ctx {
    /// A clause about `player`: "draw a card" for you, "you may draw a card" after a "may",
    /// "each opponent loses 2 life" for another player. Within `rest`, a player's things are
    /// "your" or "their" things when they are the subject's.
    pub(super) fn clause(
        &mut self,
        player: Players,
        (base, third): (&str, &str),
        rest: impl FnOnce(&mut Ctx) -> String,
    ) -> String {
        let may = std::mem::take(&mut self.may);
        let continued = std::mem::take(&mut self.continued);
        let subject = (player != Players::You).then(|| self.player(player));
        self.other_subject |= subject.is_some();
        let saved = self.subject.replace(player);
        let rest = rest(self);
        self.subject = saved;
        let rest = if rest.is_empty() {
            rest
        } else {
            format!(" {rest}")
        };
        match (subject, may) {
            (Some(_), false) if continued => format!("{third}{rest}"),
            (None, false) if self.state_you => format!("you {base}{rest}"),
            (None, false) => format!("{base}{rest}"),
            (None, true) => format!("you may {base}{rest}"),
            (Some(who), false) => format!("{who} {third}{rest}"),
            (Some(who), true) => format!("{who} may {base}{rest}"),
        }
    }

    /// A clause that says "you" where another would say nothing: "you gain 2 life", "you
    /// win the game", as Oracle text words these.
    pub(super) fn stated(
        &mut self,
        player: Players,
        verb: (&str, &str),
        rest: impl FnOnce(&mut Ctx) -> String,
    ) -> String {
        let plain = player == Players::You && !self.may && !self.continued && !self.state_you;
        let clause = self.clause(player, verb, rest);
        if plain {
            format!("you {clause}")
        } else {
            clause
        }
    }

    /// "Each player shuffles ...": the players as the subject of each clause about one of
    /// them, or "for each opponent, ..." when the clauses are about someone else.
    pub(super) fn for_each_player(&mut self, players: Players, effect: &Effect) -> Vec<String> {
        // "Each player returns to the battlefield all cards they own exiled with it" (Parallax
        // Wave, Parallax Tide): each player's own cards among those exiled with this permanent
        // return, as the card says it, rather than as one group "under their owners' control".
        if players == Players::EachPlayer
            && let Effect::ReturnToBattlefield(Objects::Matching(
                Objects::ExiledWithThis,
                Filter::Owned(Players::You),
            )) = effect
        {
            return vec![
                "each player returns to the battlefield all cards they own exiled with it"
                    .to_owned(),
            ];
        }
        if subject_of(effect) == Some(Players::ThatPlayer) {
            let saved = self.group.replace(players);
            let clauses = self.effect(effect);
            self.group = saved;
            return clauses;
        }
        let each = match players {
            Players::EachOpponent => "opponent".to_owned(),
            Players::EachPlayer => "player".to_owned(),
            other @ (Players::You
            | Players::Target(_)
            | Players::ControllerOf(_)
            | Players::OwnerOf(_)
            | Players::Enchanted
            | Players::DefendingPlayer
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::EachOther(_)) => self.player(other),
        };
        let mut clauses = self.effect(effect);
        prefix(&mut clauses, &format!("for each {each}, "));
        clauses
    }

    /// "For each of those cards, [effect]", where the effect names the card it is being done
    /// for as "the card" ([`Objects::Each`]). An effect unless you pay a cost is said as the
    /// choice it is, the cost first and then the effect, which CR 118.12a says means the same.
    pub(super) fn for_each_object(&mut self, objects: Objects, effect: &Effect) -> Vec<String> {
        let (each, reference) = if let Objects::All { zone, filter } = objects {
            (self.every_object(zone, filter, false), "it")
        } else if objects == Objects::Those {
            ("of those cards".to_owned(), "the card")
        } else {
            (format!("of {}", self.objects(objects)), "the card")
        };
        let saved = self.each.replace(super::EachObject {
            yours: objects == Objects::Those && self.those_yours,
            reference,
        });
        let mut clauses = if let Effect::Unless {
            effect,
            player: Players::You,
            cost,
        } = *effect
        {
            let pay = self.unless(Players::You, "you", cost);
            let pay = pay.strip_prefix("you ").unwrap_or(&pay).to_owned();
            let mut clauses = self.effect(effect);
            prefix(&mut clauses, &format!("{pay} or "));
            clauses
        } else {
            self.effect(effect)
        };
        self.each = saved;
        prefix(&mut clauses, &format!("for each {each}, "));
        clauses
    }

    /// "Draw two cards", or "draw two additional cards" in an ability that triggers at the
    /// beginning of a draw step, beside the draw the turn-based action makes.
    pub(super) fn draw(&mut self, player: Players, count: Amount) -> String {
        let additional = self
            .trigger
            .is_some_and(|trigger| matches!(trigger.event, TriggerEvent::Step(TurnStep::Draw)));
        if !additional {
            return self.cards(player, ("draw", "draws"), count);
        }
        self.discarded = None;
        self.those_named = None;
        let clause = self.clause(player, ("draw", "draws"), |c| {
            if matches!(count, Amount::Fixed(1)) {
                "an additional card".to_owned()
            } else {
                c.count_of(count, "additional card", "additional cards")
            }
        });
        self.plural = !matches!(count, Amount::Fixed(1));
        clause
    }

    /// A conditional instruction, followed by its alternative when it has one.
    pub(super) fn conditional(
        &mut self,
        condition: Condition,
        then: &Effect,
        otherwise: Option<&Effect>,
        previous: Option<&Effect>,
    ) -> Vec<String> {
        if otherwise.is_none()
            && let Condition::Not(inner @ Condition::AttackedThisTurn(_)) = condition
        {
            let unless = self.condition(*inner);
            let mut clauses = self.effect(then);
            match clauses.first_mut() {
                Some(first) => {
                    first.push_str(" unless ");
                    first.push_str(&unless);
                }
                None => clauses.push(format!("unless {unless}")),
            }
            return clauses;
        }
        // When the effect acts on the same target it checks, introduce the target first:
        // "Counter target spell if it's blue."
        if otherwise.is_none()
            && let Condition::Is(target @ Objects::Target(spec), Filter::ColorWords(color_words)) =
                condition
            && !self.target_is_plural(spec)
            && let Effect::Counter(affected)
            | Effect::Destroy {
                objects: affected,
                regeneration: Regeneration::Allowed,
            } = *then
            && affected == target
        {
            let color = list(&colors(color_words.read(&self.words)), "or");
            let mut clauses = self.effect(then);
            clauses[0].push_str(" if it's ");
            clauses[0].push_str(&color);
            return clauses;
        }
        if otherwise.is_none()
            && let Condition::Is(Objects::AttachedTo, filter) = condition
            && let Some(clauses) = self.may_pay_if_attached(filter, then)
        {
            return clauses;
        }
        if let Some(clauses) = self.draw_instead_if_blessed(condition, then, otherwise) {
            return clauses;
        }
        let cast_trigger = self.trigger.is_some_and(|trigger| trigger.event.is_cast());
        let did = matches!(condition, Condition::Did);
        // After a clause about another player, the outcome of a condition about a card says
        // who acts: "If a card with the chosen name was milled this way, you draw two cards."
        let state_you = self.other_subject && matches!(condition, Condition::HasChosenName(_));
        // "You may play the exiled card ... if a library has twenty or fewer cards in it."
        let trailing = otherwise.is_none()
            && matches!(
                condition,
                Condition::CastSpellOfColor(..) | Condition::Compare(Amount::Fewest(..), ..)
            );
        // "Create a 1/1 white Cat creature token. Then if you have the city's blessing, ...":
        // a check of the city's blessing after another instruction starts its own sentence
        // with "Then", because that instruction can be what gives the blessing.
        let then_blessing = previous.is_some()
            && matches!(
                condition,
                Condition::Holds(_, crate::PlayerDesignation::CitysBlessing)
            );
        // A condition about the object's own counters names it, so the instruction after says
        // "it": "If there are no mining counters on this land, sacrifice it."
        let names_this = matches!(
            condition,
            Condition::Compare(crate::Amount::Counters(Objects::This, _), ..)
        );
        let condition = self.condition_after(condition, previous);
        let saved = std::mem::replace(&mut self.state_you, state_you);
        let saved_it = self.this_is_it;
        self.this_is_it |= names_this;
        let mut clauses = self.effect(then);
        self.this_is_it = saved_it;
        if did
            && cast_trigger
            && let Effect::MayCast {
                player: Players::ThatPlayer,
                ..
            } = then
            && let Some(clause) = clauses.first_mut()
            && let Some(cast) = clause.strip_prefix("that player ")
        {
            *clause = format!("if the player does, they {cast}");
        } else if trailing && let [clause] = &mut clauses[..] {
            clause.push_str(" if ");
            clause.push_str(&condition);
        } else {
            let then = if then_blessing { "then " } else { "" };
            prefix(&mut clauses, &format!("{then}if {condition}, "));
        }
        if let Some(otherwise) = otherwise {
            let mut more = self.effect(otherwise);
            prefix(&mut more, "otherwise, ");
            clauses.extend(more);
        }
        self.state_you = saved;
        clauses
    }

    /// A player casts a spell, optionally specifying its previous zone.
    pub(super) fn cast_trigger_text(
        &mut self,
        trigger: &Trigger,
        cast: &str,
        from: Option<Zone>,
    ) -> String {
        use super::words::ordinal;
        use crate::trigger::CastNumber;

        if let Some(number) = trigger.cast_number {
            return match number {
                CastNumber::InTurn(n) => {
                    format!("whenever the {} spell of a turn is cast", ordinal(n))
                }
                CastNumber::ByCaster(n) => {
                    format!("whenever {cast} their {} spell each turn", ordinal(n))
                }
            };
        }

        let spell = match trigger.subject {
            Subject::A(filter) => self.noun(filter, Kind::Spell).indefinite(Kind::Spell),
            Subject::Another(filter) => {
                format!(
                    "another {}",
                    self.noun(filter, Kind::Spell).singular(Kind::Spell)
                )
            }
            // Only the player who casts a spell controls its cast trigger, so Oracle text says
            // "When you cast this spell".
            Subject::This if from.is_none() => return "when you cast this spell".to_owned(),
            Subject::This => self.this.clone(),
            Subject::AttachedTo => self.attached_to(),
            Subject::AttackingYouOrYourPlaneswalkers | Subject::Carried(_) | Subject::ThisOr(_) => {
                unreachable!("the card table refuses this subject for a cast trigger")
            }
        };
        if let Some(zone) = from {
            let name = super::filters::zone_name(zone);
            if zone == Zone::Hand {
                let whose = if trigger.whose == Players::You {
                    "your"
                } else {
                    "their"
                };
                format!("whenever {cast} {spell} from {whose} {name}")
            } else {
                format!("whenever {cast} {spell} from {name}")
            }
        } else {
            format!("whenever {cast} {spell}")
        }
    }

    /// An optional cast from the cards the previous instruction made available.
    pub(super) fn cast_offer(
        &mut self,
        player: Players,
        card: Objects,
        free: bool,
        free_below: Option<Amount>,
    ) -> Vec<String> {
        self.may = true;
        vec![self.clause(player, ("cast", "casts"), |c| {
            let name = c.objects(card);
            let mut cast = if matches!(card, Objects::ExceptThose(&Objects::ExiledWithThis)) {
                format!("a spell from among {name}")
            } else {
                name
            };
            if free {
                cast.push_str(" without paying its mana cost");
            }
            if let Some(below) = free_below {
                let limit = c.amount(below);
                format!("{cast} if the resulting spell's mana value is less than {limit}")
            } else {
                cast
            }
        })]
    }

    /// Each instruction's clauses in turn, two that Oracle text joins with ", then" joined
    /// so: "draw a card, then discard a card".
    pub(super) fn sequence(&mut self, effects: &[Effect]) -> Vec<String> {
        if let Some(clauses) = Self::choose_exiled_to_play(effects) {
            return clauses;
        }

        if let Some(clauses) = self.exile_until_then_bottom(effects) {
            return clauses;
        }
        if let Some(clauses) = self.revealed_then(effects) {
            return clauses;
        }
        if let Some(clauses) = self.each_player_steps(effects) {
            return clauses;
        }
        if let Some(clause) = self
            .control_and_haste(effects)
            .or_else(|| self.tap_and_counters(effects))
            .or_else(|| self.chosen_sacrifice(effects))
        {
            return vec![clause];
        }
        let mut clauses: Vec<String> = Vec::new();
        let mut previous: Option<&Effect> = None;
        let mut effects = effects.iter().peekable();
        while let Some(effect) = effects.next() {
            if let Some(clause) = effects.peek().and_then(|&next| {
                self.hidden_put(effect, next)
                    .or_else(|| self.chosen_put(previous, effect, next))
                    .or_else(|| self.chosen_exile(effect, next))
                    .or_else(|| self.chosen_return_to_hand(effect, next))
                    .or_else(|| self.chosen_at_random(effect, next))
                    .or_else(|| self.revealed_hand_discard_all(effect, next))
                    .or_else(|| self.grant_hexproof_together(effect, next))
            }) {
                effects.next();
                let then = previous.is_some_and(|before| joined_by_then(before, effect));
                push_joined(&mut clauses, clause, then);
                previous = None;
                continue;
            }
            let then = previous.is_some_and(|before| joined_by_then(before, effect));
            let and = previous.is_some_and(|before| joined_by_and(before, effect));
            // "Draw three cards. Then discard two cards unless you discard a basic land
            // card": an instruction Oracle would join with ", then" starts a sentence of its
            // own with "Then" when an "unless" follows it.
            let then_unless = previous.is_some_and(|before| {
                matches!(
                    effect,
                    Effect::Unless { effect: inner, .. }
                        | Effect::If {
                            condition: Condition::Not(Condition::AttackedThisTurn(_)),
                            then: inner,
                            otherwise: None,
                        }
                        if joined_by_then(before, inner)
                )
            });
            let joined_gain = and && matches!(effect, Effect::AddPlayerCounters { .. });
            self.continued =
                (then || joined_gain) && previous.and_then(subject_of) == subject_of(effect);
            let mut more = self.sequence_step(previous, effect);
            self.continued = false;
            if then
                && let Some(last) = clauses.last_mut()
                && !more.is_empty()
            {
                last.push_str(", then ");
                last.push_str(&more.remove(0));
            } else if and
                && let Some(last) = clauses.last_mut()
                && !more.is_empty()
            {
                last.push_str(" and ");
                last.push_str(&more.remove(0));
            }
            let after_another_instruction = previous.is_some()
                && matches!(effect, Effect::Amass { .. } | Effect::Shuffle { .. });
            if (then_unless || after_another_instruction)
                && let Some(first) = more.first_mut()
            {
                *first = format!("then {first}");
            }
            clauses.extend(more);
            previous = Some(effect);
        }
        clauses
    }

    /// Whether an instruction, or one it may do, creates a token: what "if you didn't create a
    /// token this way" after it asks about.
    fn creates_tokens(effect: &Effect) -> bool {
        match effect {
            Effect::CreateCopies { .. }
            | Effect::CreateTokens { .. }
            | Effect::CreateTappedTokens { .. }
            | Effect::CreateAttackingTokens { .. } => true,
            Effect::Sequence(effects) => effects.iter().any(Ctx::creates_tokens),
            Effect::If { then, .. } => Ctx::creates_tokens(then),
            _ => false,
        }
    }

    /// Render an instruction whose wording can depend on the preceding instruction.
    fn sequence_step(&mut self, previous: Option<&Effect>, effect: &Effect) -> Vec<String> {
        match (previous, effect) {
            (
                Some(
                    Effect::CreateCopies { count, .. }
                    | Effect::CreateTokens { count, .. }
                    | Effect::CreateTappedTokens { count, .. }
                    | Effect::CreateAttackingTokens { count, .. },
                ),
                Effect::Delay {
                    ability,
                    object: Some(Objects::Those),
                    ..
                },
            ) => self.delay(*ability, Some(*count != Amount::Fixed(1))),
            (
                Some(Effect::CreateTokens { token, .. }),
                Effect::Reflexive {
                    condition: Some(Condition::Is(Objects::Those, Filter::Named(name))),
                    ability,
                    ..
                },
            ) if token.name == *name => self.reflexive(Some(Condition::Did), *ability),
            (
                Some(Effect::DealDamage { .. }),
                Effect::If {
                    condition: Condition::Did,
                    then,
                    otherwise: None,
                },
            ) if let Some(clauses) = Ctx::dealt_damage_this_way(then) => clauses,
            (
                Some(before),
                Effect::If {
                    condition: Condition::Not(Condition::Did),
                    then,
                    otherwise: None,
                },
            ) if Ctx::creates_tokens(before) => {
                let mut clauses = self.effect(then);
                prefix(&mut clauses, "if you didn't create a token this way, ");
                clauses
            }
            (
                _,
                Effect::If {
                    condition,
                    then,
                    otherwise,
                },
            ) => self.conditional(*condition, then, *otherwise, previous),
            _ => self.effect(effect),
        }
    }

    /// "Exile cards until one shares a type with that spell, then put all cards exiled
    /// this way on the bottom of the library in a random order".
    fn exile_until_then_bottom(&mut self, effects: &[Effect]) -> Option<Vec<String>> {
        if let [
            Effect::ExileUntil {
                player: Players::ThatPlayer,
                matching: ExileMatch::SharesTypeWithTriggeringSpell,
                when_found,
            },
            Effect::PutIntoLibrary {
                objects: Objects::Those,
                position: LibraryPosition::BottomRandom,
            },
        ] = effects
        {
            let mut clauses = self.exile_until_clauses(
                Players::ThatPlayer,
                ExileMatch::SharesTypeWithTriggeringSpell,
                when_found,
            );
            clauses.push(format!(
                "then they put all cards exiled with {} on the bottom of their library in a random order",
                self.this,
            ));
            return Some(clauses);
        }
        None
    }

    /// The verb for the clause being written: `base` for you or after "may", `third`
    /// otherwise.
    pub(super) fn verb<'a>(&self, base: &'a str, third: &'a str) -> &'a str {
        match self.subject {
            Some(Players::You) | None => base,
            Some(_) => third,
        }
    }

    /// "Destroy target creature", an instruction you carry out on objects, with `rest` after
    /// them. What it acted on is what "it" or "them" means next.
    pub(super) fn acts(&mut self, verb: (&str, &str), objects: Objects, rest: &str) -> String {
        // What this instruction acts on is what "those" means next, not a discarded card.
        self.discarded = None;
        self.those_named = None;
        let plural = self.is_plural(objects);
        let clause = self.clause(Players::You, verb, |c| {
            format!("{}{rest}", c.moved(objects))
        });
        self.plural = plural;
        clause
    }

    /// Objects an instruction moves: a whole zone is "all cards from target player's
    /// library".
    pub(super) fn moved(&mut self, objects: Objects) -> String {
        match objects {
            // "Exile target player's graveyard": a graveyard is named whole.
            Objects::InZoneOf {
                zone: crate::Zone::Graveyard,
                players,
                filter: crate::Filter::Any,
            } => format!("{} graveyard", self.possessive(*players)),
            Objects::InZoneOf {
                zone,
                players,
                filter: crate::Filter::Any,
            } => format!(
                "all cards from {} {}",
                self.possessive(*players),
                super::filters::zone_name(zone)
            ),
            other @ (Objects::This
            | Objects::Target(_)
            | Objects::AttachedTo
            | Objects::Those
            | Objects::Each
            | Objects::LastOfThose
            | Objects::TriggeredOn
            | Objects::TriggeredOnIn(_)
            | Objects::ExiledWithThis
            | Objects::LibraryTop { .. }
            | Objects::Matching(..)
            | Objects::ExceptThose(_)
            | Objects::PutOntoBattlefieldWithThis
            | Objects::Convoked
            | Objects::DrawnThisTurn(_)
            | Objects::Carried
            | Objects::CarriedYouControl
            | Objects::All { .. }
            | Objects::InZoneOf { .. }
            | Objects::CardsIn { .. }
            | Objects::Everywhere(_)
            | Objects::Paid(_)
            | Objects::Other(_)) => self.taken_from(other),
        }
    }

    /// Objects an instruction takes from where they are, as in "exile target creature card
    /// from a graveyard" or "you may cast target sorcery card from your graveyard".
    pub(super) fn taken_from(&mut self, objects: Objects) -> String {
        let own = self.own_graveyard_target(objects);
        let first_graveyard_target = matches!(objects, Objects::Target(spec) if
            self.mentioned.get(spec.index()) == Some(&false)
                && self.targets.get(spec.index()).is_some_and(|t| t.kind == TargetKind::GraveyardCard));
        let mut said = self.objects(objects);
        if own {
            return said.replacen(" in your graveyard", " from your graveyard", 1);
        }
        if first_graveyard_target && !said.ends_with(" graveyard") {
            // "Exile up to X target cards from graveyards": X targets may come from several.
            let several = matches!(objects, Objects::Target(spec)
                if self.targets.get(spec.index()).is_some_and(|t| t.up_to_x || t.up_to_carried));
            said.push_str(if several {
                " from graveyards"
            } else {
                " from a graveyard"
            });
        }
        said
    }

    /// "Draw two cards", "target player mills two cards".
    pub(super) fn cards(&mut self, player: Players, verb: (&str, &str), count: Amount) -> String {
        self.discarded = None;
        self.those_named = None;
        let clause = self.clause(player, verb, |c| c.count_of(count, "card", "cards"));
        self.plural = !matches!(count, Amount::Fixed(1));
        clause
    }
}

/// Puts `words` before the first clause.
pub(super) fn prefix(clauses: &mut [String], words: &str) {
    if let Some(first) = clauses.first_mut() {
        *first = format!("{words}{}", super::words::uncapitalized(first));
    }
}

/// An action said of another player: "discard a card" becomes "discards a card".
pub(super) fn third_person(action: &str) -> String {
    match action.split_once(' ') {
        Some((verb, rest)) => format!("{verb}s {rest}"),
        None => format!("{action}s"),
    }
}

/// Adds `clause` to `clauses`, joined to the last with ", then" where `then` says so:
/// "Choose a nonland card name, then target player reveals their hand".
fn push_joined(clauses: &mut Vec<String>, clause: String, then: bool) {
    match clauses.last_mut() {
        Some(last) if then => {
            last.push_str(", then ");
            last.push_str(&clause);
        }
        _ => clauses.push(clause),
    }
}

/// The player an instruction is about, when it is one a player carries out.
#[allow(clippy::too_many_lines, reason = "each effect is listed")]
pub(super) fn subject_of(effect: &Effect) -> Option<Players> {
    match *effect {
        Effect::Keyword(keyword) => keyword.subject(),
        Effect::Sequence(effects) => effects.first().and_then(subject_of),
        Effect::May { effect, .. } | Effect::Unless { effect, .. } => subject_of(effect),
        Effect::If { then, .. } => subject_of(then),
        Effect::Repeat { body, .. } => subject_of(body),
        Effect::SearchZones { searcher, .. } => Some(searcher),
        Effect::KeepByTypeSacrificeRest { players, .. } => Some(players),
        Effect::Choose { player, .. }
        | Effect::ChooseCards { player, .. }
        | Effect::SacrificeChosen { player, .. }
        | Effect::ChooseValue { player, .. }
        | Effect::LookAt { player, .. }
        | Effect::PutBack { player, .. }
        | Effect::PutAnyOnBottom { player }
        | Effect::Shuffle { player }
        | Effect::ShuffleInto { player, .. }
        | Effect::Dig { player, .. }
        | Effect::ExileUntil { player, .. }
        | Effect::RevealUntil { player, .. }
        | Effect::Fateseal { player, .. }
        | Effect::Search { player, .. }
        | Effect::Draw { player, .. }
        | Effect::Discard { player, .. }
        | Effect::DiscardUpTo { player, .. }
        | Effect::DiscardAtRandom { player, .. }
        | Effect::Mill { player, .. }
        | Effect::Scry { player, .. }
        | Effect::Surveil { player, .. }
        | Effect::GainLife { player, .. }
        | Effect::LoseLife { player, .. }
        | Effect::CreateTokens { player, .. }
        | Effect::CreateTappedTokens { player, .. }
        | Effect::CreateAttackingTokens { player, .. }
        | Effect::CreateCopies { player, .. }
        | Effect::AddMana { player, .. }
        | Effect::AddManaOfKind { player, .. }
        | Effect::AddManaInAnyCombination { player, .. }
        | Effect::AddManaOfOneColor { player, .. }
        | Effect::AddProduct { player, .. }
        | Effect::PermitCast { player, .. }
        | Effect::MayCast { player, .. }
        | Effect::UntapUpTo { player, .. }
        | Effect::AddPlayerCounters { player, .. }
        | Effect::MayPayCounters { player, .. }
        | Effect::MayPayAnyCounters { player, .. }
        | Effect::MayPay { player, .. }
        | Effect::GetEmblem { player, .. }
        | Effect::Amass { player, .. }
        | Effect::ManifestDread(player)
        | Effect::FlipCoin(player)
        | Effect::WinGame(player)
        | Effect::TakeDesignation { player, .. }
        | Effect::VentureIntoUndercity { player }
        | Effect::Venture { player }
        | Effect::LoseGame(player)
        | Effect::ExtraTurn(player, _) => Some(player),
        Effect::MarkAbilityUsed
        | Effect::Proliferate
        | Effect::ItBecomes(_)
        | Effect::Subgame
        | Effect::CumulativeUpkeep
        | Effect::OnStack(_)
        | Effect::EndTurn
        | Effect::AdditionalStep(_)
        | Effect::AdditionalPhases { .. }
        | Effect::RestartGame { .. } => None,
        Effect::ForEachPlayer { .. }
        | Effect::ForEachObject { .. }
        | Effect::ChooseAtRandom(_)
        | Effect::Counter(_)
        | Effect::CopySpell { .. }
        | Effect::CounterInto { .. }
        | Effect::Destroy { .. }
        | Effect::Regenerate(_)
        | Effect::Tap(_)
        | Effect::Untap(_)
        | Effect::SkipNextUntap(_)
        | Effect::Unattach(_)
        | Effect::PhaseOut(_)
        | Effect::Goad(_)
        | Effect::SetPrepared { .. }
        | Effect::Exile(_)
        | Effect::ExileUntilThisLeaves(_)
        | Effect::ExileLinked(_)
        | Effect::Sacrifice(_)
        | Effect::ReturnToHand(_)
        | Effect::PutIntoGraveyard(_)
        | Effect::ReturnToBattlefield(_)
        | Effect::PutOntoBattlefield(_)
        | Effect::ReturnTransformed { .. }
        | Effect::Transform(_)
        | Effect::Meld(_)
        | Effect::Flip(_)
        | Effect::Reveal(_)
        | Effect::DiscardCards(_)
        | Effect::PutIntoLibrary { .. }
        | Effect::Explore(_)
        | Effect::Mutate(_)
        | Effect::DealDamage { .. }
        | Effect::PreventDamage { .. }
        | Effect::AddCounters { .. }
        | Effect::Earthbend { .. }
        | Effect::RemoveCounters { .. }
        | Effect::RemoveAllCounters(_)
        | Effect::DoubleCounters { .. }
        | Effect::Monstrosity(_)
        | Effect::Adapt(_)
        | Effect::Modify { .. }
        | Effect::ChangeText { .. }
        | Effect::ExchangeControl(..)
        | Effect::Fight(..)
        | Effect::BecomeCopy { .. }
        | Effect::Attach { .. }
        | Effect::ChangeRule { .. }
        | Effect::ChangeMana { .. }
        | Effect::GainFlashback(_)
        | Effect::ControlPlayer(_)
        | Effect::Wish { .. }
        | Effect::Delay { .. }
        | Effect::GrantTrigger { .. }
        | Effect::Reflexive { .. } => Some(Players::You),
    }
}

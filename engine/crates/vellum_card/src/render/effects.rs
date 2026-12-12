//! One template per [`Effect`] instruction: what it says, as the clauses of a spell or an
//! ability ([CR 608.2c](https://yawgatog.com/resources/magic-rules/#R6082c)): "The controller
//! of the spell or ability follows its instructions in the order written."
//!
//! [`Ctx::effect`] names every instruction once and hands it to the template for its kind:
//! instructions that hold others (here), moves by what happens to an object (`moves.rs`) and
//! by where it goes (`zones.rs`), what a player gets or loses (`resources.rs`), permissions
//! and rule changes (`permissions.rs`), copies (`copies.rs`), continuous effects
//! (`modify.rs`), damage and its prevention (`prevention.rs`), and turns (`phases.rs`).

use super::clauses::{prefix, subject_of, third_person};
use super::filters::Kind;
use super::words::{duration_suffix, list, types as type_words, with_article};
use super::{Ctx, conditions::time_of_day};
use crate::ability::Behavior;
use crate::characteristics::Types;
use crate::continuous::Duration;
use crate::cost::{Cost, CostAction, CostPart};
use crate::counter::CounterKind;
use crate::effect::{Amount, Condition, Effect, Objects, Players, Stop};
use crate::filter::Filter;

impl Ctx {
    /// The clauses an effect says, each a sentence once capitalized and closed: "draw three
    /// cards", "put two cards from your hand on top of your library in any order".
    #[allow(clippy::too_many_lines)] // One exhaustive match, a line or two per instruction.
    pub(super) fn effect(&mut self, effect: &Effect) -> Vec<String> {
        match *effect {
            Effect::MarkAbilityUsed => Vec::new(),
            Effect::Keyword(keyword) => self.keyword_effect(keyword),
            // The keyword line says the whole ability; this is its reminder's effect.
            Effect::OnStack(crate::StackEffect::Ward) => vec![
                "counter that spell or ability unless that player pays the ward cost".to_owned(),
            ],
            Effect::OnStack(crate::StackEffect::ChangeTargets { of, how }) => {
                vec![self.change_targets(of, how)]
            }
            Effect::Proliferate => vec!["proliferate".to_owned()],
            Effect::ItBecomes(time) => vec![format!("it becomes {}", time_of_day(time))],
            Effect::ChangeSpeed { player, by } => vec![self.speed_change(player, by)],
            // Instructions that hold others.
            Effect::Sequence(effects) => self.sequence(effects),
            Effect::If {
                condition,
                then,
                otherwise,
            } => self.conditional(condition, then, otherwise, None),
            Effect::May { player, effect } => self.may(player, effect),
            Effect::Unless {
                effect,
                player,
                cost,
            } => self.unless_clauses(effect, player, cost),
            Effect::ForEachPlayer { players, effect } => self.for_each_player(players, effect),
            Effect::ForEachObject { objects, effect } => self.for_each_object(objects, effect),
            Effect::Repeat { player, body, stop } => self.repeat(player, body, stop),
            Effect::Choose {
                player,
                among,
                optional,
                ..
            } => self.choose(player, among, optional),
            Effect::ChooseCards {
                player,
                among,
                count,
                prompt,
            } => self.choose_cards(player, among, count, prompt),
            Effect::ChooseValue {
                player,
                kind,
                among: None,
            } => {
                let what = super::replacements::chosen_kind(kind);
                vec![self.clause(player, ("choose", "chooses"), |_| what.to_owned())]
            }
            // "Choose a nonland card name", as Cabal Therapy says.
            Effect::ChooseValue {
                player,
                among: Some(among),
                ..
            } => {
                let kind = super::filters::Kind::Card(None);
                let what = format!("{} name", self.noun(*among, kind).indefinite(kind));
                vec![self.clause(player, ("choose", "chooses"), |_| what)]
            }
            Effect::ChooseAtRandom(among) => self.choose_at_random(among),
            // Spells on the stack.
            Effect::Counter(spells) => vec![self.acts(("counter", "counters"), spells, "")],
            Effect::CounterInto { spells, zone } => self.counter_into(spells, zone),
            Effect::CopySpell {
                spells,
                count,
                except,
                new_targets,
            } => self.copy_spell(spells, count, except, new_targets),
            // Permanents, where they are.
            Effect::Regenerate(objects) => {
                vec![self.acts(("regenerate", "regenerates"), objects, "")]
            }
            Effect::Tap(objects) => vec![format!("tap {}", self.objects(objects))],
            Effect::Untap(objects) => vec![self.acts(("untap", "untaps"), objects, "")],
            Effect::PhaseOut(objects) => vec![self.phase_out(objects)],
            Effect::SkipNextUntap(objects) => vec![self.skip_next_untap(objects)],
            Effect::Unattach(objects) => vec![format!("unattach {}", self.objects(objects))],
            Effect::Goad(objects) => vec![self.goad(objects)],
            Effect::SetPrepared { objects, prepared } => {
                vec![self.set_prepared(objects, prepared)]
            }
            Effect::Attach { objects, to } => {
                let host = self.objects(to);
                vec![self.acts(("attach", "attaches"), objects, &format!(" to {host}"))]
            }
            Effect::ExchangeControl(first, second) => {
                let (first, second) = (self.objects(first), self.objects(second));
                vec![format!("exchange control of {first} and {second}")]
            }
            Effect::Fight(first, second) => {
                let first = self.objects(first);
                // A target an earlier "choose" clause named: "fight that creature".
                let named_before = matches!(second, Objects::Target(n)
                    if self.mentioned.get(n.index()) == Some(&true));
                let second = if named_before {
                    "that creature".to_owned()
                } else {
                    self.objects(second)
                };
                // Inside a "may", "[player] may have" goes before the bare verb: "you may have
                // this creature fight that creature".
                let verb = if self.may { "fight" } else { "fights" };
                vec![format!("{first} {verb} {second}")]
            }
            Effect::Transform(objects) => vec![self.acts(("transform", "transforms"), objects, "")],
            // "Them" are this object and its partner, which the ability's condition named.
            Effect::Meld(_) => vec![format!(
                "exile them, then meld them into {}",
                self.meld.map_or("[its meld result]", |(_, into)| into)
            )],
            Effect::Flip(objects) => vec![self.acts(("flip", "flips"), objects, "")],
            Effect::Explore(objects) => {
                let verb = if self.is_plural(objects) {
                    "explore"
                } else {
                    "explores"
                };
                vec![format!("{} {verb}", self.objects(objects))]
            }
            // The reminder text of mutate, which no card prints as a line of its own.
            Effect::Mutate(objects) => vec![format!(
                "put this spell over or under {}. They mutate into the creature on top plus all \
                 abilities from under it",
                self.objects(objects)
            )],
            // Moves by what happens to an object.
            Effect::Destroy {
                objects,
                regeneration,
            } => self.destroy(objects, regeneration),
            Effect::Exile(objects) | Effect::ExileLinked(objects) => self.exile_clauses(objects),
            Effect::ExileUntilThisLeaves(objects) => {
                let until = format!(" until {} leaves the battlefield", self.this);
                vec![self.acts(("exile", "exiles"), objects, &until)]
            }
            // "That creature's controller sacrifices it": a delayed ability's permanent may be
            // another player's, who sacrifices it. CR 701.21a: "To sacrifice a permanent, its
            // controller moves it from the battlefield directly to its owner's graveyard."
            Effect::Sacrifice(Objects::Carried) => {
                vec![format!(
                    "that {}'s controller sacrifices it",
                    self.carried_noun()
                )]
            }
            Effect::Sacrifice(objects) => {
                vec![self.acts(("sacrifice", "sacrifices"), objects, "")]
            }
            // "Each player sacrifices two creatures of their choice", and "you sacrifice two
            // lands", where the choice is plainly the reader's own.
            Effect::SacrificeChosen {
                player,
                filter,
                count,
                distinct_types,
                other,
            } => self.sacrifice_chosen(player, filter, count, distinct_types, other),
            Effect::KeepByTypeSacrificeRest {
                players,
                among,
                types,
            } => {
                vec![self.keep_by_type(players, among, types)]
            }
            Effect::ReturnToHand(objects) => self.return_to_hand(objects),
            Effect::PutIntoGraveyard(objects) => self.put_into_graveyard(objects),
            Effect::ReturnToBattlefield(objects) => {
                self.return_to_battlefield(objects, false, None)
            }
            Effect::ReturnTransformed { cards, under } => {
                self.return_to_battlefield(cards, true, under)
            }
            Effect::Search {
                player,
                filter,
                count,
                found,
            } => self.search(player, filter, count, found),
            Effect::SearchZones {
                searcher,
                owner,
                zones,
                filter,
                count,
                found,
            } => self.search_zones(searcher, *owner, zones, filter, count, found),
            Effect::Wish { filter } => self.wish(filter),
            // Moves by where an object goes, and looks at hidden cards.
            Effect::PutOntoBattlefield(onto) => vec![self.put_onto(onto)],
            Effect::PutIntoLibrary { objects, position } => {
                self.put_into_library(objects, position)
            }
            Effect::PutBack { player, count } => self.put_from_hand(player, Some(count)),
            Effect::PutAnyOnBottom { player } => self.put_from_hand(player, None),
            Effect::Shuffle { player } => {
                vec![self.clause(player, ("shuffle", "shuffles"), |c| {
                    if player == Players::You {
                        String::new()
                    } else {
                        format!("{} library", c.possessive(player))
                    }
                })]
            }
            // "Shuffle Green Sun's Zenith into its owner's library": the card is the one the
            // player is the owner of, so the clause names the owner after the card.
            Effect::ShuffleInto {
                player: Players::OwnerOf(owned),
                cards,
            } if owned == cards => {
                // A card's own triggered ability that works from the graveyard has already
                // named the card in its trigger, so the effect says "it" (Dread: "When Dread
                // is put into a graveyard from anywhere, shuffle it into its owner's library").
                let card = if cards == Objects::This && self.in_graveyard {
                    "it".to_owned()
                } else {
                    self.objects(cards)
                };
                vec![format!("shuffle {card} into its owner's library")]
            }
            Effect::ShuffleInto { player, cards } => {
                vec![self.clause(player, ("shuffle", "shuffles"), |c| {
                    let cards = c.objects(cards);
                    format!("{cards} into {} library", c.possessive(player))
                })]
            }
            Effect::ExileUntil {
                player,
                matching,
                when_found,
            } => self.exile_until_clauses(player, matching, when_found),
            Effect::RevealUntil { player, filter } => vec![self.reveal_until(player, filter)],
            Effect::Dig {
                player,
                look,
                take,
                top,
                top_optional,
                rest,
            } => self.dig(player, look, take, top, top_optional, rest),
            Effect::Fateseal {
                player,
                library,
                count,
            } => self.fateseal(player, library, count),
            Effect::LookAt { player, cards } => {
                vec![self.clause(player, ("look", "looks"), |c| {
                    format!("at {}", c.objects(cards))
                })]
            }
            Effect::Reveal(objects) => vec![self.acts(("reveal", "reveals"), objects, "")],
            Effect::ManifestDread(player) => {
                vec![
                    self.clause(player, ("manifest dread", "manifests dread"), |_| {
                        String::new()
                    }),
                ]
            }
            Effect::Amass {
                player,
                army,
                count,
            } => {
                let subtype = super::words::plural(army.subtype.read(&self.words).name());
                vec![self.clause(player, ("amass", "amasses"), |c| {
                    format!("{subtype} {}", c.amount(count))
                })]
            }
            // The keyword action alone: the land it targets is said only by its reminder text.
            Effect::Earthbend { count, .. } => vec![format!("earthbend {}", self.amount(count))],
            // What a player gets, loses or counts out.
            Effect::Draw { player, count } => vec![self.draw(player, count)],
            Effect::Discard { player, count } => self.discard(player, count),
            Effect::DiscardCards(cards) => vec![self.discard_named(cards, None)],
            Effect::DiscardUpTo { player, count } => self.discard_up_to(player, count),
            Effect::DiscardAtRandom { player, count } => self.discard_at_random(player, count),
            Effect::Mill { player, count } => {
                let clause = self.cards(player, ("mill", "mills"), count);
                self.done_this_way = Some("milled");
                vec![clause]
            }
            Effect::Scry { player, count } => {
                vec![self.clause(player, ("scry", "scries"), |c| c.amount(count))]
            }
            Effect::Surveil { player, count } => {
                self.done_this_way = Some("put into your graveyard");
                let clause = self.clause(player, ("surveil", "surveils"), |c| c.amount(count));
                vec![match (player, count) {
                    (Players::You, Amount::Fixed(1)) => format!(
                        "{clause}. (Look at the top card of your library. You may put it into your graveyard.)"
                    ),
                    (Players::You, Amount::Fixed(n @ 2..)) => format!(
                        "{clause}. (Look at the top {} cards of your library, then put any number of \
                         them into your graveyard and the rest on top of your library in any order.)",
                        super::words::number(n)
                    ),
                    _ => clause,
                }]
            }
            Effect::FlipCoin(player) => {
                vec![self.clause(player, ("flip", "flips"), |_| "a coin".to_owned())]
            }
            Effect::GainLife { player, amount } => {
                vec![self.stated(player, ("gain", "gains"), |c| c.quantity(amount, "life"))]
            }
            Effect::LoseLife { player, amount } => {
                vec![self.stated(player, ("lose", "loses"), |c| {
                    if matches!(amount, Amount::Count(_)) {
                        format!("life equal to {}", c.amount(amount))
                    } else {
                        c.quantity(amount, "life")
                    }
                })]
            }
            Effect::CreateTokens {
                player,
                token,
                count,
            } => vec![self.clause(player, ("create", "creates"), |c| c.tokens(token, count))],
            Effect::CreateAttackingTokens {
                player,
                token,
                count,
                attacking,
            } => self.create_attacking_tokens(player, token, count, attacking),
            // "Create a tapped Treasure token", "create two tapped 4/4 green Beast creature tokens".
            Effect::CreateTappedTokens {
                player,
                token,
                count,
            } => vec![self.clause(player, ("create", "creates"), |c| {
                c.tokens_with_adjectives(token, count, "tapped ")
            })],
            Effect::AddCounters {
                objects,
                kind,
                count,
            } => self.counters(objects, kind, count, true),
            Effect::AddPlayerCounters {
                player,
                kind,
                count,
            } => vec![
                self.stated(player, ("get", "gets"), |c| match (kind, count) {
                    (_, crate::Amount::Fixed(n)) => super::counter_payment(kind, n),
                    // "You get X {E}", and "an amount of {E} equal to" any other number.
                    (CounterKind::Energy, crate::Amount::X) => "X {E}".to_owned(),
                    (CounterKind::Energy, count) => {
                        format!("an amount of {{E}} equal to {}", c.amount(count))
                    }
                    _ => c.quantity(count, &format!("{} counters", kind.name())),
                }),
            ],
            Effect::MayPayCounters {
                player,
                kind,
                count,
            } => {
                self.may = true;
                vec![self.clause(player, ("pay", "pays"), |_| {
                    super::counter_payment(kind, count)
                })]
            }
            Effect::MayPayAnyCounters { player, kind } => {
                self.may = true;
                let (paid, counted) = if kind == CounterKind::Energy {
                    (
                        "any amount of {E}".to_owned(),
                        "the amount of {E}".to_owned(),
                    )
                } else {
                    let name = kind.name();
                    (
                        format!("any number of {name} counters"),
                        format!("the number of {name} counters"),
                    )
                };
                self.paid_this_way = Some(format!("{counted} paid this way"));
                vec![self.clause(player, ("pay", "pays"), |_| paid)]
            }
            Effect::MayPay { player, cost } => {
                self.may = true;
                vec![self.clause(player, ("pay", "pays"), |_| super::words::mana_text(cost))]
            }
            Effect::RemoveCounters {
                objects,
                kind,
                count,
            } => self.counters(objects, kind, count, false),
            Effect::RemoveAllCounters(objects) => self.remove_all_counters(objects),
            Effect::DoubleCounters { objects, kind } => self.double_counters(objects, kind),
            Effect::Monstrosity(count) => vec![format!("monstrosity {}", self.amount(count))],
            Effect::Adapt(n) => vec![format!("adapt {n}")],
            Effect::AddMana { player, mana } => self.add_mana(player, mana),
            Effect::AddProduct { player } => self.add_product(player),
            Effect::AddManaOfKind {
                player,
                kind,
                amount,
            } => self.add_mana_of_kind(player, kind, amount),
            Effect::AddManaOfOneColor { player, amount } => {
                self.add_mana_with_color_choice(player, amount, "of any one color")
            }
            Effect::AddManaInAnyCombination { player, amount } => {
                self.add_mana_with_color_choice(player, amount, "in any combination of colors")
            }
            Effect::UntapUpTo {
                player,
                count,
                permanents,
            } => self.untap_up_to(player, count, permanents),
            // Damage and its prevention.
            Effect::DealDamage { to, amount } => self.deal_damage(to, amount),
            Effect::PreventDamage {
                to,
                prevention,
                from,
                side,
                combat_only,
            } => vec![self.prevention(to, prevention, from, side, combat_only)],
            // Copies.
            Effect::CreateCopies {
                player,
                of,
                count,
                except,
            } => vec![self.create_copies(player, of, count, except)],
            Effect::BecomeCopy {
                objects,
                of,
                except,
            } => vec![self.become_copy(objects, of, except)],
            // Continuous effects, permissions and rule changes.
            Effect::Modify {
                objects,
                modifications,
                duration,
            } => {
                if let Some(text) = self.animate_land(objects, modifications) {
                    return vec![format!(
                        "{text}{}. It's still a land",
                        duration_suffix(duration)
                    )];
                }
                if duration == Duration::EndOfTurn
                    && let Some(text) =
                        self.set_base_pt_and_add_creature_type(objects, modifications)
                {
                    return vec![text];
                }
                let text = self.modify(objects, modifications);
                let duration = duration_suffix(duration);
                if let Some((change, amount)) = text.split_once(", where ") {
                    return vec![format!("{change}{duration}, where {amount}")];
                }
                // Oracle puts the duration before a party count: "gets +1/+1 until end of turn
                // for each creature in your party".
                if let Some((change, party)) = text.split_once(" for each creature in ")
                    && party.ends_with(" party")
                {
                    return vec![format!("{change}{duration} for each creature in {party}")];
                }
                vec![format!("{text}{duration}")]
            }
            Effect::ChangeText {
                objects,
                words,
                duration,
            } => vec![format!(
                "change the text of {} by replacing all instances of {}{}",
                self.objects(objects),
                words.phrase(),
                duration_suffix(duration)
            )],
            Effect::ChangeRule { rule, duration } => self.change_rule(rule, duration),
            Effect::ChangeMana { change, duration } => self.change_mana(change, duration),
            Effect::GainFlashback(cards) => self.gain_flashback(cards),
            Effect::PermitCast {
                player,
                cards,
                duration,
                terms,
            } => self.permit_cast(player, cards, duration, terms),
            Effect::MayCast {
                player,
                card,
                free,
                free_below,
                copy,
                face,
                within_x,
            } => self.may_cast(player, card, free, free_below, copy, face, within_x),
            // Turns, later events and the game.
            Effect::Delay { ability, .. } => self.delay(ability, None),
            Effect::GrantTrigger { ability } => self.grant_trigger(ability),
            Effect::Reflexive {
                condition, ability, ..
            } => self.reflexive(condition, ability),
            Effect::GetEmblem { player, emblem } => self.get_emblem(player, emblem),
            Effect::WinGame(player) => {
                vec![self.stated(player, ("win", "wins"), |_| "the game".to_owned())]
            }
            Effect::LoseGame(player) => {
                vec![self.stated(player, ("lose", "loses"), |_| "the game".to_owned())]
            }
            Effect::TakeDesignation {
                player,
                designation,
            } => {
                let (verb, words) = super::conditions::taking(designation);
                vec![self.stated(player, verb, |_| words.to_owned())]
            }
            Effect::Venture { player } => {
                vec![self.clause(player, ("venture", "ventures"), |_| {
                    "into the dungeon".to_owned()
                })]
            }
            Effect::VentureIntoUndercity { player } => {
                vec![self.stated(player, ("venture", "ventures"), |_| {
                    "into Undercity".to_owned()
                })]
            }
            Effect::AdditionalStep(step) => super::phases::additional_step(step),
            Effect::AdditionalPhases { after, phases } => {
                super::phases::additional_phases(after, phases)
            }
            Effect::EndTurn | Effect::RestartGame { .. } => self.end_or_restart(effect),
            // The keyword line says the whole ability; this is its reminder's effect.
            Effect::CumulativeUpkeep => vec![
                format!("put an age counter on {}", self.this),
                "then sacrifice it unless you pay its upkeep cost for each age counter on it"
                    .to_owned(),
            ],
            Effect::ExtraTurn(player, ability) => self.extra_turn(player, ability),
            Effect::ControlPlayer(player) => self.control_player(player),
            Effect::Subgame => vec![
                "players play a Magic subgame, using their libraries as their decks".to_owned(),
            ],
        }
    }

    /// "You may draw a card", or "you may have target player draw a card" where the
    /// instruction's own clause did not take the "may".
    fn may(&mut self, player: Players, effect: &Effect) -> Vec<String> {
        self.may = true;
        let mut clauses = self.effect(effect);
        if std::mem::take(&mut self.may) {
            let who = self.player(player);
            prefix(&mut clauses, &format!("{who} may have "));
        } else if player == Players::You
            && let Some(subject) = super::clauses::subject_of(effect)
            && subject != Players::You
        {
            // The clause took the "may" for its own player, who does not choose: "you may have
            // target player discard a card".
            if let Some(first) = clauses.first_mut()
                && let Some((who, rest)) = first.split_once(" may ")
            {
                *first = format!("you may have {who} {rest}");
            }
        }
        clauses
    }

    /// "... You may repeat this process any number of times", or "... If [condition], repeat
    /// this process": the body's clauses, then the one that says when it is done again.
    fn repeat(&mut self, player: Players, body: &Effect, stop: Stop) -> Vec<String> {
        let mut clauses = self.effect(body);
        clauses.push(match stop {
            Stop::PlayerChooses => {
                let who = self.player(player);
                format!("{who} may repeat this process any number of times")
            }
            Stop::Unless(condition) => {
                format!("if {}, repeat this process", self.condition(*condition))
            }
            Stop::UnlessThen { condition, then } => {
                let condition = if let Condition::Is(Objects::Those, filter) = *condition
                    && matches!(
                        body,
                        Effect::Mill {
                            count: Amount::Fixed(1),
                            ..
                        } | Effect::Sequence([
                            ..,
                            Effect::Mill {
                                count: Amount::Fixed(1),
                                ..
                            }
                        ])
                    ) {
                    let kind = super::filters::Kind::Card(None);
                    let card = self.noun(filter, kind).indefinite(kind);
                    format!("{card} was milled this way")
                } else {
                    self.condition(*condition)
                };
                let action = match (*body, *then) {
                    (
                        Effect::Reveal(Objects::LibraryTop {
                            players: &Players::You,
                            ..
                        }),
                        Effect::PutIntoGraveyard(Objects::Those),
                    ) => format!("put {} into your graveyard", self.objects(Objects::Those)),
                    _ => super::words::list(&self.effect(then), "and"),
                };
                format!("if {condition}, {action} and repeat this process")
            }
        });
        clauses
    }

    /// What follows "unless" in "[effect] unless [player] pays [cost]", such as "you discard
    /// a basic land card" or "its controller pays {3}" (CR 118.12a).
    pub(super) fn unless(&mut self, player: Players, who: &str, cost: Cost) -> String {
        let they = player == Players::ThatPlayer && self.group.is_some();
        let who = if they { "they" } else { who };
        let bare_verb = player == Players::You || they;
        if cost.parts().is_empty() {
            let pays = if bare_verb { "pay" } else { "pays" };
            return format!("{who} {pays} {}", super::words::mana_text(cost.mana));
        }
        let actions = self.cost_actions(cost);
        let actions = if bare_verb {
            actions
        } else {
            actions
                .iter()
                .map(|action| third_person(action))
                .collect::<Vec<_>>()
        };
        let choice = match cost.parts() {
            [CostPart::Chosen(CostAction::Sacrifice, _)] if player == Players::You => {
                " of your choice"
            }
            [CostPart::Chosen(CostAction::Sacrifice, _)] => " of their choice",
            _ => "",
        };
        format!("{who} {}{choice}", super::words::list(&actions, "and"))
    }

    /// "Counter target spell unless its controller pays {3}".
    fn unless_clauses(&mut self, effect: &Effect, player: Players, cost: Cost) -> Vec<String> {
        let sacrifice = matches!(cost.parts(), [CostPart::Chosen(CostAction::Sacrifice, _)]);
        let state_you = self.state_you;
        self.state_you |=
            sacrifice && subject_of(effect) == Some(Players::You) && player != Players::You;
        let mut clauses = self.effect(effect);
        self.state_you = state_you;
        let who = match (effect, player) {
            (Effect::Counter(spells), Players::ControllerOf(of)) if *spells == of => {
                "its controller".to_owned()
            }
            _ => self.player(player),
        };
        let unless = self.unless(player, &who, cost);
        match clauses.first_mut() {
            Some(first) => {
                first.push_str(" unless ");
                first.push_str(&unless);
            }
            None => clauses.push(format!("unless {unless}")),
        }
        clauses
    }

    /// "Each opponent chooses an artifact and a creature from among the nonland permanents
    /// they control, then sacrifices the rest."
    fn keep_by_type(&mut self, players: Players, among: Filter, categories: &[Types]) -> String {
        let choices = categories
            .iter()
            .map(|&category| with_article(&list(&type_words(category), "or")))
            .collect::<Vec<_>>();
        let choices = list(&choices, "and");
        let choose = self.clause(players, ("choose", "chooses"), |ctx| {
            let control = if players == Players::You {
                "you control"
            } else {
                "they control"
            };
            let kind = Kind::Permanent;
            let pool = ctx.noun(among, kind).plural(kind);
            match (among, categories) {
                (Filter::Any, [_]) => format!("{choices} {control}"),
                (Filter::Types(pool_types), [category]) if pool_types == *category => {
                    format!("{choices} {control}")
                }
                (Filter::Any, _) => format!("from among the {pool} {control} {choices}"),
                _ => format!("{choices} from among the {pool} {control}"),
            }
        });
        let sacrifice = if players == Players::You {
            "sacrifice"
        } else {
            "sacrifices"
        };
        format!("{choose}, then {sacrifice} the rest")
    }

    /// "Choose a creature you control", which later instructions name as "it".
    fn choose(&mut self, player: Players, among: Objects, optional: bool) -> Vec<String> {
        self.may |= optional;
        let clause = self.clause(player, ("choose", "chooses"), |c| c.one_of(among));
        self.plural = false;
        vec![clause]
    }

    /// "Search your library and graveyard for five cards" (a pick for a search), or "choose two
    /// cards from among the cards in your hand", which later instructions name as "them".
    fn choose_cards(
        &mut self,
        player: Players,
        among: Objects,
        count: crate::Amount,
        prompt: crate::prompt::Prompt,
    ) -> Vec<String> {
        self.those_yours = own_cards(among);
        let clause = if prompt.purpose == crate::Purpose::Search {
            self.clause(player, ("search", "searches"), |c| {
                let cards = c.count_of(count, "card", "cards");
                format!("{} for {cards}", c.objects(among))
            })
        } else {
            self.clause(player, ("choose", "chooses"), |c| {
                let cards = c.count_of(count, "card", "cards");
                let among_said = c.objects(among);
                // "Choose two cards in your hand drawn this turn": the set is a kind of card
                // in a hand, said without "from among the cards".
                match among_said.strip_prefix("the cards ") {
                    Some(rest) if matches!(among, Objects::DrawnThisTurn(_)) => {
                        format!("{cards} {rest}")
                    }
                    _ => format!("{cards} from among {among_said}"),
                }
            })
        };
        self.plural = !matches!(count, crate::Amount::Fixed(1));
        vec![clause]
    }

    /// "Choose a creature card in your graveyard at random", which later instructions name as
    /// "it".
    fn choose_at_random(&mut self, among: Objects) -> Vec<String> {
        let clause = self.clause(Players::You, ("choose", "chooses"), |c| {
            format!("{} at random", c.one_of(among))
        });
        self.plural = false;
        vec![clause]
    }
}

/// Whether a behavior is effect data that says nothing: an Aura's spell, which only
/// targets.
pub(super) fn says_nothing(body: Behavior) -> bool {
    matches!(body, Behavior::Data(Effect::Sequence([])))
}

/// Whether `objects` are cards in the ability controller's own hand, library or graveyard.
fn own_cards(objects: Objects) -> bool {
    if let Objects::Matching(objects, _) | Objects::ExceptThose(objects) = objects {
        return own_cards(*objects);
    }
    matches!(
        objects,
        Objects::InZoneOf {
            zone: crate::Zone::Hand | crate::Zone::Library | crate::Zone::Graveyard,
            players: Players::You,
            ..
        } | Objects::DrawnThisTurn(Players::You)
            | Objects::CardsIn {
                players: Players::You,
                ..
            }
    )
}

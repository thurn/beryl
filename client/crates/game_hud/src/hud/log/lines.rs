//! The lines of the game log, ported from the web interface's `logLines` (`ui/src/game/log.ts`)
//! with its function names in snake case and its words exactly: what a view's events say
//! happened, as short sentences naming cards in full ("Opponent cast <card> targeting <card>",
//! "<card> was countered"). The routine (steps beginning, the draw step's draw, tapping for
//! mana) is left out, and each turn opens with a heading.

use std::collections::BTreeMap;

use game_table::words::Words;

use vellum_messages::Msg;
use vellum_protocol::protocol::{
    Counter, GameEvent, LossReason, ObjectId, ObjectView, OutcomeView, PlayerState, PlayerView,
    Side, StackItem, Status, Step, TargetRef, Why, ZoneName,
};

/// A turn's heading, something countered, or anything else that happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogKind {
    Turn,
    Counter,
    Action,
}

/// One line of the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    pub kind: LogKind,
    /// The player it is about, for its marker.
    pub side: Side,
    pub text: String,
    /// The public result of a library choice, also shown near the player.
    pub library_choice: Option<String>,
    pub scry: bool,
}

/// The names of the cards seen so far, by slot: a card that has gone where the viewer can't see
/// it (a library, the opponent's hand) is still named by what it was.
pub type Names = BTreeMap<ObjectId, String>;

/// Adds to `names` the cards `view` shows.
pub fn learn_names(names: &mut Names, view: &PlayerView) {
    for object in &view.objects {
        // A name already known is kept, so that a view of a large board copies only the names
        // it changes. An empty name (a face-down copy's) names nothing, as the web's
        // `if (o.name)` has it, so the card is still "a card".
        if let Some(name) = &object.name
            && !name.is_empty()
            && names.get(&object.slot) != Some(name)
        {
            names.insert(object.slot, name.clone());
        }
    }
}

/// A player as the subject of a line.
fn who(side: Side) -> Msg {
    match side {
        Side::YOU => Msg::log_who_you(),
        _ => Msg::log_who_opponent(),
    }
}

/// A player as the object of a sentence.
fn whom(side: Side) -> Msg {
    match side {
        Side::YOU => Msg::log_whom_you(),
        _ => Msg::log_whom_opponent(),
    }
}

fn whose(side: Side) -> Msg {
    match side {
        Side::YOU => Msg::log_whose_you(),
        _ => Msg::log_whose_opponent(),
    }
}

fn their(side: Side) -> Msg {
    match side {
        Side::YOU => Msg::log_their_you(),
        _ => Msg::log_their_opponent(),
    }
}

fn player(view: &PlayerView, side: Side) -> &PlayerState {
    match side {
        Side::YOU => view.players.you(),
        _ => view.players.at(Side::OPPONENT),
    }
}

/// A kind's name in the rules: "time", "first strike", "+1/+2" (`PlusOnePlusTwo`), with a
/// minus sign for the hyphen of a power and toughness kind ("\u{2212}1/\u{2212}1").
#[must_use]
pub fn counter_name(kind: Counter) -> String {
    let name = kind.name();
    // A power and toughness kind's name in the rules begins with its sign.
    if name.starts_with(['+', '-']) {
        name.replace('-', "\u{2212}")
    } else {
        name.to_owned()
    }
}

/// How a player lost, as the sentence of that loss.
fn lost_game(reason: Option<LossReason>, side: Side, life: i64) -> Msg {
    let who = who(side);
    match reason {
        None => Msg::log_lost_game(who),
        // Poison and commander damage reuse the life loss's sentence until their own words land.
        Some(LossReason::Life | LossReason::Poison | LossReason::CommanderDamage) => {
            Msg::log_lost_game_life(who, life)
        }
        Some(LossReason::Library) => Msg::log_lost_game_library(who),
        Some(LossReason::Effect) => Msg::log_lost_game_effect(who),
        Some(LossReason::Concede) => Msg::log_lost_game_concede(who),
    }
}

/// The indices of `events`' loyalty counters paid to activate an ability, which the
/// activation's line says: the last such change to its source before it.
fn loyalty_paid(events: &[GameEvent]) -> Vec<usize> {
    let mut paid = Vec::new();
    for (i, event) in events.iter().enumerate() {
        let GameEvent::Ability {
            item:
                StackItem::Ability {
                    source: Some(source),
                    ..
                },
            loyalty: Some(loyalty),
        } = event
        else {
            continue;
        };
        if *loyalty == 0 {
            continue;
        }
        let amount = u64::from(loyalty.unsigned_abs());
        let found = events[..i].iter().rposition(|change| match change {
            GameEvent::CountersAdded {
                slot,
                counter: Counter::Loyalty,
                amount: n,
                ..
            } if *loyalty > 0 => slot == source && *n == amount,
            GameEvent::CountersRemoved {
                slot,
                counter: Counter::Loyalty,
                amount: n,
            } if *loyalty < 0 => slot == source && *n == amount,
            _ => false,
        });
        paid.extend(found);
    }
    paid
}

/// What `view`'s events say happened, oldest first, as the web's `logLines`. `names` names the
/// cards it no longer shows (`learn_names` of the views before, and of this one).
#[must_use]
pub fn log_lines(view: &PlayerView, names: &Names, words: &Words) -> Vec<LogLine> {
    let mut lines = Lines {
        view,
        names,
        words,
        out: Vec::new(),
    };
    let paid = loyalty_paid(&view.events);
    for (i, event) in view.events.iter().enumerate() {
        if !paid.contains(&i) {
            lines.line(event);
        }
    }
    lines.out
}

/// The lines of one view as they are made.
struct Lines<'a> {
    view: &'a PlayerView,
    names: &'a Names,
    words: &'a Words,
    out: Vec<LogLine>,
}

impl Lines<'_> {
    fn object(&self, slot: ObjectId) -> Option<&ObjectView> {
        self.view.objects.iter().find(|object| object.slot == slot)
    }

    /// `msg` as text.
    fn text(&self, msg: &Msg) -> String {
        self.words.format(msg)
    }

    fn name(&self, slot: ObjectId) -> String {
        (self.names.get(&slot)).map_or_else(|| self.text(&Msg::log_a_card()), Clone::clone)
    }

    fn named(&self, slot: ObjectId) -> bool {
        self.names.contains_key(&slot)
    }

    fn owner(&self, slot: ObjectId) -> Side {
        self.object(slot)
            .map_or(Side::OPPONENT, |object| object.owner)
    }

    fn controller(&self, slot: ObjectId) -> Side {
        self.object(slot)
            .map_or_else(|| self.owner(slot), |object| object.controller)
    }

    /// An ability on the stack is named by the face it is printed on.
    fn ability(&self, place: u16) -> Msg {
        match self.view.stack.get(usize::from(place)) {
            Some(StackItem::Ability { name, .. }) => Msg::log_ability_of(name.as_str()),
            _ => Msg::log_an_ability(),
        }
    }

    fn target(&self, target: &TargetRef) -> String {
        match target {
            TargetRef::Player { player } => self.text(&whom(*player)),
            TargetRef::Object { slot } => self.name(*slot),
            TargetRef::Ability { place } => self.text(&self.ability(*place)),
        }
    }

    /// " targeting A and B", or nothing for no targets.
    fn targets(&self, targets: &[TargetRef]) -> Msg {
        let targets: Vec<String> = targets.iter().map(|t| self.target(t)).collect();
        if targets.is_empty() {
            Msg::literal("")
        } else {
            Msg::log_targeting(self.words.list(&targets))
        }
    }

    fn say(&mut self, side: Side, msg: &Msg) {
        self.say_as(side, msg, LogKind::Action);
    }

    fn say_as(&mut self, side: Side, msg: &Msg, kind: LogKind) {
        let text = self.text(msg);
        self.out.push(LogLine {
            kind,
            side,
            text,
            library_choice: None,
            scry: false,
        });
    }

    /// A line that also names a library choice.
    fn say_choice(&mut self, side: Side, msg: &Msg, choice: &Msg, scry: bool) {
        let (text, choice) = (self.text(msg), self.text(choice));
        self.out.push(LogLine {
            kind: LogKind::Action,
            side,
            text,
            library_choice: Some(choice),
            scry,
        });
    }

    fn line(&mut self, event: &GameEvent) {
        let view = self.view;
        match event {
            GameEvent::StepBegins { step, active } => {
                if *step == Step::Untap {
                    let msg = Msg::log_turn(i64::from(view.turn.own_number), whose(*active));
                    self.say_as(*active, &msg, LogKind::Turn);
                }
            }
            GameEvent::Cast {
                slot, controller, ..
            } => {
                let spell = view.stack.iter().find_map(|item| match item {
                    StackItem::Spell {
                        slot: on, targets, ..
                    } if on == slot => Some(targets.as_slice()),
                    _ => None,
                });
                let aimed = self.targets(spell.unwrap_or_default());
                let msg = Msg::log_cast(who(*controller), self.name(*slot), aimed);
                self.say(*controller, &msg);
            }
            GameEvent::ZoneChange {
                slot,
                from,
                to,
                reason,
                library_top,
                count: _,
            } => self.zone_change(*slot, (*from, *to), *reason, *library_top),
            GameEvent::Scry {
                player,
                top,
                bottom,
            } => {
                let (top, bottom) = (i64::from(*top), i64::from(*bottom));
                self.say_choice(
                    *player,
                    &Msg::log_scry(who(*player), top, bottom),
                    &Msg::log_scry_choice(top, bottom),
                    true,
                );
            }
            GameEvent::Surveil {
                player,
                top,
                graveyard,
            } => {
                let (top, graveyard) = (i64::from(*top), i64::from(*graveyard));
                self.say_choice(
                    *player,
                    &Msg::log_surveil(who(*player), top, graveyard),
                    &Msg::log_surveil_choice(top, graveyard),
                    true,
                );
            }
            GameEvent::Draw { player, cards, .. } => {
                // The draw step's draw goes without saying.
                if view.turn.step == Step::Draw && *player == view.turn.active {
                    return;
                }
                self.say(*player, &Msg::log_drew(who(*player), sat_i64(*cards)));
            }
            GameEvent::Damage {
                source, to, amount, ..
            } => {
                let msg = Msg::log_damage(self.name(*source), sat_i64(*amount), self.target(to));
                self.say(self.controller(*source), &msg);
            }
            GameEvent::LifeGain { player, amount } => {
                self.say(*player, &Msg::log_life_gain(who(*player), sat_i64(*amount)));
            }
            GameEvent::LifeLoss { player, amount } => {
                self.say(*player, &Msg::log_life_loss(who(*player), *amount));
            }
            GameEvent::CountersAdded {
                slot,
                counter,
                amount,
                ..
            } => {
                let counters = Msg::log_counters(sat_i64(*amount), counter_name(*counter));
                self.say(
                    self.controller(*slot),
                    &Msg::log_counters_got(self.name(*slot), counters),
                );
            }
            GameEvent::CountersRemoved {
                slot,
                counter,
                amount,
            } => {
                let counters = Msg::log_counters(sat_i64(*amount), counter_name(*counter));
                self.say(
                    self.controller(*slot),
                    &Msg::log_counters_lost(self.name(*slot), counters),
                );
            }
            _ => self.later_line(event),
        }
    }

    /// The lines of the events `line` leaves to it: tokens, abilities, attacks, control, coins
    /// and the game's end.
    fn later_line(&mut self, event: &GameEvent) {
        let view = self.view;
        match event {
            GameEvent::TokensCreated {
                controller,
                tokens,
                count: _,
            } => self.created(*controller, tokens),
            GameEvent::Ability { item, loyalty } => self.activated(item, *loyalty),
            GameEvent::Attack { player, attackers } => {
                let names: Vec<String> = attackers.iter().map(|&slot| self.name(slot)).collect();
                let msg = Msg::log_attacked(who(*player), self.words.list(&names));
                self.say(*player, &msg);
            }
            GameEvent::GainControl { slot, player } => {
                let msg = Msg::log_gained_control(who(*player), self.name(*slot));
                self.say(*player, &msg);
            }
            GameEvent::CoinFlip {
                player,
                won,
                source,
            } => {
                let (p, s) = (who(*player), self.name(*source));
                let msg = if *won {
                    Msg::log_coin_won(p, s)
                } else {
                    Msg::log_coin_lost(p, s)
                };
                self.say(*player, &msg);
            }
            // A word, color, type or card name a player chose, so that a player who missed the
            // announcement can still read what was chosen: a text change's two words come as
            // the word replaced, then its replacement.
            GameEvent::DieRolled {
                player,
                sides,
                result,
                ..
            } => {
                let msg = Msg::log_rolled(who(*player), i64::from(*result), i64::from(*sides));
                self.say(*player, &msg);
            }
            GameEvent::ValueChosen { player, value } => {
                self.say(*player, &Msg::log_chose(who(*player), value.as_str()));
            }
            GameEvent::Lose { player } => {
                let reason = match &view.status {
                    Status::Over {
                        outcome: OutcomeView::Win { reason, .. },
                    } => Some(*reason),
                    _ => None,
                };
                let life = player_life(view, *player);
                self.say(*player, &lost_game(reason, *player, life));
            }
            GameEvent::Win { player } => {
                self.say(*player, &Msg::log_won_game(who(*player)));
            }
            GameEvent::Loop {
                player,
                card,
                count,
            } => {
                self.say(*player, &Msg::log_loop(card.as_str(), sat_i64(*count)));
            }
            // The web's switch says nothing of the rest.
            _ => {}
        }
    }

    /// The line of tokens `controller` created, by kind: "You created a Treasure Token".
    fn created(&mut self, controller: Side, tokens: &[ObjectId]) {
        let mut kinds: Vec<(String, usize)> = Vec::new();
        for &token in tokens {
            let name = self.name(token);
            match kinds.iter_mut().find(|(n, _)| *n == name) {
                Some((_, count)) => *count += 1,
                None => kinds.push((name, 1)),
            }
        }
        let made: Vec<String> = (kinds.iter())
            .map(|(n, count)| {
                let count = i64::try_from(*count).unwrap_or(i64::MAX);
                self.text(&Msg::log_token(count, n.as_str()))
            })
            .collect();
        let msg = Msg::log_created(who(controller), self.words.list(&made));
        self.say(controller, &msg);
    }

    /// The line of an ability activated, or a triggered one put on the stack.
    fn activated(&mut self, item: &StackItem, loyalty: Option<i8>) {
        let StackItem::Ability {
            name,
            triggered,
            targets,
            controller,
            ..
        } = item
        else {
            return;
        };
        let aimed = self.targets(targets);
        if *triggered {
            self.say(*controller, &Msg::log_triggered(name.as_str(), aimed));
            return;
        }
        // A loyalty ability's cost as its card prints it: "+1", "0", "−3".
        let cost = loyalty.map_or_else(
            || Msg::literal(""),
            |n| Msg::log_loyalty_cost(self.words.signed(i64::from(n))),
        );
        let msg = Msg::log_activated(who(*controller), name.as_str(), cost, aimed);
        self.say(*controller, &msg);
    }

    fn zone_change(
        &mut self,
        slot: ObjectId,
        (from, to): (ZoneName, ZoneName),
        reason: Why,
        library_top: Option<bool>,
    ) {
        use Why::{Companion, Effect, Exile, HiddenPick, Mill, Return, StateBased};
        let card = self.name(slot);
        let side = self.owner(slot);
        match reason {
            // Said by the cast, the draw and the tokens' creation.
            Why::Cast | Why::Draw | Why::Created => return,
            Why::Play => return self.say(side, &Msg::log_played(who(side), card)),
            Why::Resolve => {
                return self.say(self.controller(slot), &Msg::log_resolved(card));
            }
            Why::Counter => {
                return self.say_as(side, &Msg::log_countered(card), LogKind::Counter);
            }
            Why::Destroy => return self.say(side, &Msg::log_destroyed(card)),
            Why::Sacrifice => return self.say(side, &Msg::log_sacrificed(who(side), card)),
            Why::Discard | Why::RandomDiscard => {
                return self.say(side, &Msg::log_discarded(who(side), card));
            }
            StateBased | Exile | Return | Effect | Mill | Companion | HiddenPick => {}
        }
        // Otherwise, by where it went. A card the viewer never saw goes unsaid.
        if !self.named(slot) || from == to {
            return;
        }
        match to {
            ZoneName::Hand => {
                let msg = if from == ZoneName::Battlefield {
                    Msg::log_returned_to_hand(card, whose(side))
                } else {
                    Msg::log_put_into_hand(card, whose(side))
                };
                self.say(side, &msg);
            }
            ZoneName::Battlefield => {
                self.say(self.controller(slot), &Msg::log_entered(card));
            }
            ZoneName::Graveyard => {
                let msg = if from == ZoneName::Battlefield {
                    Msg::log_to_graveyard(card)
                } else {
                    Msg::log_put_into_graveyard(card, whose(side))
                };
                self.say(side, &msg);
            }
            ZoneName::Exile => self.say(side, &Msg::log_exiled(card)),
            ZoneName::Library => self.library_line(slot, from, side, library_top),
            ZoneName::Stack
            | ZoneName::Nowhere
            | ZoneName::Merged
            | ZoneName::Sideboard
            | ZoneName::Command => {}
        }
    }

    fn library_line(&mut self, slot: ObjectId, from: ZoneName, side: Side, top: Option<bool>) {
        let card = self.name(slot);
        let library = &player(self.view, side).library;
        // Older recordings omit the choice. Infer it only when the ends differ.
        let inferred = if from == ZoneName::Stack && library.len() > 1 {
            if library.last() == Some(&slot) {
                Some(true)
            } else if library.first() == Some(&slot) {
                Some(false)
            } else {
                None
            }
        } else {
            None
        };
        match top.or(inferred) {
            None => self.say(side, &Msg::log_put_into_library(card, whose(side))),
            Some(true) => {
                let msg = Msg::log_put_top(who(side), card, their(side));
                self.say_choice(side, &msg, &Msg::log_choice_top(), false);
            }
            Some(false) => {
                let msg = Msg::log_put_bottom(who(side), card, their(side));
                self.say_choice(side, &msg, &Msg::log_choice_bottom(), false);
            }
        }
    }
}

fn sat_i64(n: u64) -> i64 {
    i64::try_from(n).unwrap_or(i64::MAX)
}

fn player_life(view: &PlayerView, side: Side) -> i64 {
    player(view, side).life
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chosen_words_are_logged() {
        let mut view = vellum_protocol::testing::ViewBuilder::new().build();
        view.events = ["Island", "Plains"]
            .map(|value| GameEvent::ValueChosen {
                player: Side::OPPONENT,
                value: value.to_owned(),
            })
            .to_vec();
        let text: Vec<String> = log_lines(&view, &Names::new(), &Words::english())
            .into_iter()
            .map(|line| line.text)
            .collect();
        assert_eq!(text, ["Opponent chose Island", "Opponent chose Plains"]);
    }

    #[test]
    fn large_damage_and_life_gain_are_logged() {
        let mut builder = vellum_protocol::testing::ViewBuilder::new();
        let source = builder
            .card(ZoneName::Battlefield, Side::YOU, "Serra Angel")
            .slot;
        let mut view = builder.build();
        view.events = vec![
            GameEvent::Damage {
                source,
                to: TargetRef::Player {
                    player: Side::OPPONENT,
                },
                amount: 123_456,
                combat: false,
            },
            GameEvent::LifeGain {
                player: Side::YOU,
                amount: 123_456,
            },
        ];
        let mut names = Names::new();
        learn_names(&mut names, &view);
        let text: Vec<String> = log_lines(&view, &names, &Words::english())
            .into_iter()
            .map(|line| line.text)
            .collect();
        assert_eq!(
            text,
            [
                "Serra Angel dealt 123456 damage to Opponent",
                "You gained 123456 life",
            ]
        );
    }
}

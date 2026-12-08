//! Templates for conditions, including the phrases that compare two amounts.

use super::Ctx;
use super::filters::{Kind, zone_name};
use super::words::{list, number};
use crate::CounterKind;
use crate::effect::{Amount, Comparison, Condition, Objects, Players};
use crate::filter::Filter;
use crate::ids::Zone;
use crate::target::TargetKind;

mod controls;
mod turn_history;

impl Ctx {
    /// "This creature is monstrous", or with `is` false, "isn't monstrous".
    fn monstrous(&mut self, objects: Objects, is: bool) -> String {
        let what = self.objects(objects);
        format!("{} monstrous", be(&what, self.is_plural(objects), is))
    }

    /// A condition, as it follows "if" or "as long as": "you do", "it was kicked", "an
    /// opponent controls more lands than you", "there are five or more cards in your
    /// graveyard".
    #[allow(clippy::too_many_lines)] // One arm per condition, each a line or few.
    pub(super) fn condition(&mut self, condition: Condition) -> String {
        match condition {
            Condition::AbilityNotUsedThisTurn => {
                "you haven't added mana with this ability this turn".to_owned()
            }
            Condition::Did => "you do".to_owned(),
            Condition::Paid(kind) => self.paid_condition(kind, true),
            Condition::SpentMana(cost) => {
                format!("{} was spent to cast it", super::words::mana_text(cost))
            }
            Condition::Compare(left, comparison, right) => self.compare(left, comparison, right),
            Condition::Is(objects, filter) => self.is_condition(objects, filter),
            Condition::EnteredThisTurn(objects) => {
                format!("{} entered this turn", self.objects(objects))
            }
            Condition::OnBattlefield(objects) => {
                let what = self.condition_subject(objects);
                format!(
                    "{} on the battlefield",
                    be(&what, self.is_plural(objects), true)
                )
            }
            Condition::Token(objects) => {
                let what = self.objects(objects);
                format!("{} a token", be(&what, false, true))
            }
            Condition::Cast(objects) => {
                format!("you cast {}", self.condition_subject(objects))
            }
            Condition::Monstrous(objects) => self.monstrous(objects, true),
            Condition::WonFlip => "you win the flip".to_owned(),
            Condition::HasChosenName(Objects::Those) if self.done_this_way.is_some() => format!(
                "a card with the chosen name was {} this way",
                self.done_this_way.unwrap_or_default()
            ),
            // At least one of them: "one of them has the chosen name".
            Condition::HasChosenName(objects) => {
                let what = self.objects(objects);
                if self.is_plural(objects) {
                    format!("one of {what} has the chosen name")
                } else {
                    format!("{what} has the chosen name")
                }
            }
            Condition::DrewInDrawStep(players) => format!(
                "{} drew a card in their draw step this turn",
                self.player(players)
            ),
            Condition::TurnOf(players) => format!("it's {} turn", self.possessive(players)),
            Condition::StartingPlayer(players) => {
                format!(
                    "{} the starting player",
                    starting(&self.player(players), true)
                )
            }
            Condition::Holds(players, designation) => {
                let you = players == Players::You;
                holding(&self.player(players), designation, you, true)
            }
            Condition::CompletedDungeon(players) => {
                self.completed_dungeon(players, "a dungeon", false)
            }
            Condition::CompletedDungeonNamed(players, name) => {
                self.completed_dungeon(players, name, false)
            }
            Condition::AttackedThisTurn(players) => {
                format!("{} attacked this turn", self.player(players))
            }
            Condition::LostLifeThisTurn(players) => {
                format!("{} lost life this turn", self.player(players))
            }
            Condition::CastSpellOfColor(players, colors) => {
                self.cast_spell_of_color(players, colors, true)
            }
            Condition::GainedLifeThisTurn(players) => {
                format!("{} gained life this turn", self.player(players))
            }
            Condition::PermanentLeftBattlefield(players) => self.left_battlefield(players, "a"),
            Condition::MeldPair(partner) => {
                let noun = self.noun(partner, Kind::Permanent);
                format!(
                    "you both own and control {} and {} named {}",
                    self.this,
                    noun.indefinite(Kind::Permanent),
                    self.meld.map_or("[its meld partner]", |(with, _)| with)
                )
            }
            Condition::Not(inner) => self.negated(*inner),
            Condition::All(conditions) => self.all_conditions(conditions),
            Condition::Any(conditions) => {
                let each: Vec<String> = conditions.iter().map(|&c| self.condition(c)).collect();
                list(&each, "or")
            }
        }
    }

    fn all_conditions(&mut self, conditions: &[Condition]) -> String {
        if let Some(clause) = self.same_graveyard(conditions) {
            return clause;
        }
        let each: Vec<String> = conditions.iter().map(|&c| self.condition(c)).collect();
        if let Some(rest) = each
            .iter()
            .map(|s| s.strip_prefix("you control "))
            .collect::<Option<Vec<_>>>()
            && rest.len() >= 2
        {
            let owned: Vec<String> = rest.into_iter().map(str::to_owned).collect();
            format!("you control {}", list(&owned, "and"))
        } else {
            list(&each, "and")
        }
    }

    /// "There is an instant card and a sorcery card in your graveyard."
    fn same_graveyard(&mut self, conditions: &[Condition]) -> Option<String> {
        if conditions.len() < 2 {
            return None;
        }
        let mut filters = Vec::with_capacity(conditions.len());
        let mut owner = None;
        for condition in conditions {
            let Condition::Compare(Amount::Count(objects), Comparison::AtLeast, Amount::Fixed(1)) =
                *condition
            else {
                return None;
            };
            let (players, filter) = if let Objects::InZoneOf {
                zone: Zone::Graveyard,
                players,
                filter,
            } = *objects
            {
                (*players, filter)
            } else if let Objects::Matching(zone, filter) = *objects {
                let (players, Zone::Graveyard) = whole_zone(*zone)? else {
                    return None;
                };
                (players, filter)
            } else {
                return None;
            };
            if owner.is_some_and(|previous| previous != players) {
                return None;
            }
            owner = Some(players);
            filters.push(filter);
        }
        let kind = Kind::Card(None);
        let cards: Vec<_> = filters
            .into_iter()
            .map(|filter| self.noun(filter, kind).indefinite(kind))
            .collect();
        let whose = self.possessive(owner?);
        Some(format!(
            "there is {} in {whose} graveyard",
            list(&cards, "and")
        ))
    }

    /// "If that artifact is an Equipment", "if it's a land card": a permanent target said
    /// before is "that [kind]", and a card is "it".
    fn is_condition(&mut self, objects: Objects, filter: Filter) -> String {
        let permanent = match objects {
            Objects::Target(n) => self
                .targets
                .get(n.index())
                .copied()
                .filter(|spec| spec.kind == TargetKind::Permanent),
            Objects::This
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
            | Objects::Other(_) => None,
        };
        let (what, kind) = match permanent {
            Some(spec) => {
                let head = self.noun(kind_of(spec.filter), Kind::Permanent);
                (
                    format!("that {}", head.singular(Kind::Permanent)),
                    Kind::Permanent,
                )
            }
            None => (self.objects(objects), Kind::Card(None)),
        };
        let noun = self.noun(filter, kind);
        let noun = noun
            .adjectives_only()
            .unwrap_or_else(|| noun.indefinite(kind));
        format!("{} {noun}", be(&what, self.is_plural(objects), true))
    }

    /// What a condition about whether objects are somewhere is about: "it" for the object the
    /// ability is on, as the trigger has named it already ("When this Aura enters, if it's on
    /// the battlefield").
    fn condition_subject(&mut self, objects: Objects) -> String {
        match objects {
            Objects::This => "it".to_owned(),
            objects @ (Objects::Target(_)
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
            | Objects::Other(_)) => self.objects(objects),
        }
    }

    /// "If it isn't a token", "if you lose the flip", "if you don't".
    fn negated(&mut self, condition: Condition) -> String {
        match condition {
            Condition::AbilityNotUsedThisTurn => {
                "you have added mana with this ability this turn".to_owned()
            }
            Condition::Did => "you don't".to_owned(),
            Condition::Paid(kind) => self.paid_condition(kind, false),
            Condition::SpentMana(cost) => {
                format!("{} wasn't spent to cast it", super::words::mana_text(cost))
            }
            Condition::Is(objects, filter) => {
                let what = self.objects(objects);
                let noun = self.noun(filter, Kind::Card(None));
                let noun =
                    (noun.adjectives_only()).unwrap_or_else(|| noun.indefinite(Kind::Card(None)));
                format!("{} {noun}", be(&what, self.is_plural(objects), false))
            }
            Condition::EnteredThisTurn(objects) => {
                format!("{} didn't enter this turn", self.objects(objects))
            }
            Condition::OnBattlefield(objects) => {
                let what = self.condition_subject(objects);
                format!(
                    "{} on the battlefield",
                    be(&what, self.is_plural(objects), false)
                )
            }
            Condition::Token(objects) => {
                let what = self.objects(objects);
                format!("{} a token", be(&what, false, false))
            }
            Condition::Cast(objects) => {
                format!("you didn't cast {}", self.condition_subject(objects))
            }
            Condition::Monstrous(objects) => self.monstrous(objects, false),
            Condition::WonFlip => "you lose the flip".to_owned(),
            Condition::DrewInDrawStep(players) => format!(
                "{} didn't draw a card in their draw step this turn",
                self.player(players)
            ),
            Condition::TurnOf(players) => format!("it isn't {} turn", self.possessive(players)),
            Condition::StartingPlayer(players) => {
                format!(
                    "{} the starting player",
                    starting(&self.player(players), false)
                )
            }
            Condition::Holds(players, designation) => {
                let you = players == Players::You;
                holding(&self.player(players), designation, you, false)
            }
            Condition::CompletedDungeon(players) => {
                self.completed_dungeon(players, "a dungeon", true)
            }
            Condition::CompletedDungeonNamed(players, name) => {
                self.completed_dungeon(players, name, true)
            }
            Condition::AttackedThisTurn(players) => {
                format!("{} didn't attack this turn", self.player(players))
            }
            Condition::LostLifeThisTurn(players) => {
                format!("{} didn't lose life this turn", self.player(players))
            }
            Condition::CastSpellOfColor(players, colors) => {
                self.cast_spell_of_color(players, colors, false)
            }
            Condition::GainedLifeThisTurn(players) => {
                format!("{} didn't gain life this turn", self.player(players))
            }
            Condition::PermanentLeftBattlefield(players) => self.left_battlefield(players, "no"),
            Condition::Not(inner) => self.condition(*inner),
            Condition::HasChosenName(Objects::Those) if self.done_this_way.is_some() => {
                format!(
                    "no card with the chosen name was {} this way",
                    self.done_this_way.unwrap_or_default()
                )
            }
            Condition::Compare(..)
            | Condition::HasChosenName(_)
            | Condition::All(_)
            | Condition::Any(_)
            | Condition::MeldPair(_) => {
                format!("it's not true that {}", self.condition(condition))
            }
        }
    }

    /// "There are four or more chorus counters on this creature": a counter total compared with
    /// `n`. A set of objects is said "among" them.
    fn counter_condition(
        &mut self,
        objects: Objects,
        kind: CounterKind,
        comparison: Comparison,
        n: u8,
    ) -> String {
        let many = how_many(comparison, n);
        // A set of objects is a total across all of them, so "on all creatures you
        // control" would read as a counter on each one. Say "among" instead.
        let on = if matches!(objects, Objects::All { .. } | Objects::InZoneOf { .. }) {
            format!("among {}", self.counted_objects(objects))
        } else {
            format!("on {}", self.objects(objects))
        };
        let set = matches!(objects, Objects::All { .. } | Objects::InZoneOf { .. });
        if n == 1 && comparison == Comparison::AtLeast && !set {
            // "If Gemstone Caverns has a luck counter on it".
            format!(
                "{} has a {} counter on it",
                self.objects(objects),
                kind.name()
            )
        } else if n == 0 && matches!(comparison, Comparison::Equal | Comparison::AtMost) {
            format!("there are no {} counters {on}", kind.name())
        } else {
            let counters = if n == 1 && comparison == Comparison::AtLeast {
                format!("a {} counter", kind.name())
            } else {
                format!("{many} {} counters", kind.name())
            };
            let be = if n == 1 && comparison == Comparison::AtLeast {
                "is"
            } else {
                "are"
            };
            format!("there {be} {counters} {on}")
        }
    }

    /// One amount held against another, in the words a card uses for the common shapes.
    fn compare(&mut self, left: Amount, comparison: Comparison, right: Amount) -> String {
        // "An opponent controls more lands than you": the most any of them has against
        // yours.
        if let Amount::Most(players, inner) = left
            && *inner == right
            && let Some((verb, noun)) = self.holding(right)
        {
            let who = match players {
                Players::EachOpponent => "an opponent".to_owned(),
                Players::EachPlayer => "a player".to_owned(),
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
            let than = match comparison {
                Comparison::MoreThan | Comparison::AtLeast => "more",
                Comparison::LessThan | Comparison::AtMost => "fewer",
                Comparison::Equal => "as many",
            };
            let word = if comparison == Comparison::Equal {
                "as"
            } else {
                "than"
            };
            let verb = if verb == "have" { "has" } else { "controls" };
            return format!("{who} {verb} {than} {noun} {word} you");
        }
        if let Amount::Fixed(n) = right
            && let Some(phrase) = self.compare_fixed(left, comparison, n)
        {
            return phrase;
        }
        let left = self.amount(left);
        let right = self.amount(right);
        let relation = match comparison {
            Comparison::AtLeast => "at least",
            Comparison::AtMost => "at most",
            Comparison::Equal => "equal to",
            Comparison::MoreThan => "greater than",
            Comparison::LessThan => "less than",
        };
        format!("{left} is {relation} {right}")
    }

    /// Common phrasings when comparing an amount against a fixed number.
    fn compare_fixed(&mut self, left: Amount, comparison: Comparison, n: u8) -> Option<String> {
        let many = how_many(comparison, n);
        match left {
            Amount::Counters(objects, kind) => {
                Some(self.counter_condition(objects, kind, comparison, n))
            }
            // "If a card is exiled with Ugin's Labyrinth".
            Amount::Count(Objects::ExiledWithThis)
                if n == 1 && comparison == Comparison::AtLeast =>
            {
                Some(format!(
                    "a card is exiled with {}",
                    self.objects(Objects::This)
                ))
            }
            Amount::Count(objects) => {
                if let Some((players, zone)) = whole_zone(*objects)
                    && n <= 1
                    && how_many(comparison, n) == "no"
                {
                    if players == Players::You && zone == Zone::Hand {
                        return Some("you have no cards in hand".to_owned());
                    }
                    let owner = self.possessive(players);
                    return Some(format!("{owner} {} has no cards in it", zone_name(zone)));
                }
                if n == 1
                    && comparison == Comparison::AtLeast
                    && let Some(phrase) = self.controls_one(*objects)
                {
                    return Some(phrase);
                }
                if !matches!(
                    objects,
                    Objects::InZoneOf {
                        zone: Zone::Graveyard,
                        ..
                    }
                ) && let Some((verb, noun)) = self.holding(left)
                {
                    return Some(format!("you {verb} {many} {noun}"));
                }
                let things = self.counted_objects(*objects);
                Some(format!("there are {many} {things}"))
            }
            Amount::Life(Players::You) => Some(format!("you have {many} life")),
            // "If no mana was spent to cast it", as Lavinia, Azorius Renegade says.
            Amount::ManaSpent(objects)
                if n == 0 && matches!(comparison, Comparison::Equal | Comparison::AtMost) =>
            {
                let subject = if matches!(objects, Objects::This | Objects::TriggeredOn) {
                    "it".to_owned()
                } else {
                    self.condition_subject(objects)
                };
                Some(format!("no mana was spent to cast {subject}"))
            }
            Amount::Fixed(_)
            | Amount::X
            | Amount::ThatMany
            | Amount::Carried
            | Amount::ThoseOf(_)
            | Amount::Times(..)
            | Amount::DividedBy { .. }
            | Amount::Half { .. }
            | Amount::Plus(..)
            | Amount::CardTypesAmong(_)
            | Amount::Power(_)
            | Amount::Toughness(_)
            | Amount::ManaValue(_)
            | Amount::ManaSpent(_)
            | Amount::Life(_)
            | Amount::PlayerCounters(..)
            | Amount::Most(..)
            | Amount::PlayersWho(..)
            | Amount::Devotion { .. }
            | Amount::If { .. }
            | Amount::SpellsCast(_)
            | Amount::SpellsCastThisGame(_)
            | Amount::CardsDrawn(_)
            | Amount::SpellsCastBefore
            | Amount::TimesReplicated
            | Amount::ColorsSpent => None,
        }
    }

    /// What a player has, as "[player] [controls] [lands]" says it, for an amount about
    /// you: the permanents you control, your life, the cards in your hand.
    fn holding(&mut self, amount: Amount) -> Option<(&'static str, String)> {
        match amount {
            Amount::Count(Objects::All {
                zone: Zone::Battlefield,
                filter,
            }) => {
                let rest = without_you(*filter)?;
                Some((
                    "control",
                    self.noun(rest, Kind::Permanent).plural(Kind::Permanent),
                ))
            }
            Amount::Count(Objects::InZoneOf {
                zone,
                players: Players::You,
                filter,
            }) => {
                let noun = self
                    .noun(*filter, Kind::Card(None))
                    .plural(Kind::Card(None));
                Some(("have", format!("{noun} in {}", zone_name(*zone))))
            }
            Amount::Count(Objects::All {
                zone: Zone::Hand,
                filter,
            }) => {
                let rest = without_you(*filter)?;
                let noun = self.noun(rest, Kind::Card(None)).plural(Kind::Card(None));
                Some(("have", format!("{noun} in hand")))
            }
            Amount::Life(Players::You) => Some(("have", "life".to_owned())),
            Amount::Fixed(_)
            | Amount::X
            | Amount::ThatMany
            | Amount::Carried
            | Amount::ThoseOf(_)
            | Amount::Count(_)
            | Amount::Times(..)
            | Amount::DividedBy { .. }
            | Amount::Half { .. }
            | Amount::Plus(..)
            | Amount::CardTypesAmong(_)
            | Amount::Power(_)
            | Amount::Toughness(_)
            | Amount::ManaValue(_)
            | Amount::Counters(..)
            | Amount::PlayerCounters(..)
            | Amount::Life(_)
            | Amount::Most(..)
            | Amount::PlayersWho(..)
            | Amount::Devotion { .. }
            | Amount::If { .. }
            | Amount::SpellsCast(_)
            | Amount::SpellsCastThisGame(_)
            | Amount::CardsDrawn(_)
            | Amount::SpellsCastBefore
            | Amount::TimesReplicated
            | Amount::ColorsSpent
            | Amount::ManaSpent(_) => None,
        }
    }
}

/// The part of a target's filter that names what kind of object it is, for "that artifact":
/// its card types, without "with mana value X or less" or who controls it.
fn kind_of(filter: Filter) -> Filter {
    filter.conjunction().map_or(filter, |parts| {
        parts
            .iter()
            .copied()
            .find(|part| matches!(part, Filter::Types(_)))
            .unwrap_or(Filter::Any)
    })
}

/// "Is", "isn't", "are", "aren't" after `what`, with "it is" as "it's".
fn be(what: &str, plural: bool, positive: bool) -> String {
    match (what, plural, positive) {
        ("it", _, true) => "it's".to_owned(),
        ("it", _, false) => "it isn't".to_owned(),
        (_, true, true) => format!("{what} are"),
        (_, true, false) => format!("{what} aren't"),
        (_, false, true) => format!("{what} is"),
        (_, false, false) => format!("{what} isn't"),
    }
}

/// "You're", "you're not", "an opponent is": `who` and the verb before "the starting player".
fn starting(who: &str, positive: bool) -> String {
    match (who, positive) {
        ("you", true) => "you're".to_owned(),
        ("you", false) => "you're not".to_owned(),
        _ => be(who, false, positive),
    }
}

/// "Five or more", "two or fewer", "exactly three", "no".
fn how_many(comparison: Comparison, n: u8) -> String {
    let word = number(n);
    match comparison {
        Comparison::LessThan if n == 1 => "no".to_owned(),
        Comparison::AtLeast => format!("{word} or more"),
        Comparison::AtMost | Comparison::Equal if n == 0 => "no".to_owned(),
        Comparison::AtMost => format!("{word} or fewer"),
        Comparison::Equal => format!("exactly {word}"),
        Comparison::MoreThan => format!("more than {word}"),
        Comparison::LessThan => format!("fewer than {word}"),
    }
}

/// The player and zone of objects that are a whole zone of one player's: "your library".
fn whole_zone(objects: Objects) -> Option<(Players, Zone)> {
    match objects {
        Objects::InZoneOf {
            zone,
            players,
            filter: Filter::Any,
        }
        | Objects::All {
            zone: zone @ (Zone::Library | Zone::Hand | Zone::Graveyard | Zone::Exile),
            filter: Filter::Whose(players),
        } => Some((*players, zone)),
        Objects::This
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
        | Objects::Other(_) => None,
    }
}

/// The filter without its "you control", when it has one.
fn without_you(filter: Filter) -> Option<Filter> {
    match filter {
        Filter::Whose(Players::You) => Some(Filter::Any),
        Filter::All([first, Filter::Whose(Players::You)]) => Some(*first),
        Filter::All([Filter::Whose(Players::You), second]) => Some(*second),
        Filter::Any
        | Filter::Types(_)
        | Filter::Supertypes(_)
        | Filter::SubtypeWord(_)
        | Filter::ColorWords(_)
        | Filter::Colorless
        | Filter::Colored
        | Filter::Whose(_)
        | Filter::Owned(_)
        | Filter::Attacking
        | Filter::Unblocked
        | Filter::EnteredThisTurn
        | Filter::AttackedThisTurn
        | Filter::WithCounter(_)
        | Filter::Tapped
        | Filter::Token
        | Filter::Named(_)
        | Filter::SameNameAs(_)
        | Filter::HasChosenName
        | Filter::ManaValueAtMost(_)
        | Filter::ManaCostIs(_)
        | Filter::PowerAtMost(_)
        | Filter::ToughnessAtMost(_)
        | Filter::ManaValueAtMostX
        | Filter::Keywords(_)
        | Filter::ManaValueAtMostPower
        | Filter::ManaValueIs(_)
        | Filter::ManaValueGreaterThan(_)
        | Filter::ManaValueAtMostOf(_)
        | Filter::Not(_)
        | Filter::All(_)
        | Filter::AnyOf(_)
        | Filter::InZone(_) => None,
    }
}

impl Ctx {
    /// The players an [`Amount::PlayersWho`] counts, one and many: "opponent who lost life
    /// this turn", "opponents who lost life this turn". The condition is read of each of them
    /// in the place of "you", so its "you" is left out.
    pub(super) fn players_who(
        &mut self,
        players: Players,
        condition: Condition,
    ) -> (String, String) {
        let (one, many) = match players {
            Players::EachOpponent => ("opponent".to_owned(), "opponents".to_owned()),
            Players::EachOther(Players::You) => {
                ("other player".to_owned(), "other players".to_owned())
            }
            Players::EachPlayer => ("player".to_owned(), "players".to_owned()),
            other @ (Players::You
            | Players::Target(_)
            | Players::ControllerOf(_)
            | Players::OwnerOf(_)
            | Players::Enchanted
            | Players::DefendingPlayer
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::EachOther(_)) => {
                let among = self.player(other);
                (
                    format!("player among {among}"),
                    format!("players among {among}"),
                )
            }
        };
        let said = self.condition(condition);
        let who = match said.strip_prefix("you ") {
            Some(rest) => format!("who {rest}"),
            None => format!("for whom {said}"),
        };
        (format!("{one} {who}"), format!("{many} {who}"))
    }
}

/// "You're the monarch", "you aren't the monarch", "an opponent has the initiative": `who`
/// holding a designation or not, said of "you" when `you`.
fn holding(who: &str, designation: crate::PlayerDesignation, you: bool, holds: bool) -> String {
    match (designation, you, holds) {
        (crate::PlayerDesignation::CitysBlessing, true, true) => {
            "you have the city's blessing".to_owned()
        }
        (crate::PlayerDesignation::CitysBlessing, true, false) => {
            "you don't have the city's blessing".to_owned()
        }
        (crate::PlayerDesignation::CitysBlessing, false, true) => {
            format!("{who} has the city's blessing")
        }
        (crate::PlayerDesignation::CitysBlessing, false, false) => {
            format!("{who} doesn't have the city's blessing")
        }
        (crate::PlayerDesignation::Monarch, true, true) => "you're the monarch".to_owned(),
        (crate::PlayerDesignation::Monarch, true, false) => "you aren't the monarch".to_owned(),
        (crate::PlayerDesignation::Monarch, false, true) => format!("{who} is the monarch"),
        (crate::PlayerDesignation::Monarch, false, false) => format!("{who} isn't the monarch"),
        (crate::PlayerDesignation::Initiative, true, true) => "you have the initiative".to_owned(),
        (crate::PlayerDesignation::Initiative, true, false) => {
            "you don't have the initiative".to_owned()
        }
        (crate::PlayerDesignation::Initiative, false, true) => format!("{who} has the initiative"),
        (crate::PlayerDesignation::Initiative, false, false) => {
            format!("{who} doesn't have the initiative")
        }
    }
}

/// The verb and the words of taking a designation: "become the monarch", "take the
/// initiative".
pub(super) fn taking(
    designation: crate::PlayerDesignation,
) -> ((&'static str, &'static str), &'static str) {
    match designation {
        crate::PlayerDesignation::Monarch => (("become", "becomes"), "the monarch"),
        crate::PlayerDesignation::Initiative => (("take", "takes"), "the initiative"),
        crate::PlayerDesignation::CitysBlessing => (("get", "gets"), "the city's blessing"),
    }
}

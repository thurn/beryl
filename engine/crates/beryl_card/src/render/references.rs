//! What the expressions of an effect say: which players ([`Players`]), which objects
//! ([`Objects`]), how many ([`Amount`]).

use super::filters::{Kind, zone_name, zone_of};
use super::paid::paid_object;
use super::words::{counted, list, plural};
use super::{Attached, Ctx};
use crate::effect::{Amount, Objects, Players};
use crate::filter::Filter;
use crate::ids::Zone;
use crate::index::SpecIx;
use crate::target::TargetKind;
use crate::trigger::{Subject, TriggerEvent};

impl Ctx {
    /// A player as the subject or object of a clause: "you", "each opponent", "target
    /// player" the first time and "that player" after, "its controller".
    pub(super) fn player(&mut self, players: Players) -> String {
        match players {
            Players::You => "you".to_owned(),
            Players::EachOpponent => "each opponent".to_owned(),
            Players::EachPlayer => "each player".to_owned(),
            Players::SubgameNonwinners => "each player who doesn't win the subgame".to_owned(),
            Players::Enchanted => "enchanted player".to_owned(),
            Players::DefendingPlayer => "defending player".to_owned(),
            Players::Target(n) => self.target(n).unwrap_or_else(|| "that player".to_owned()),
            Players::ControllerOf(Objects::Target(n)) if self.opponents_target(n) => {
                "that opponent".to_owned()
            }
            Players::ControllerOf(objects) => {
                format!("{} controller", self.objects_possessive(objects))
            }
            Players::OwnerOf(objects) => format!("{} owner", self.objects_possessive(objects)),
            Players::ThatPlayer => match self.group {
                Some(group) => self.player(group),
                None => "that player".to_owned(),
            },
            Players::EachOther(players) => match *players {
                Players::You => "each other player".to_owned(),
                other @ (Players::EachOpponent
                | Players::EachPlayer
                | Players::Target(_)
                | Players::ControllerOf(_)
                | Players::OwnerOf(_)
                | Players::Enchanted
                | Players::DefendingPlayer
                | Players::ThatPlayer
                | Players::SubgameNonwinners
                | Players::EachOther(_)) => {
                    format!("each player other than {}", self.player(other))
                }
            },
        }
    }

    /// Whose things they are: "your", "their" in a clause about the same player, "target
    /// player's", "its owner's".
    pub(super) fn possessive(&mut self, players: Players) -> String {
        if self.subject == Some(players) {
            return if players == Players::You {
                "your".to_owned()
            } else {
                "their".to_owned()
            };
        }
        match players {
            Players::You => "your".to_owned(),
            Players::ThatPlayer if self.group.is_some() => "their".to_owned(),
            other @ (Players::EachOpponent
            | Players::EachPlayer
            | Players::Target(_)
            | Players::ControllerOf(_)
            | Players::OwnerOf(_)
            | Players::Enchanted
            | Players::DefendingPlayer
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::EachOther(_)) => format!("{}'s", self.player(other)),
        }
    }

    /// Whether the `n`th target, already said, is a permanent an opponent controls, whose
    /// controller is then "that opponent": "Put target permanent an opponent controls on top
    /// of its owner's library. That opponent may put ...".
    fn opponents_target(&self, n: SpecIx) -> bool {
        let opponents = |filter: &Filter| matches!(filter, Filter::Whose(Players::EachOpponent));
        self.mentioned.get(n.index()).is_some_and(|&said| said)
            && self.targets.get(n.index()).is_some_and(|spec| {
                if let Filter::All(filters) = spec.filter {
                    filters.iter().any(opponents)
                } else {
                    opponents(&spec.filter)
                }
            })
    }

    /// The `n`th target: its phrase the first time it is said, `None` after.
    pub(super) fn target(&mut self, n: SpecIx) -> Option<String> {
        let spec = *self.targets.get(n.index())?;
        let said = self.mentioned.get_mut(n.index())?;
        if *said {
            return None;
        }
        *said = true;
        Some(self.target_phrase(spec))
    }

    /// Whether the `n`th target may be several objects or players.
    pub(super) fn target_is_plural(&self, n: SpecIx) -> bool {
        self.targets
            .get(n.index())
            .is_some_and(|spec| spec.several())
    }

    /// Every object in `zone` that passes `filter`: "all creatures", "all artifacts and
    /// enchantments", "all creature cards in all graveyards". Oracle text says "each" of
    /// permanents whose mana value is compared with an amount the effect works out: "each
    /// artifact, creature, and enchantment with mana value less than or equal to the amount of
    /// {E} paid this way".
    fn all_objects(&mut self, zone: Zone, filter: Filter) -> String {
        let kind = Kind::of_zone(zone);
        let noun = self.noun(filter, kind);
        if zone == Zone::Battlefield && filter.reads_amount().is_some() {
            return format!("each {}", noun.every(kind, false));
        }
        let place = match (zone, mentions_owner(filter)) {
            (Zone::Battlefield | Zone::Stack, _) | (_, true) => String::new(),
            (zone, false) => format!(" in all {}", plural(zone_name(zone))),
        };
        format!("all {}{place}", noun.every(kind, true))
    }

    /// The objects affected individually, as in "to each creature" and
    /// "on each creature you control".
    pub(super) fn each_of(&mut self, objects: Objects) -> String {
        if let Objects::All { zone, filter } = objects {
            let kind = Kind::of_zone(zone);
            format!("each {}", self.noun(filter, kind).singular(kind))
        } else {
            self.objects(objects)
        }
    }

    /// Objects as the object of a verb: "target creature" the first time and "it" after,
    /// "this creature", "all creatures", "the cards exiled with this artifact".
    pub(super) fn objects(&mut self, objects: Objects) -> String {
        match objects {
            Objects::This => {
                // "It" no longer means the discarded card once this object is named.
                self.those_named = self.those_named.or(self.discarded);
                self.this_word()
            }
            Objects::Target(n) => self.target(n).unwrap_or_else(|| self.pronoun(n)),
            Objects::AttachedTo => self.attached_to(),
            Objects::Those => match (self.those_named, self.plural) {
                (Some(true), _) => "the discarded cards",
                (Some(false), _) => "the discarded card",
                (None, true) => "them",
                (None, false) => "it",
            }
            .to_owned(),
            Objects::LastOfThose => "that card".to_owned(),
            // "For each of those cards, pay 4 life or put the card on top of your library."
            Objects::Each => "the card".to_owned(),
            Objects::TriggeredOn => self.triggered_on(),
            Objects::TriggeredOnIn(zone) => {
                format!("{} from {}", self.triggered_on(), owners_zone(zone))
            }
            Objects::ExiledWithThis => format!("the cards exiled with {}", self.this),
            Objects::LibraryTop { players, count } => {
                self.top_cards(*players, Amount::Fixed(count))
            }
            Objects::ExceptThose(&Objects::ExiledWithThis) => {
                format!("other cards exiled with {}", self.this)
            }
            Objects::ExceptThose(objects) => {
                format!("{} other than those", self.objects(*objects))
            }
            // "The creature cards among the top ten cards of your library".
            Objects::Matching(objects, filter) => {
                let kind = Kind::of_matching(*objects);
                let noun = self.noun(filter, kind).plural(kind);
                format!("the {noun} among {}", self.objects(*objects))
            }
            Objects::PutOntoBattlefieldWithThis => "that creature".to_owned(),
            Objects::Convoked => "each creature that convoked it".to_owned(),
            Objects::DrawnThisTurn(&players) => {
                format!(
                    "the cards in {} hand drawn this turn",
                    self.possessive(players)
                )
            }
            Objects::Carried | Objects::CarriedYouControl => match self.carried_tokens_plural {
                Some(false) => "it",
                Some(true) => "them",
                None => "that card",
            }
            .to_owned(),
            Objects::All { zone, filter } => self.all_objects(zone, filter),
            Objects::InZoneOf {
                zone,
                players,
                filter,
            } => {
                let owner = self.possessive(*players);
                if filter == Filter::Any {
                    format!("{owner} {}", zone_name(zone))
                } else {
                    let noun = self.noun(filter, Kind::Card(None));
                    format!(
                        "{} in {owner} {}",
                        noun.plural(Kind::Card(None)),
                        zone_name(zone)
                    )
                }
            }
            Objects::CardsIn { players, zones } => {
                let owner = self.possessive(*players);
                let names: Vec<String> = zones.iter().map(|&z| zone_name(z).to_owned()).collect();
                format!("{owner} {}", list(&names, "and"))
            }
            Objects::Paid(action) => paid_object(action).to_owned(),
            // "Each nonland card in your graveyard": an effect on the cards of one zone.
            Objects::Everywhere(filter) if zone_of(filter).is_some() => {
                let card = Kind::Card(zone_of(filter));
                format!("each {}", self.noun(filter, card).singular(card))
            }
            Objects::Everywhere(filter) => {
                let card = Kind::Card(None);
                let cards = self.noun(filter, card).plural(card);
                let spells = self.noun(filter, Kind::Spell).plural(Kind::Spell);
                let permanents = self.noun(filter, Kind::Permanent).plural(Kind::Permanent);
                format!("all {cards} that aren't on the battlefield, {spells}, and {permanents}")
            }
            // "Each other creature": one at a time, so the verb after it is singular.
            Objects::Other(&Objects::All { zone, filter }) => {
                let kind = Kind::of_zone(zone);
                format!("each other {}", self.noun(filter, kind).singular(kind))
            }
            Objects::Other(objects) => {
                format!("{} other than {}", self.objects(*objects), self.this)
            }
        }
    }

    /// One of the objects, with its article: "a card exiled with this artifact".
    pub(super) fn one_of(&mut self, objects: Objects) -> String {
        match objects {
            Objects::ExiledWithThis => format!("a card exiled with {}", self.this),
            Objects::PutOntoBattlefieldWithThis => "that creature".to_owned(),
            Objects::Convoked => "a creature that convoked it".to_owned(),
            Objects::DrawnThisTurn(&players) => {
                format!(
                    "a card in {} hand drawn this turn",
                    self.possessive(players)
                )
            }
            Objects::All { zone, filter } => {
                let kind = Kind::of_zone(zone);
                self.noun(filter, kind).indefinite(kind)
            }
            Objects::InZoneOf {
                zone,
                players,
                filter,
            } => {
                let owner = self.possessive(*players);
                let noun = self.noun(filter, Kind::Card(None));
                format!(
                    "{} in {owner} {}",
                    noun.indefinite(Kind::Card(None)),
                    zone_name(zone)
                )
            }
            Objects::CardsIn { players, zones } => {
                let owner = self.possessive(*players);
                let names: Vec<String> = zones.iter().map(|&z| zone_name(z).to_owned()).collect();
                format!("a card in {owner} {}", list(&names, "or"))
            }
            Objects::Other(&Objects::All { zone, filter }) => {
                let kind = Kind::of_zone(zone);
                format!("another {}", self.noun(filter, kind).singular(kind))
            }
            // "A creature card from among the top ten cards of your library".
            Objects::Matching(objects, filter) => {
                let kind = Kind::of_matching(*objects);
                let noun = self.noun(filter, kind).indefinite(kind);
                format!("{noun} from among {}", self.objects(*objects))
            }
            Objects::Other(_)
            | Objects::LibraryTop { .. }
            | Objects::ExceptThose(_)
            | Objects::Everywhere(_)
            | Objects::This
            | Objects::Target(_)
            | Objects::AttachedTo
            | Objects::Those
            | Objects::Each
            | Objects::LastOfThose
            | Objects::TriggeredOn
            | Objects::TriggeredOnIn(_)
            | Objects::Carried
            | Objects::CarriedYouControl
            | Objects::Paid(_) => self.objects(objects),
        }
    }

    /// Objects as they are counted: "creatures you control", "cards in your graveyard".
    pub(super) fn counted_objects(&mut self, objects: Objects) -> String {
        match objects {
            Objects::All { zone, filter } => {
                let kind = Kind::of_zone(zone);
                let noun = self.noun(filter, kind).plural(kind);
                // "Cards in all graveyards": a zone each player has one of, with no player
                // named by the filter.
                match zone {
                    Zone::Library | Zone::Hand | Zone::Graveyard if !mentions_owner(filter) => {
                        format!("{noun} in all {}s", zone_name(zone))
                    }
                    Zone::Library
                    | Zone::Hand
                    | Zone::Battlefield
                    | Zone::Graveyard
                    | Zone::Exile
                    | Zone::Stack
                    | Zone::Nowhere
                    | Zone::Merged => noun,
                }
            }
            Objects::InZoneOf {
                zone,
                players,
                filter,
            } => {
                let owner = self.possessive(*players);
                let noun = self.noun(filter, Kind::Card(None));
                format!(
                    "{} in {owner} {}",
                    noun.plural(Kind::Card(None)),
                    zone_name(zone)
                )
            }
            Objects::Other(&Objects::All { zone, filter }) => {
                let kind = Kind::of_zone(zone);
                format!("other {}", self.noun(filter, kind).plural(kind))
            }
            Objects::DrawnThisTurn(&players) => {
                format!("cards in {} hand drawn this turn", self.possessive(players))
            }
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
            | Objects::Carried
            | Objects::CarriedYouControl
            | Objects::CardsIn { .. }
            | Objects::Everywhere(_)
            | Objects::Paid(_)
            | Objects::Other(_)) => self.objects(other),
        }
    }

    /// Whose they are: "its", "this creature's", "target creature's".
    pub(super) fn objects_possessive(&mut self, objects: Objects) -> String {
        match objects {
            Objects::Those => if self.plural { "their" } else { "its" }.to_owned(),
            Objects::TriggeredOn
                if self.trigger.is_some_and(|trigger| {
                    matches!(trigger.event, TriggerEvent::BecomesTargetOfSpell)
                }) =>
            {
                "that spell's".to_owned()
            }
            Objects::TriggeredOn | Objects::TriggeredOnIn(_) | Objects::Paid(_) => "its".to_owned(),
            Objects::This if self.this_is_it => "its".to_owned(),
            Objects::Target(n) => match self.target(n) {
                Some(phrase) => format!("{phrase}'s"),
                None if self.target_is_plural(n) => "their".to_owned(),
                None => "its".to_owned(),
            },
            other @ (Objects::This
            | Objects::AttachedTo
            | Objects::Each
            | Objects::LastOfThose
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
            | Objects::Other(_)) => format!("{}'s", self.objects(other)),
        }
    }

    /// Whether the objects may be several, so a verb about them is plural.
    pub(super) fn is_plural(&self, objects: Objects) -> bool {
        match objects {
            Objects::Target(n) => self.target_is_plural(n),
            Objects::Those => self.plural,
            Objects::All { .. }
            | Objects::InZoneOf { .. }
            | Objects::CardsIn { .. }
            | Objects::ExiledWithThis
            | Objects::DrawnThisTurn(_)
            | Objects::Matching(..)
            | Objects::ExceptThose(_) => true,
            Objects::LibraryTop { count, .. } => count != 1,
            // "Each nonland card in your graveyard has": one at a time.
            Objects::Everywhere(filter) => zone_of(filter).is_none(),
            // "Each other creature is": one at a time.
            Objects::PutOntoBattlefieldWithThis
            | Objects::Convoked
            | Objects::Each
            | Objects::This
            | Objects::AttachedTo
            | Objects::LastOfThose
            | Objects::TriggeredOn
            | Objects::TriggeredOnIn(_)
            | Objects::Carried
            | Objects::CarriedYouControl
            | Objects::Paid(_)
            | Objects::Other(_) => false,
        }
    }

    /// The object the ability is on, or "it" in its own trigger's condition.
    pub(super) fn this_word(&self) -> String {
        if self.this_is_it {
            "it".to_owned()
        } else {
            self.this.clone()
        }
    }

    /// A target said before: "it", or "them" for several, and "that player" for a player.
    fn pronoun(&self, n: SpecIx) -> String {
        match self.targets.get(n.index()) {
            Some(spec) if spec.kind == TargetKind::Player => "that player".to_owned(),
            Some(spec) if spec.several() => "them".to_owned(),
            _ => "it".to_owned(),
        }
    }

    /// "Enchanted creature", "equipped creature"
    /// ([CR 303.4b](https://yawgatog.com/resources/magic-rules/#R3034b)): "The object or
    /// player an Aura is attached to is called enchanted."
    pub(super) fn attached_to(&self) -> String {
        match self.attached {
            Attached::Aura { creature: true, .. } | Attached::Equipment => match self.attached {
                Attached::Equipment => "equipped creature",
                Attached::Aura { .. } | Attached::Neither => "enchanted creature",
            },
            Attached::Aura { land: true, .. } => "enchanted land",
            Attached::Aura {
                creature: false,
                land: false,
                ..
            } => "enchanted permanent",
            Attached::Neither => "the permanent it's attached to",
        }
        .to_owned()
    }

    /// What the trigger event was about: "that card", "that spell", "that creature"
    /// ([CR 603.2](https://yawgatog.com/resources/magic-rules/#R6032)).
    fn triggered_on(&self) -> String {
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
            | TriggerEvent::LeavesGraveyard => "that card",
            TriggerEvent::Casts
            | TriggerEvent::CastsFrom(_)
            | TriggerEvent::BecomesTargetOfSpell => "that spell",
            TriggerEvent::CreatesTokens => "those tokens",
            TriggerEvent::PlaysLand => "that land",
            TriggerEvent::Leaves
            | TriggerEvent::BecomesTarget
            | TriggerEvent::ClassLevel(_)
            | TriggerEvent::Chapter { .. } => "that permanent",
            TriggerEvent::Enters
            | TriggerEvent::EntersUntapped
            | TriggerEvent::Dies
            | TriggerEvent::Attacks
            | TriggerEvent::Blocks
            | TriggerEvent::Mutates
            | TriggerEvent::PlayerAttacks
            | TriggerEvent::DealsDamage
            | TriggerEvent::TurnedFaceUp
            | TriggerEvent::BecomesMonstrous
            | TriggerEvent::DealsCombatDamageToPlayer(_) => "that creature",
            TriggerEvent::Step(_)
            | TriggerEvent::FirstStep(_)
            | TriggerEvent::MainPhase
            | TriggerEvent::Reflexive
            | TriggerEvent::Takes(_)
            | TriggerEvent::Miracle
            | TriggerEvent::Room(_)
            | TriggerEvent::State(_) => "it",
            TriggerEvent::CombatDamageBatch => "those creatures",
        }
        .to_owned()
    }

    pub(super) fn mana_value_above(&mut self, amount: Amount) -> String {
        if let Amount::Fixed(n) = amount {
            format!("with mana value {} or greater", u16::from(n) + 1)
        } else {
            format!("with mana value greater than {}", self.amount(amount))
        }
    }

    /// A number as Oracle text says it after "equal to": "3", "X", "the number of creatures
    /// you control", "that spell's mana value".
    pub(super) fn amount(&mut self, amount: Amount) -> String {
        match amount {
            Amount::Fixed(n) => n.to_string(),
            Amount::X => "X".to_owned(),
            Amount::ThatMany => self
                .paid_this_way
                .clone()
                .unwrap_or_else(|| "that many".to_owned()),
            Amount::Carried => "that amount".to_owned(),
            Amount::SpellsCastBefore => {
                "the number of other spells cast before it this turn".to_owned()
            }
            Amount::TimesReplicated => "the number of times its replicate cost was paid".to_owned(),
            Amount::ColorsSpent => "the number of colors of mana spent to cast this spell".into(),
            Amount::ManaSpent(objects) => {
                format!("the amount of mana spent to cast {}", self.objects(objects))
            }
            Amount::ThoseOf(players) => {
                let who = self.player(players);
                format!("the number of them {who} controlled")
            }
            Amount::Count(objects) => format!("the number of {}", self.counted_objects(*objects)),
            Amount::Times(n, amount) => format!("{n} times {}", self.amount(*amount)),
            Amount::Plus(n, amount) => format!("{} plus {n}", self.amount(*amount)),
            Amount::DividedBy { of, by } => self.divided_amount(*of, by),
            Amount::Half { of, round_up } => self.half(*of, round_up),
            Amount::CardTypesAmong(objects) => format!(
                "the number of card types among {}",
                self.counted_objects(*objects)
            ),
            Amount::Power(objects) => format!("{} power", self.objects_possessive(objects)),
            Amount::Toughness(objects) => {
                format!("{} toughness", self.objects_possessive(objects))
            }
            Amount::ManaValue(objects) => {
                format!("{} mana value", self.objects_possessive(objects))
            }
            Amount::Counters(objects, kind) => format!(
                "the number of {} counters on {}",
                kind.name(),
                self.objects(objects)
            ),
            Amount::PlayerCounters(players, kind) => {
                format!(
                    "the number of {} {} counters",
                    self.possessive(players),
                    kind.name()
                )
            }
            Amount::Life(players) => format!("{} life total", self.possessive(players)),
            Amount::SpellsCast(players) => {
                format!(
                    "the number of spells {} cast this turn",
                    self.player(players)
                )
            }
            Amount::SpellsCastThisGame(players) => {
                format!(
                    "the number of spells {} cast this game",
                    self.player(players)
                )
            }
            Amount::CardsDrawn(players) => {
                format!(
                    "the number of cards {} drew this turn",
                    self.player(players)
                )
            }
            Amount::Most(players, amount) => {
                let who = self.player(players);
                format!("the greatest {} among {who}", self.amount(*amount))
            }
            Amount::PlayersWho(players, condition) => {
                let (_, plural) = self.players_who(players, *condition);
                format!("the number of {plural}")
            }
            Amount::Devotion { players, colors } => self.devotion(players, colors),
            Amount::If { .. } => self.amount_if(amount),
        }
    }

    /// A number of things: "a card", "two cards", "X cards", "that many cards", "a card for
    /// each creature you control".
    pub(super) fn count_of(&mut self, amount: Amount, singular: &str, plural: &str) -> String {
        match amount {
            Amount::Fixed(n) => counted(n, singular, plural),
            Amount::X => format!("X {plural}"),
            Amount::ThatMany => format!("that many {plural}"),
            Amount::Plus(n, Amount::ThatMany) => {
                format!("that many {plural} plus {}", super::words::number(n))
            }
            Amount::ThoseOf(players) => {
                let who = match players {
                    Players::ThatPlayer => "they".to_owned(),
                    other @ (Players::You
                    | Players::EachOpponent
                    | Players::EachPlayer
                    | Players::Target(_)
                    | Players::ControllerOf(_)
                    | Players::OwnerOf(_)
                    | Players::Enchanted
                    | Players::DefendingPlayer
                    | Players::SubgameNonwinners
                    | Players::EachOther(_)) => {
                        if self.subject == Some(other) {
                            "they".to_owned()
                        } else {
                            self.player(other)
                        }
                    }
                };
                format!(
                    "{} for each of those permanents {who} controlled",
                    super::words::with_article(singular)
                )
            }
            Amount::Count(objects) => format!(
                "{} for each {}",
                super::words::with_article(singular),
                self.one_of_counted(*objects)
            ),
            Amount::PlayersWho(players, condition) => format!(
                "{} for each {}",
                super::words::with_article(singular),
                self.players_who(players, *condition).0
            ),
            other @ (Amount::Carried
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
            | Amount::Devotion { .. }
            | Amount::If { .. }
            | Amount::SpellsCast(_)
            | Amount::SpellsCastThisGame(_)
            | Amount::CardsDrawn(_)
            | Amount::SpellsCastBefore
            | Amount::TimesReplicated
            | Amount::ColorsSpent
            | Amount::ManaSpent(_)) => {
                format!("a number of {plural} equal to {}", self.amount(other))
            }
        }
    }

    /// An amount of something measured: "3 life", "X damage", "that much life", "2 damage
    /// for each card in your hand", "damage equal to its power".
    pub(super) fn quantity(&mut self, amount: Amount, unit: &str) -> String {
        match amount {
            Amount::Fixed(n) => format!("{n} {unit}"),
            Amount::X => format!("X {unit}"),
            Amount::ThatMany | Amount::Carried => format!("that much {unit}"),
            Amount::Count(objects) => {
                format!("1 {unit} for each {}", self.one_of_counted(*objects))
            }
            Amount::Times(n, Amount::Count(objects)) => {
                format!("{n} {unit} for each {}", self.one_of_counted(**objects))
            }
            Amount::PlayersWho(players, condition) => {
                format!(
                    "1 {unit} for each {}",
                    self.players_who(players, *condition).0
                )
            }
            Amount::Half {
                of: Amount::Life(_),
                ..
            } if unit == "life" => self.amount(amount),
            other @ (Amount::ThoseOf(_)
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
            | Amount::Devotion { .. }
            | Amount::If { .. }
            | Amount::SpellsCast(_)
            | Amount::SpellsCastThisGame(_)
            | Amount::CardsDrawn(_)
            | Amount::SpellsCastBefore
            | Amount::TimesReplicated
            | Amount::ColorsSpent
            | Amount::ManaSpent(_)) => format!("{unit} equal to {}", self.amount(other)),
        }
    }

    /// One of the objects counted, without its article: "creature you control".
    pub(super) fn one_of_counted(&mut self, objects: Objects) -> String {
        match objects {
            Objects::All { zone, filter } => {
                let kind = Kind::of_zone(zone);
                self.noun(filter, kind).singular(kind)
            }
            Objects::InZoneOf {
                zone,
                players,
                filter,
            } => {
                let owner = self.possessive(*players);
                let noun = self.noun(filter, Kind::Card(None));
                format!(
                    "{} in {owner} {}",
                    noun.singular(Kind::Card(None)),
                    zone_name(zone)
                )
            }
            Objects::DrawnThisTurn(&players) => {
                format!("card in {} hand drawn this turn", self.possessive(players))
            }
            // "For each instant and sorcery card exiled with it": the count follows the
            // sentence that names this object, so it is "it".
            Objects::Matching(&Objects::ExiledWithThis, filter) => {
                let card = Kind::Card(None);
                format!("{} exiled with it", self.noun(filter, card).singular(card))
            }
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
            | Objects::Carried
            | Objects::CarriedYouControl
            | Objects::CardsIn { .. }
            | Objects::Everywhere(_)
            | Objects::Paid(_)
            | Objects::Other(_)) => self.objects(other),
        }
    }
}

/// "Your graveyard": a zone of the controller's own, where a card they own is.
fn owners_zone(zone: Zone) -> String {
    format!("your {}", zone_name(zone))
}

/// Whether the filter says whose zone a card is in, so the zone is said with it.
pub(super) fn mentions_owner(filter: Filter) -> bool {
    if let Filter::Whose(_) = filter {
        true
    } else if let Filter::All(filters) = filter {
        filters.iter().any(|&f| mentions_owner(f))
    } else {
        false
    }
}

//! What a [`Filter`] says, as a noun phrase: "nonland permanent an opponent controls",
//! "instant or sorcery card in your graveyard", "artifact card with mana value 1 or less";
//! and what a [`TargetSpec`] says: "up to one other target nonland permanent".

use super::Ctx;
pub(super) use super::words::zone_name;
use super::words::{article, colors, keywords, list, plural, supertypes, types, with_article};
use crate::effect::{Objects, Players};
use crate::filter::Filter;
use crate::ids::Zone;
use crate::target::{Abilities, TargetKind, TargetSpec};
use crate::{BasicLandTypes, Types};

mod card_types;
mod divided;
mod zone;
pub(super) use card_types::names_noncreatures;
use zone::in_stack;
pub(super) use zone::zone_of;

/// The kind of thing a filter is read over, which names it when the filter names no type:
/// "permanent", "card", "spell", "player".
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Permanent,
    /// A card in a zone other than the battlefield and the stack, the zone named when known
    /// ("in your graveyard").
    Card(Option<Zone>),
    Spell,
    Player,
    /// A source of damage, whatever zone it is in: "a red source of your choice".
    Source,
    /// An ability on the stack: "activated or triggered ability".
    Ability(Abilities),
}

impl Kind {
    /// The kind of object an instruction over a zone means: permanents on the battlefield,
    /// spells on the stack and cards elsewhere
    /// ([CR 609.2](https://yawgatog.com/resources/magic-rules/#R6092)).
    pub(super) fn of_zone(zone: Zone) -> Kind {
        match zone {
            Zone::Battlefield | Zone::Nowhere | Zone::Merged => Kind::Permanent,
            Zone::Stack => Kind::Spell,
            Zone::Library | Zone::Hand | Zone::Graveyard | Zone::Exile | Zone::Command => {
                Kind::Card(Some(zone))
            }
        }
    }

    /// What the members of a set that pass a filter are called ([`Objects::Matching`]):
    /// permanents of a set on the battlefield, and cards of any other.
    pub(super) const fn of_matching(objects: Objects) -> Kind {
        let on_battlefield = matches!(
            objects,
            Objects::All {
                zone: Zone::Battlefield,
                ..
            } | Objects::InZoneOf {
                zone: Zone::Battlefield,
                ..
            }
        );
        if on_battlefield {
            Kind::Permanent
        } else {
            Kind::Card(None)
        }
    }
}

/// A phrase after a noun, either fixed ("you control") or agreeing with its number
/// ("with a +1/+1 counter on it" / "with +1/+1 counters on them").
enum Suffix {
    Fixed(String),
    Numbered { singular: String, plural: String },
}

impl Suffix {
    fn text(&self, several: bool) -> &str {
        match self {
            Suffix::Fixed(text) => text,
            Suffix::Numbered { singular, plural } => {
                if several {
                    plural
                } else {
                    singular
                }
            }
        }
    }
}

/// A noun phrase built from a filter: words before the noun, the noun or its alternatives,
/// and words after it.
#[derive(Default)]
pub(super) struct Noun {
    adjectives: Vec<String>,
    token: bool,
    /// The card types or subtypes it may be, any one of them: "creature", "enchantment",
    /// "planeswalker". Each subtype among them takes its own article ("a Plains or an
    /// Island").
    kinds: Vec<String>,
    /// Things it may be, each a noun phrase of its own that ends in the head noun ("non-Avatar
    /// creature card", "planeswalker card"), in place of `kinds` where an alternative says
    /// more than a type. Each takes its own article: "a non-Avatar creature card or a
    /// planeswalker card".
    alternatives: Vec<Noun>,
    /// Words after the noun: "you control", "in your graveyard", "with mana value 2 or
    /// less".
    suffixes: Vec<Suffix>,
}

impl Noun {
    /// Places a suffix before any `"with ..."` clause, so `"on the battlefield"` sits
    /// between `"creature"` (or `"creature you control"`) and `"with mana value ..."`.
    pub(super) fn before_with(&mut self, text: String) {
        let at = self
            .suffixes
            .iter()
            .position(|s| s.text(false).starts_with("with "))
            .unwrap_or(self.suffixes.len());
        self.suffixes.insert(at, Suffix::Fixed(text));
    }
}

/// One card that passes `filter`, with its article, as a prompt names what it takes: "an
/// artifact, creature, enchantment, or land card", "an artifact card with mana value 1 or
/// less". The text changes `words` are read through, as the ability that asks reads them.
pub fn render_card_filter(filter: Filter, words: &crate::words::Words) -> String {
    render_card_filter_with_x(filter, words, None)
}

/// [`render_card_filter`] for a spell or ability whose X is announced: "a green creature card
/// with mana value 3 or less" where the card reads "mana value X or less", as Arena's search
/// prompt of Green Sun's Zenith says it at X = 3.
pub fn render_card_filter_with_x(
    filter: Filter,
    words: &crate::words::Words,
    x: Option<u8>,
) -> String {
    let mut ctx = Ctx {
        words: *words,
        x,
        ..Ctx::bare(crate::ability::AbilityKind::Spell)
    };
    let kind = Kind::Card(None);
    ctx.noun(filter, kind).indefinite(kind)
}

/// What a target prompt names, as "a creature" or "an activated ability". `None` for any
/// target, which a prompt does not name.
pub fn render_target_subject(spec: TargetSpec, words: &crate::Words) -> Option<String> {
    render_optional_target_subject(spec, words).map(|noun| super::words::with_article(&noun))
}

/// The same without its article, for a prompt's "up to one player".
pub fn render_optional_target_subject(spec: TargetSpec, words: &crate::Words) -> Option<String> {
    let mut ctx = Ctx {
        words: *words,
        ..Ctx::bare(crate::AbilityKind::Spell)
    };
    (spec != TargetSpec::any_target()).then(|| ctx.target_noun(spec))
}

/// What a divided-damage or variable-target prompt names, as
/// `"any number of target creatures and/or planeswalkers"` (when `with_target` is true)
/// or `"any number of creatures and/or planeswalkers"` (when `with_target` is false).
pub fn render_divided_recipients(
    spec: TargetSpec,
    total: u8,
    words: &crate::Words,
    with_target: bool,
) -> String {
    let mut ctx = Ctx {
        words: *words,
        ..Ctx::bare(crate::AbilityKind::Spell)
    };
    ctx.divided_recipients_spec(spec, total, with_target)
}

impl Ctx {
    /// The noun phrase `filter` says of things of kind `kind`.
    pub(super) fn noun(&mut self, filter: Filter, kind: Kind) -> Noun {
        let mut noun = Noun::default();
        self.add(&mut noun, filter, kind);
        noun
    }

    /// The creatures matching a filter, including when it names no card type.
    pub(super) fn creatures_matching(&mut self, filter: Filter) -> String {
        let kind = Kind::Permanent;
        let mut noun = self.noun(Filter::Types(Types::CREATURE), kind);
        self.add(&mut noun, filter, kind);
        noun.plural(kind)
    }

    /// The object a name is compared with ([`Filter::SameNameAs`]): a target said before is
    /// "that card" in a graveyard, "that spell" on the stack and "that permanent" otherwise,
    /// as Surgical Extraction and Maelstrom Pulse word it.
    pub(super) fn same_name_as(&mut self, objects: Objects) -> String {
        let Objects::Target(n) = objects else {
            return self.objects(objects);
        };
        if let Some(phrase) = self.target(n) {
            return phrase;
        }
        match self.targets.get(n.index()).map(|spec| spec.kind) {
            Some(TargetKind::GraveyardCard) => "that card",
            Some(TargetKind::Spell | TargetKind::SpellOrTriggeredAbility) => "that spell",
            Some(TargetKind::SpellOrAbility) => "that spell or ability",
            _ => "that permanent",
        }
        .to_owned()
    }

    /// Adds what `filter` says to `noun`: each entry's template.
    #[expect(clippy::too_many_lines, reason = "one phrase per filter")]
    fn add(&mut self, noun: &mut Noun, filter: Filter, kind: Kind) {
        match filter {
            // The zone of `Filter::InZone` is the noun's own ("card in your graveyard"), which
            // `Filter::Whose` says.
            Filter::Any | Filter::InZone(_) => {}
            Filter::Types(Types::PERMANENT) => noun.kind_or_adjective(vec!["permanent".to_owned()]),
            Filter::Types(Types::NONLAND_PERMANENT) => {
                noun.kind_or_adjective(vec!["nonland permanent".to_owned()]);
            }
            Filter::Types(set) => noun.kind_or_adjective(types(set)),
            Filter::Supertypes(set) => noun.adjectives.extend(supertypes(set)),
            Filter::Keywords(set) => noun.suffix(format!("with {}", list(&keywords(set), "and"))),
            Filter::SubtypeWord(word) => {
                noun.kind_or_adjective(vec![word.read(&self.words).name().to_owned()]);
            }
            Filter::ColorWords(set) => noun
                .adjectives
                .push(list(&colors(set.read(&self.words)), "or")),
            Filter::Colorless => noun.adjectives.push("colorless".to_owned()),
            Filter::Colored => noun.adjectives.push("colored".to_owned()),
            Filter::Whose(players) => match kind {
                Kind::Card(Some(zone)) => {
                    let owner = self.zone_owner(*players);
                    noun.suffix(format!("in {owner} {}", zone_name(zone)));
                }
                Kind::Card(None) => {
                    let owner = self.zone_owner(*players);
                    noun.suffix(format!("in {owner} zones"));
                }
                Kind::Permanent | Kind::Spell | Kind::Source | Kind::Ability(_) => {
                    let who = self.controls(*players, true);
                    noun.suffix(who);
                }
                Kind::Player => {
                    if *players == Players::EachOpponent {
                        noun.kinds = vec!["opponent".to_owned()];
                    }
                }
            },
            Filter::Owned(players) => {
                let owner = self.zone_owner(*players);
                let verb = if owner == "your" {
                    "you own"
                } else {
                    "they own"
                };
                noun.suffix(verb.to_owned());
            }
            Filter::Tapped => noun.adjectives.push("tapped".to_owned()),
            Filter::Attacking => noun.adjectives.push("attacking".to_owned()),
            Filter::Unblocked => noun.adjectives.push("unblocked".to_owned()),
            Filter::AttackedThisTurn => noun.suffix("that attacked this turn".to_owned()),
            Filter::EnteredThisTurn => noun.suffix("that entered this turn".to_owned()),
            Filter::WithCounter(counter) => {
                let name = counter.name();
                noun.numbered_suffix(
                    format!("with {} counter on it", with_article(name)),
                    format!("with {name} counters on them"),
                );
            }
            Filter::Token => noun.token = true,
            Filter::Commander => noun.adjectives.push("commander".to_owned()),
            Filter::Named(name) => noun.suffix(format!("named {name}")),
            Filter::SameNameAs(objects) => {
                let that = self.same_name_as(*objects);
                noun.suffix(format!("with the same name as {that}"));
            }
            // "All cards with that name", as Cabal Therapy says of the name it chose.
            Filter::HasChosenName => noun.suffix("with that name".to_owned()),
            Filter::ManaValueAtMost(n) => noun.suffix(format!("with mana value {n} or less")),
            Filter::ManaValueAtMostX => {
                let x = self.x.map_or_else(|| "X".to_owned(), |x| x.to_string());
                noun.suffix(format!("with mana value {x} or less"));
            }
            // An attack trigger's Oracle text names X and says what it is at the end of the
            // sentence, as Guardian Scalelord's "return target nonland permanent card with
            // mana value X or less from your graveyard to the battlefield, where X is this
            // creature's power"; Arcane Proxy's enters trigger says "less than or equal to".
            Filter::ManaValueAtMostPower
                if self
                    .trigger
                    .is_some_and(|trigger| trigger.event == crate::TriggerEvent::Attacks) =>
            {
                self.power_is_x = true;
                noun.suffix("with mana value X or less".to_owned());
            }
            Filter::ManaValueAtMostPower => noun.suffix(format!(
                "with mana value less than or equal to {}'s power",
                self.this
            )),
            Filter::ManaValueIs(amount) => {
                let amount = self.amount(*amount);
                noun.suffix(format!("with mana value equal to {amount}"));
            }
            Filter::ManaValueGreaterThan(n) => noun.suffix(self.mana_value_above(*n)),
            Filter::ManaValueAtMostOf(amount) => {
                let amount = self.amount(*amount);
                noun.suffix(format!("with mana value less than or equal to {amount}"));
            }
            Filter::PowerAtMost(n) => noun.suffix(format!("with power {n} or less")),
            Filter::PowerLessThanThis => {
                noun.suffix(format!("with power less than {}'s power", self.this));
            }
            Filter::Renowned => noun.adjectives.push("renowned".to_owned()),
            Filter::Unpaired => noun.adjectives.push("unpaired".to_owned()),
            Filter::PowerAtLeast(n) => noun.suffix(format!("with power {n} or greater")),
            Filter::ToughnessAtMost(n) => noun.suffix(format!("with toughness {n} or less")),
            // "With mana cost {0} or {1}", as Urza's Saga says.
            Filter::ManaCostIs(costs) => {
                let each: Vec<String> = costs.iter().map(|&c| super::words::mana_text(c)).collect();
                noun.suffix(format!("with mana cost {}", list(&each, "or")));
            }
            Filter::Not(inner) => self.add_negated(noun, *inner, kind),
            Filter::All(
                [
                    Filter::ManaValueAtMost(max),
                    Filter::Not(Filter::ManaValueAtMost(below)),
                ],
            ) if below.checked_add(1) == Some(*max) => {
                noun.suffix(format!("with mana value {max}"));
            }
            Filter::All(filters) => {
                for &each in filters {
                    self.add(noun, each, kind);
                }
            }
            Filter::AnyOf(filters) => self.add_any_of(noun, filters, kind),
        }
    }

    /// Negated filter clause, with natural wording for mana-value lower bounds.
    fn add_negated(&mut self, noun: &mut Noun, inner: Filter, kind: Kind) {
        if let Filter::ManaValueAtMost(n) = inner
            && n < u8::MAX
        {
            noun.suffix(format!("with mana value {} or greater", n + 1));
        } else if let Filter::ManaValueAtMostOf(amount) = inner {
            noun.suffix(self.mana_value_above(*amount));
        } else {
            self.add_not(noun, inner, kind);
        }
    }

    /// Adds what "any of [filters]" says: "artifact or creature" where each alternative is a
    /// type, else each alternative as a noun phrase of its own.
    fn add_any_of(&mut self, noun: &mut Noun, filters: &[Filter], kind: Kind) {
        if let [
            Filter::PowerAtMost(power),
            Filter::ToughnessAtMost(toughness),
        ]
        | [
            Filter::ToughnessAtMost(toughness),
            Filter::PowerAtMost(power),
        ] = filters
            && power == toughness
        {
            noun.suffix(format!("with power or toughness {power} or less"));
            return;
        }
        if filters.len() == BasicLandTypes::SUBTYPES.len()
            && BasicLandTypes::SUBTYPES
                .iter()
                .all(|&(_, subtype)| filters.contains(&Filter::Subtype(subtype)))
            && !self.words.changes_subtypes()
        {
            noun.suffix("with a basic land type".to_owned());
            return;
        }
        // "A green or white creature": alternative colors are one adjective, in the order the
        // card lists them (Oracle text does not always put colors in WUBRG order).
        if let Some(each) = filters
            .iter()
            .map(|f| {
                if let Filter::ColorWords(set) = f {
                    Some(colors(set.read(&self.words)))
                } else {
                    None
                }
            })
            .collect::<Option<Vec<_>>>()
            && !each.is_empty()
        {
            let names: Vec<String> = each.into_iter().flatten().collect();
            noun.adjectives.push(list(&names, "or"));
            return;
        }
        let simple = filters
            .iter()
            .all(|f| matches!(f, Filter::Types(_) | Filter::SubtypeWord(_)));
        if simple {
            let mut kinds = Vec::new();
            for &each in filters {
                let mut one = Noun::default();
                self.add(&mut one, each, kind);
                kinds.extend(one.kinds);
            }
            noun.kind_or_adjective(kinds);
        } else if Noun::head(kind).is_some() && kind != Kind::Player {
            noun.alternatives = filters.iter().map(|&f| self.noun(f, kind)).collect();
        } else {
            let each: Vec<String> = filters
                .iter()
                .map(|&f| {
                    let one = self.noun(f, kind);
                    one.singular(kind)
                })
                .collect();
            noun.kinds = vec![list(&each, "or")];
        }
    }

    /// Adds what "not [filter]" says: "nonland", "untapped", "you don't control".
    fn add_not(&mut self, noun: &mut Noun, filter: Filter, kind: Kind) {
        match filter {
            Filter::Types(set) => noun
                .adjectives
                .extend(types(set).into_iter().map(|t| format!("non{t}"))),
            Filter::Supertypes(set) => noun
                .adjectives
                .extend(supertypes(set).into_iter().map(|t| format!("non{t}"))),
            Filter::SubtypeWord(word) => noun
                .adjectives
                .push(format!("non-{}", word.read(&self.words).name())),
            Filter::ColorWords(set) => noun.adjectives.extend(
                colors(set.read(&self.words))
                    .into_iter()
                    .map(|c| format!("non{c}")),
            ),
            Filter::Colorless => noun.adjectives.push("colored".to_owned()),
            Filter::Colored => noun.adjectives.push("colorless".to_owned()),
            Filter::Tapped => noun.adjectives.push("untapped".to_owned()),
            Filter::Attacking => noun.adjectives.push("nonattacking".to_owned()),
            Filter::AttackedThisTurn => noun.suffix("that didn't attack this turn".to_owned()),
            Filter::EnteredThisTurn => noun.suffix("that didn't enter this turn".to_owned()),
            Filter::WithCounter(counter) => {
                let name = counter.name();
                noun.numbered_suffix(
                    format!("with no {name} counters on it"),
                    format!("with no {name} counters on them"),
                );
            }
            Filter::Token => noun.adjectives.push("nontoken".to_owned()),
            Filter::Commander => noun.adjectives.push("noncommander".to_owned()),
            Filter::Whose(players) => {
                let who = self.controls(*players, false);
                noun.suffix(who);
            }
            Filter::Owned(players) => {
                let owner = self.zone_owner(*players);
                let verb = if owner == "your" {
                    "you don't own"
                } else {
                    "they don't own"
                };
                noun.suffix(verb.to_owned());
            }
            Filter::Named(name) => noun.suffix(format!("not named {name}")),
            Filter::Any
            | Filter::ManaValueAtMost(_)
            | Filter::ManaCostIs(_)
            | Filter::PowerAtMost(_)
            | Filter::PowerAtLeast(_)
            | Filter::ToughnessAtMost(_)
            | Filter::ManaValueAtMostX
            | Filter::Keywords(_)
            | Filter::ManaValueAtMostPower
            | Filter::PowerLessThanThis
            | Filter::Renowned
            | Filter::Unpaired
            | Filter::ManaValueIs(_)
            | Filter::ManaValueGreaterThan(_)
            | Filter::ManaValueAtMostOf(_)
            | Filter::SameNameAs(_)
            | Filter::HasChosenName
            | Filter::InZone(_)
            | Filter::Unblocked
            | Filter::Not(_)
            | Filter::All(_)
            | Filter::AnyOf(_) => {
                let inner = self.noun(filter, kind);
                noun.suffix(format!("that isn't {}", inner.indefinite(kind)));
            }
        }
    }

    /// "You control", "an opponent controls", and with `does` false, "you don't control".
    pub(super) fn controls(&mut self, players: Players, does: bool) -> String {
        let (who, third) = match players {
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
        };
        match (does, third) {
            (true, false) => format!("{who} control"),
            (true, true) => format!("{who} controls"),
            (false, false) => format!("{who} don't control"),
            (false, true) => format!("{who} doesn't control"),
        }
    }

    /// What one instance of the word "target" says, such as "target creature", "up to one
    /// other target nonland permanent" or "two target players"
    /// ([CR 115.1](https://yawgatog.com/resources/magic-rules/#R1151)).
    pub(super) fn target_phrase(&mut self, spec: TargetSpec) -> String {
        let (kind, prefix) = match spec.kind {
            // "Target player or planeswalker": a player, or a permanent the filter accepts.
            TargetKind::PermanentOrPlayer
                if spec.filter == Filter::Types(crate::Types::PLANESWALKER) =>
            {
                (Kind::Permanent, "player or ")
            }
            TargetKind::Permanent | TargetKind::PermanentOrPlayer => (Kind::Permanent, ""),
            TargetKind::Spell | TargetKind::SpellOrAbility => (Kind::Spell, ""),
            TargetKind::SpellOrPermanent => (Kind::Permanent, "spell or "),
            TargetKind::SpellOrTriggeredAbility => (Kind::Spell, "triggered ability or "),
            TargetKind::GraveyardCard => (Kind::Card(Some(Zone::Graveyard)), ""),
            TargetKind::Player => (Kind::Player, ""),
            TargetKind::Ability | TargetKind::ActivatedAbility | TargetKind::TriggeredAbility => (
                Kind::Ability(spec.kind.abilities().expect("an ability")),
                "",
            ),
        };
        if spec == TargetSpec::any_target() {
            return "any target".to_owned();
        }
        let several = spec.several();
        let (prefix, named) = if spec.kind == TargetKind::SpellOrPermanent
            && let Filter::AnyOf(branches) = spec.filter
            && branches.iter().any(|&branch| in_stack(branch))
        {
            let each: Vec<String> = branches
                .iter()
                .map(|&branch| {
                    let branch_kind = if in_stack(branch) {
                        Kind::Spell
                    } else {
                        Kind::Permanent
                    };
                    let one = self.noun(branch, branch_kind);
                    if several {
                        one.plural(branch_kind)
                    } else {
                        one.singular(branch_kind)
                    }
                })
                .collect();
            ("", list(&each, "or"))
        } else {
            let mut noun = self.noun(spec.filter, kind);
            if spec.whose_carried {
                // The player an attack trigger carries is the defending player (see CR 508.5).
                let attacks = self
                    .trigger
                    .is_some_and(|trigger| trigger.event == crate::TriggerEvent::Attacks);
                let who = if attacks {
                    "defending player"
                } else {
                    "that player"
                };
                noun.suffix(format!("{who} controls"));
            }
            let named = if several {
                noun.phrase_joined(kind, true, "and/or")
            } else {
                noun.singular(kind)
            };
            (prefix, named)
        };
        let other = if spec.other {
            if spec.count == 1 && !spec.optional {
                "another "
            } else {
                "other "
            }
        } else {
            ""
        };
        let count = match (spec.optional, spec.count) {
            (true, _) if spec.up_to_x => "up to X ".to_owned(),
            (true, _) if spec.up_to_carried => "up to that many ".to_owned(),
            (true, n) => format!("up to {} ", super::words::number(n)),
            (false, 1) => String::new(),
            (false, n) => format!("{} ", super::words::number(n)),
        };
        // "Target spell or ability": the filter names the spells.
        let abilities = match (spec.kind, several) {
            (TargetKind::SpellOrAbility, false) => " or ability",
            (TargetKind::SpellOrAbility, true) => " or abilities",
            _ => "",
        };
        // "With a single target" (see CR 115.9a).
        let single = if spec.single_target {
            " with a single target"
        } else {
            ""
        };
        format!("{count}{other}target {prefix}{named}{abilities}{single}")
    }

    /// What the word "target" may choose, without the word: "creature or Vehicle", as an
    /// Aura's "Enchant creature or Vehicle" says it
    /// ([CR 702.5a](https://yawgatog.com/resources/magic-rules/#R7025a)).
    pub(super) fn target_noun(&mut self, spec: TargetSpec) -> String {
        let kind = match spec.kind {
            TargetKind::Spell
            | TargetKind::SpellOrTriggeredAbility
            | TargetKind::SpellOrAbility => Kind::Spell,
            TargetKind::GraveyardCard => Kind::Card(Some(Zone::Graveyard)),
            TargetKind::Player => Kind::Player,
            TargetKind::Ability | TargetKind::ActivatedAbility | TargetKind::TriggeredAbility => {
                Kind::Ability(spec.kind.abilities().expect("an ability"))
            }
            TargetKind::Permanent
            | TargetKind::SpellOrPermanent
            | TargetKind::PermanentOrPlayer => Kind::Permanent,
        };
        let noun = self.noun(spec.filter, kind);
        noun.singular(kind)
    }

    /// Whose zone it is, as the owner of the cards in it: "your", "an opponent's".
    pub(super) fn zone_owner(&mut self, players: Players) -> String {
        match players {
            Players::EachOpponent => "an opponent's".to_owned(),
            Players::EachPlayer => "a".to_owned(),
            other @ (Players::You
            | Players::Target(_)
            | Players::ControllerOf(_)
            | Players::OwnerOf(_)
            | Players::Enchanted
            | Players::DefendingPlayer
            | Players::GiftRecipient
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::EachOther(_)) => self.possessive(other),
        }
    }
}

impl Noun {
    /// Adds words directly after the head noun, before any filter qualifications.
    pub(super) fn prepend_suffix(&mut self, text: String) {
        self.suffixes.insert(0, Suffix::Fixed(text));
    }

    /// Appends a suffix that reads the same for singular and plural nouns.
    fn suffix(&mut self, text: String) {
        self.suffixes.push(Suffix::Fixed(text));
    }

    /// Appends a suffix whose wording agrees with whether the noun is singular or plural.
    fn numbered_suffix(&mut self, singular: String, plural: String) {
        self.suffixes.push(Suffix::Numbered { singular, plural });
    }

    /// Sets the kinds, or when they are set, says these as words before them ("artifact
    /// creature").
    fn kind_or_adjective(&mut self, names: Vec<String>) {
        if self.kinds.is_empty() && self.alternatives.is_empty() {
            self.kinds = names;
        } else {
            self.adjectives.push(list(&names, "or"));
        }
    }

    /// The noun the kind of thing gives when the filter names none, or after the types it
    /// names ("artifact card").
    fn head(kind: Kind) -> Option<&'static str> {
        match kind {
            Kind::Permanent => None,
            Kind::Card(_) => Some("card"),
            Kind::Spell => Some("spell"),
            Kind::Player => Some("player"),
            Kind::Source => Some("source"),
            Kind::Ability(abilities) => Some(abilities.noun()),
        }
    }

    /// The phrase, one thing or several.
    fn phrase(&self, kind: Kind, several: bool) -> String {
        self.phrase_joined(kind, several, "or")
    }

    /// The phrase for every object it describes, whose kinds Oracle text joins with "and":
    /// "all artifacts and enchantments", "each artifact, creature, and enchantment".
    pub(super) fn every(&self, kind: Kind, several: bool) -> String {
        self.phrase_joined(kind, several, "and")
    }

    /// The phrase, one thing or several, with its kinds joined by `joiner`.
    fn phrase_joined(&self, kind: Kind, several: bool, joiner: &str) -> String {
        let form = |noun: &String| if several { plural(noun) } else { noun.clone() };
        let kinds: Vec<String> = self.kinds.iter().map(form).collect();
        let head = if self.token && kind == Kind::Permanent {
            Some("token")
        } else {
            Noun::head(kind)
        };
        let named = match (kinds.as_slice(), head) {
            _ if !self.alternatives.is_empty() => {
                let each: Vec<String> = (self.alternatives.iter())
                    .map(|one| one.phrase(kind, several))
                    .collect();
                list(&each, "or")
            }
            ([], None) => form(&"permanent".to_owned()),
            ([], Some(head)) => form(&head.to_owned()),
            (_, None) => list(&kinds, joiner),
            (_, Some(_)) if kind == Kind::Player => list(&kinds, joiner),
            (_, Some(head)) => format!("{} {}", list(&self.kinds, joiner), form(&head.to_owned())),
        };
        // "Noncreature, nonland card": negated types are listed with commas.
        let mut words: Vec<String> = Vec::new();
        for adjective in &self.adjectives {
            match words.last_mut() {
                Some(last) if last.starts_with("non") && adjective.starts_with("non") => {
                    last.push_str(", ");
                    last.push_str(adjective);
                }
                _ => words.push(adjective.clone()),
            }
        }
        if self.token && kind != Kind::Permanent {
            words.push("token".to_owned());
        }
        words.push(named);
        words.extend(self.suffixes.iter().map(|s| s.text(several).to_owned()));
        words.join(" ")
    }

    /// Its adjectives alone, when it says nothing else of what it describes: "untapped", as
    /// "as long as this artifact is untapped" says it.
    pub(super) fn adjectives_only(&self) -> Option<String> {
        (self.kinds.is_empty()
            && self.alternatives.is_empty()
            && self.suffixes.is_empty()
            && !self.token
            && !self.adjectives.is_empty())
        .then(|| self.adjectives.join(" "))
    }

    /// One of them: "nonland permanent an opponent controls".
    pub(super) fn singular(&self, kind: Kind) -> String {
        self.phrase(kind, false)
    }

    /// Several of them: "creatures you control".
    pub(super) fn plural(&self, kind: Kind) -> String {
        self.phrase(kind, true)
    }

    /// The permanent named again after it was described: "that creature" when it is of one
    /// kind, else "that permanent".
    pub(super) fn that_permanent(&self) -> String {
        match self.kinds.as_slice() {
            [one] => format!("that {one}"),
            _ => "that permanent".to_owned(),
        }
    }

    /// One of them with its article: "a creature", "an artifact card", and "a Plains or an
    /// Island" for subtypes, which each take their own.
    pub(super) fn indefinite(&self, kind: Kind) -> String {
        let subtypes = self.kinds.len() > 1
            && self.adjectives.is_empty()
            && !self.token
            && Noun::head(kind).is_none()
            && self.kinds.iter().all(|k| k.starts_with(char::is_uppercase));
        if !self.alternatives.is_empty() {
            let each: Vec<String> = (self.alternatives.iter())
                .map(|one| one.indefinite(kind))
                .collect();
            let mut words = self.adjectives.clone();
            words.push(list(&each, "or"));
            words.extend(self.suffixes.iter().map(|s| s.text(false).to_owned()));
            return words.join(" ");
        }
        if subtypes {
            let each: Vec<String> = self.kinds.iter().map(|k| with_article(k)).collect();
            let mut words = vec![list(&each, "or")];
            words.extend(self.suffixes.iter().map(|s| s.text(false).to_owned()));
            return words.join(" ");
        }
        let phrase = self.singular(kind);
        format!("{} {phrase}", article(&phrase))
    }
}

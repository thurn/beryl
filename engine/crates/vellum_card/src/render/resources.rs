//! Templates for what a player gets, loses or counts out: cards drawn, discarded and milled,
//! life, mana, counters, tokens, and permanents untapped.

use super::Ctx;
use super::filters::Kind;
use super::words::{list, mana_set, number, symbol, with_article};
use crate::characteristics::{Keywords, Types};
use crate::counter::CounterKind;
use crate::definition::CardDef;
use crate::effect::{Amount, Objects, Players};
use crate::filter::Filter;
use crate::mana::{ManaColor, Term};

impl Ctx {
    /// "Sacrifice two creatures", "each player sacrifices a creature of their choice", and "sacrifice
    /// another creature or an artifact". With `other` and one permanent, the article of the first
    /// alternative gives way to "another".
    pub(super) fn sacrifice_chosen(
        &mut self,
        player: Players,
        filter: Filter,
        count: Amount,
        distinct_types: Types,
        other: bool,
    ) -> Vec<String> {
        vec![self.clause(player, ("sacrifice", "sacrifices"), |c| {
            let kind = Kind::Permanent;
            if !distinct_types.is_empty() {
                let types = [
                    Types::CREATURE,
                    Types::ARTIFACT,
                    Types::ENCHANTMENT,
                    Types::LAND,
                    Types::PLANESWALKER,
                    Types::BATTLE,
                ];
                let names: Vec<_> = types
                    .into_iter()
                    .filter(|&ty| distinct_types.contains(ty))
                    .map(|ty| c.noun(Filter::Types(ty), kind).indefinite(kind))
                    .collect();
                return list(&names, "and");
            }
            let noun = c.noun(filter, kind);
            let (one, many) = (noun.singular(kind), noun.plural(kind));
            let chosen = if other && count == Amount::Fixed(1) {
                // "Another creature or an artifact": the article of the first alternative
                // gives way to "another".
                let with_article = if let Filter::AnyOf(parts) = filter {
                    let each: Vec<String> = parts
                        .iter()
                        .map(|&part| c.noun(part, kind).indefinite(kind))
                        .collect();
                    list(&each, "or")
                } else {
                    noun.indefinite(kind)
                };
                let rest = with_article
                    .split_once(' ')
                    .map_or(one.as_str(), |(_, r)| r);
                format!("another {rest}")
            } else {
                c.count_of(count, &one, &many)
            };
            if player == Players::You {
                chosen
            } else {
                format!("{chosen} of their choice")
            }
        })]
    }

    /// "Discard two cards", or "discard your hand".
    pub(super) fn discard(&mut self, player: Players, count: Amount) -> Vec<String> {
        let hand = crate::effect::build::hand_of(&Players::You);
        let clause =
            if player == Players::You && matches!(count, Amount::Count(cards) if *cards == hand) {
                self.clause(player, ("discard", "discards"), |_| "your hand".to_owned())
            } else {
                self.cards(player, ("discard", "discards"), count)
            };
        self.discarded = Some(self.plural);
        self.those_named = None;
        vec![clause]
    }

    /// "You may discard up to two cards".
    pub(super) fn discard_up_to(&mut self, player: Players, count: Amount) -> Vec<String> {
        self.may = true;
        let clause = self.clause(player, ("discard", "discards"), |c| {
            let cards = if count == Amount::Fixed(1) {
                "one card".to_owned()
            } else {
                c.count_of(count, "card", "cards")
            };
            format!("up to {cards}")
        });
        self.plural = count != Amount::Fixed(1);
        self.discarded = Some(self.plural);
        self.those_named = None;
        vec![clause]
    }

    /// "Target player discards X cards at random".
    pub(super) fn discard_at_random(&mut self, player: Players, count: Amount) -> Vec<String> {
        let clause = self.cards(player, ("discard", "discards"), count);
        self.discarded = Some(self.plural);
        self.those_named = None;
        vec![format!("{clause} at random")]
    }

    /// "That player discards that card" when the choice named the hand's owner.
    pub(super) fn discard_named(&mut self, cards: Objects, player: Option<Players>) -> String {
        let plural = self.is_plural(cards);
        let object = match (cards, self.those_named, plural) {
            (Objects::Those, None, false) => "that card".to_owned(),
            (Objects::Those, None, true) => "those cards".to_owned(),
            _ => self.objects(cards),
        };
        let clause = match player {
            Some(player) => self.clause(player, ("discard", "discards"), |_| object),
            None if plural => format!("the owners of {object} discard them"),
            None => format!("the owner of {object} discards it"),
        };
        self.plural = plural;
        self.discarded = Some(plural);
        self.those_named = None;
        clause
    }

    /// "Create a 1/1 white Soldier creature token that's tapped and attacking that player or
    /// a planeswalker they control".
    pub(super) fn create_attacking_tokens(
        &mut self,
        player: Players,
        token: &'static CardDef,
        count: Amount,
        attacking: Players,
    ) -> Vec<String> {
        vec![self.clause(player, ("create", "creates"), |c| {
            let tokens = c.tokens(token, count);
            let that = if matches!(count, Amount::Fixed(1)) {
                "that's"
            } else {
                "that are"
            };
            // Oracle leaves the defender unsaid when any opponent may be attacked ("tapped and
            // attacking", as Gut, True Soul Zealot's token): its controller chooses the defender.
            if attacking == Players::EachOpponent {
                return format!("{tokens} {that} tapped and attacking");
            }
            let whom = c.player(attacking);
            format!("{tokens} {that} tapped and attacking {whom} or a planeswalker they control")
        })]
    }

    /// "Put a +1/+1 counter on target creature", or with `on` false, "remove two charge
    /// counters from this artifact".
    pub(super) fn counters(
        &mut self,
        objects: Objects,
        kind: CounterKind,
        count: Amount,
        on: bool,
    ) -> Vec<String> {
        let name = kind.name();
        let counters = self.count_of(
            count,
            &format!("{name} counter"),
            &format!("{name} counters"),
        );
        let (verb, word) = if on {
            (("put", "puts"), "on")
        } else {
            (("remove", "removes"), "from")
        };
        let rest = format!("{counters} {word} {}", self.each_of(objects));
        vec![self.clause(Players::You, verb, |_| rest.clone())]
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

    /// "Remove all counters from it".
    pub(super) fn remove_all_counters(&mut self, objects: Objects) -> Vec<String> {
        let from = format!("all counters from {}", self.objects(objects));
        vec![self.clause(Players::You, ("remove", "removes"), |_| from.clone())]
    }

    /// "Double the number of +1/+1 counters on each creature you control".
    pub(super) fn double_counters(&mut self, objects: Objects, kind: CounterKind) -> Vec<String> {
        let target = self.each_of(objects);
        let on = format!("the number of {} counters on {target}", kind.name());
        vec![self.clause(Players::You, ("double", "doubles"), |_| on.clone())]
    }

    /// "Add {G}{G}", or "add an amount of {G} equal to its power".
    pub(super) fn add_mana_of_kind(
        &mut self,
        player: Players,
        kind: ManaColor,
        amount: Amount,
    ) -> Vec<String> {
        vec![self.clause(player, ("add", "adds"), |c| match amount {
            Amount::Fixed(n) => symbol(kind).repeat(usize::from(n)),
            other @ (Amount::X
            | Amount::ThatMany
            | Amount::Carried
            | Amount::ThoseOf(_)
            | Amount::Count(_)
            | Amount::Times(..)
            | Amount::DividedBy { .. }
            | Amount::Half { .. }
            | Amount::Plus(..)
            | Amount::CardTypesAmong(_)
            | Amount::DifferentPowers(_)
            | Amount::Party(_)
            | Amount::Power(_)
            | Amount::Toughness(_)
            | Amount::Devoured(_)
            | Amount::ManaValue(_)
            | Amount::Counters(..)
            | Amount::PlayerCounters(..)
            | Amount::Life(_)
            | Amount::Most(..)
            | Amount::Fewest(..)
            | Amount::PlayersWho(..)
            | Amount::Devotion { .. }
            | Amount::If { .. }
            | Amount::SpellsCast(_)
            | Amount::SpellsCastThisGame(_)
            | Amount::Speed(_)
            | Amount::CardsDrawn(_)
            | Amount::SpellsCastBefore
            | Amount::TimesReplicated
            | Amount::TimesKicked
            | Amount::ColorsSpent
            | Amount::ManaSpent(_)) => {
                format!("an amount of {} equal to {}", symbol(kind), c.amount(other))
            }
        })]
    }

    /// "Add four mana of any one color" or "Add two mana in any combination of colors".
    pub(super) fn add_mana_with_color_choice(
        &mut self,
        player: Players,
        amount: Amount,
        colors: &str,
    ) -> Vec<String> {
        vec![self.clause(player, ("add", "adds"), |c| match amount {
            Amount::Fixed(1) => "one mana of any color".to_owned(),
            Amount::Fixed(n) => format!("{} mana {colors}", number(n)),
            Amount::X => format!("X mana {colors}"),
            other @ (Amount::ThatMany
            | Amount::Carried
            | Amount::ThoseOf(_)
            | Amount::Count(_)
            | Amount::Times(..)
            | Amount::DividedBy { .. }
            | Amount::Half { .. }
            | Amount::Plus(..)
            | Amount::CardTypesAmong(_)
            | Amount::DifferentPowers(_)
            | Amount::Party(_)
            | Amount::Power(_)
            | Amount::Toughness(_)
            | Amount::Devoured(_)
            | Amount::ManaValue(_)
            | Amount::Counters(..)
            | Amount::PlayerCounters(..)
            | Amount::Life(_)
            | Amount::Most(..)
            | Amount::Fewest(..)
            | Amount::PlayersWho(..)
            | Amount::Devotion { .. }
            | Amount::If { .. }
            | Amount::SpellsCast(_)
            | Amount::SpellsCastThisGame(_)
            | Amount::Speed(_)
            | Amount::CardsDrawn(_)
            | Amount::SpellsCastBefore
            | Amount::TimesReplicated
            | Amount::TimesKicked
            | Amount::ColorsSpent
            | Amount::ManaSpent(_)) => format!("X mana {colors}, where X is {}", c.amount(other)),
        })]
    }

    /// "Add one mana of any color", the kinds a mana ability's activator chooses from.
    pub(super) fn add_mana(&mut self, player: Players, mana: crate::ManaSet) -> Vec<String> {
        vec![self.clause(player, ("add", "adds"), |_| mana_set(mana))]
    }

    /// "Add {W}{U}", "add {B} for each Swamp you control" or "add {W}{W}, {W}{U}, or {U}{U}":
    /// the terms of the mana ability being written ([`crate::Ability::product`]).
    pub(super) fn add_product(&mut self, player: Players) -> Vec<String> {
        let terms = self.ability.map_or(&[][..], |a| a.product());
        // A product whose amounts say "instead" ([`Amount::If`]): what it makes without the
        // condition, then what it makes with it, as "Add {C}. If a card is exiled with Ugin's
        // Labyrinth, add {C}{C} instead."
        if let Some(condition) = instead_condition(terms) {
            let pick = |take_then: bool| {
                terms.iter().filter_map(move |term| {
                    let amount = match term.amount {
                        Amount::If {
                            then, otherwise, ..
                        } => {
                            if take_then {
                                *then
                            } else {
                                *otherwise
                            }
                        }
                        other @ (Amount::Fixed(_)
                        | Amount::X
                        | Amount::ThatMany
                        | Amount::Carried
                        | Amount::ThoseOf(_)
                        | Amount::Count(_)
                        | Amount::Times(..)
                        | Amount::Plus(..)
                        | Amount::DividedBy { .. }
                        | Amount::Half { .. }
                        | Amount::CardTypesAmong(_)
                        | Amount::DifferentPowers(_)
                        | Amount::Party(_)
                        | Amount::Power(_)
                        | Amount::Toughness(_)
                        | Amount::Devoured(_)
                        | Amount::ManaValue(_)
                        | Amount::Counters(..)
                        | Amount::Life(_)
                        | Amount::Most(..)
                        | Amount::Fewest(..)
                        | Amount::SpellsCast(_)
                        | Amount::SpellsCastThisGame(_)
                        | Amount::Speed(_)
                        | Amount::CardsDrawn(_)
                        | Amount::SpellsCastBefore
                        | Amount::TimesReplicated
                        | Amount::TimesKicked
                        | Amount::ColorsSpent
                        | Amount::ManaSpent(_)
                        | Amount::PlayerCounters(..)
                        | Amount::PlayersWho(..)
                        | Amount::Devotion { .. }) => other,
                    };
                    (amount != Amount::Fixed(0)).then_some(Term { amount, ..*term })
                })
            };
            let without = self.product_text(pick(false));
            let with = self.product_text(pick(true));
            let first = self.clause(player, ("add", "adds"), |_| without.clone());
            let condition = self.condition(condition);
            // Oracle text puts "instead" after the mana when the kinds stay the same, as
            // "add two mana of any one color instead", and before it when they change, as
            // "instead add one mana of any color".
            let kinds = |take_then: bool| pick(take_then).map(|t| t.kinds).collect::<Vec<_>>();
            let second = if kinds(false) == kinds(true) {
                format!("if {condition}, add {with} instead")
            } else {
                format!("if {condition}, instead add {with}")
            };
            return vec![first, second];
        }
        let text = self.product_text(terms.iter().copied());
        vec![self.clause(player, ("add", "adds"), |_| text.clone())]
    }

    /// "Your devotion to black", "your devotion to white and black" (CR 700.5).
    pub(super) fn devotion(&mut self, players: Players, colors: crate::Colors) -> String {
        let colors = super::words::list(&super::words::colors(colors), "and");
        format!("{} devotion to {colors}", self.possessive(players))
    }

    /// An amount divided by a printed divisor, rounded down.
    pub(super) fn divided_amount(&mut self, of: Amount, by: u8) -> String {
        format!(
            "{} divided by {}, rounded down",
            self.amount(of),
            number(by)
        )
    }

    /// "Half [amount], rounded up" ([`Amount::Half`]).
    pub(super) fn half(&mut self, of: Amount, round_up: bool) -> String {
        let whole = if let Amount::Life(players) = of {
            format!("{} life", self.possessive(players))
        } else {
            self.amount(of)
        };
        let direction = if round_up { "up" } else { "down" };
        format!("half {whole}, rounded {direction}")
    }

    /// One of two amounts ([`Amount::If`]) where no sentence says "instead" around it.
    pub(super) fn amount_if(&mut self, amount: Amount) -> String {
        let Amount::If {
            condition,
            then,
            otherwise,
        } = amount
        else {
            return self.amount(amount);
        };
        let (then, otherwise) = (self.amount(*then), self.amount(*otherwise));
        let condition = self.condition(*condition);
        format!("{then} if {condition}, or {otherwise} otherwise")
    }

    /// The terms of a product as Oracle text lists them: "{W}{U}", "{C} and one mana of any
    /// color".
    fn product_text(&mut self, terms: impl Iterator<Item = Term>) -> String {
        let mut parts: Vec<String> = Vec::new();
        for term in terms {
            let text = self.term(term);
            // Fixed symbols run together, as "{W}{U}" does.
            match parts.last_mut() {
                Some(last)
                    if last.ends_with('}') && text.starts_with('{') && !text.contains(' ') =>
                {
                    last.push_str(&text);
                }
                _ => parts.push(text),
            }
        }
        parts.join(" and ")
    }

    /// One term of a mana ability's product ([`Term`]).
    fn term(&mut self, term: Term) -> String {
        let bits = match term.kinds {
            crate::mana::Kinds::Fixed(bits) => bits,
            crate::mana::Kinds::CouldProduce(filter) => {
                let kind = super::filters::Kind::Permanent;
                let what = self.noun(*filter, kind).indefinite(kind);
                let count = if let Amount::Fixed(n) = term.amount {
                    number(n)
                } else {
                    self.amount(term.amount)
                };
                return format!("{count} mana of any type that {what} could produce");
            }
            crate::mana::Kinds::ColorsOfExiledWithThis => {
                let count = if let Amount::Fixed(n) = term.amount {
                    number(n)
                } else {
                    self.amount(term.amount)
                };
                return format!("{count} mana of any of the exiled card's colors");
            }
            crate::mana::Kinds::CommanderIdentity => {
                let count = if let Amount::Fixed(n) = term.amount {
                    number(n)
                } else {
                    self.amount(term.amount)
                };
                return format!("{count} mana of any color in your commander's color identity");
            }
        };
        let kinds: Vec<ManaColor> = ManaColor::ALL
            .into_iter()
            .filter(|&color| bits & (1 << color.index()) != 0)
            .collect();
        match (term.amount, kinds.as_slice()) {
            (Amount::Fixed(n), [kind]) => symbol(*kind).repeat(usize::from(n)),
            (Amount::Fixed(n), _) if term.uniform => mana_set(crate::ManaSet {
                colors: bits,
                amount: n,
            }),
            // Each unit of its own kind: every choice, as "{W}{W}, {W}{U}, or {U}{U}" lists.
            (Amount::Fixed(n), _) => {
                let each: Vec<String> = choices(&kinds, usize::from(n))
                    .iter()
                    .map(|choice| choice.iter().map(|&k| symbol(k)).collect::<String>())
                    .collect();
                super::words::list(&each, "or")
            }
            (Amount::Count(objects), [kind]) => {
                format!(
                    "{} for each {}",
                    symbol(*kind),
                    self.one_of_counted(*objects)
                )
            }
            (other, _) => format!(
                "an amount of {} equal to {}",
                kinds
                    .iter()
                    .map(|&k| symbol(k))
                    .collect::<Vec<_>>()
                    .join(" or "),
                self.amount(other)
            ),
        }
    }

    /// "Untap up to two lands".
    pub(super) fn untap_up_to(
        &mut self,
        player: Players,
        count: Amount,
        permanents: Objects,
    ) -> Vec<String> {
        vec![self.clause(player, ("untap", "untaps"), |c| {
            let many = match count {
                Amount::Fixed(n) => number(n),
                other @ (Amount::X
                | Amount::ThatMany
                | Amount::Carried
                | Amount::ThoseOf(_)
                | Amount::Count(_)
                | Amount::Times(..)
                | Amount::DividedBy { .. }
                | Amount::Half { .. }
                | Amount::Plus(..)
                | Amount::CardTypesAmong(_)
                | Amount::DifferentPowers(_)
                | Amount::Party(_)
                | Amount::Power(_)
                | Amount::Toughness(_)
                | Amount::Devoured(_)
                | Amount::ManaValue(_)
                | Amount::Counters(..)
                | Amount::PlayerCounters(..)
                | Amount::Life(_)
                | Amount::Most(..)
                | Amount::Fewest(..)
                | Amount::PlayersWho(..)
                | Amount::Devotion { .. }
                | Amount::If { .. }
                | Amount::SpellsCast(_)
                | Amount::SpellsCastThisGame(_)
                | Amount::Speed(_)
                | Amount::CardsDrawn(_)
                | Amount::SpellsCastBefore
                | Amount::TimesReplicated
                | Amount::TimesKicked
                | Amount::ColorsSpent
                | Amount::ManaSpent(_)) => c.amount(other),
            };
            format!("up to {many} {}", c.counted_objects(permanents))
        })]
    }

    /// "Two 2/1 white Insect creature tokens with flying", "a Treasure token"
    /// ([CR 111.10](https://yawgatog.com/resources/magic-rules/#R11110)): a predefined token
    /// is named by its subtype alone.
    pub(super) fn tokens(&mut self, token: &'static CardDef, count: Amount) -> String {
        self.tokens_with_adjectives(token, count, "")
    }

    pub(super) fn tokens_with_adjectives(
        &mut self,
        token: &'static CardDef,
        count: Amount,
        adjectives: &str,
    ) -> String {
        self.sized_tokens(token, count, adjectives, None)
    }

    /// "Create an X/X blue Shark creature token with flying", with ", where X is [size]" when
    /// the size is another amount ([`crate::Effect::CreateSizedTokens`]).
    pub(super) fn create_sized_tokens(&mut self, sized: &crate::SizedTokens) -> String {
        self.clause(sized.player, ("create", "creates"), |c| {
            let tokens = c.sized_tokens(sized.token, sized.count, "", Some("X/X"));
            // "X" is said "ex": "an X/X".
            let tokens = match tokens.strip_prefix("a X/X") {
                Some(rest) => format!("an X/X{rest}"),
                None => tokens,
            };
            if sized.size == Amount::X {
                tokens
            } else if sized.size == Amount::ManaValue(crate::Objects::TriggeredOn) {
                // After the token, "its" would be the token's: "that spell's mana value".
                format!("{tokens}, where X is {}'s mana value", c.triggered_on())
            } else {
                format!("{tokens}, where X is {}", c.amount(sized.size))
            }
        })
    }

    /// [`Ctx::tokens_with_adjectives`], with the power and toughness `size` says in place of
    /// the face's when it has one.
    fn sized_tokens(
        &mut self,
        token: &'static CardDef,
        count: Amount,
        adjectives: &str,
        size: Option<&str>,
    ) -> String {
        let Some(face) = token.faces.first() else {
            return self.count_of(count, "token", "tokens");
        };
        // CR 612.4: "A token’s subtypes and rules text are defined by the spell or ability
        // that created the token."
        let subtypes: Vec<&str> = face
            .subtypes
            .read(&self.words)
            .iter()
            .map(crate::Subtype::name)
            .collect();
        let subtypes = subtypes.join(" ");
        // Changeling supplies every creature type to the face. For a token named from its
        // type line (CR 111.4), its name preserves the subtypes the creating effect actually says.
        // A token named for exactly its subtypes keeps the order its name gives them, which
        // is the order of its type line ("Scorpion Dragon"), not the order Vellum stores them.
        let in_name_order = |printed: &str| {
            let mut named: Vec<&str> = printed.split(' ').collect();
            let mut stored: Vec<&str> = subtypes.split(' ').collect();
            named.sort_unstable();
            stored.sort_unstable();
            named == stored
        };
        let subtypes = if let Some(printed) = token.name.strip_suffix(" Token")
            && (face.keywords.contains(Keywords::CHANGELING) || in_name_order(printed))
        {
            printed
        } else {
            &subtypes
        };
        let (one, many) = if let (Some(power), Some(toughness)) = (face.power, face.toughness) {
            let colors = super::words::colors(face.defined_colors());
            let colors = if colors.is_empty() {
                "colorless".to_owned()
            } else {
                super::words::list(&colors, "and")
            };
            let types = super::words::types(face.types.minus(Types::KINDRED)).join(" ");
            // CR 111.3: "The spell or ability that creates a token may define the values of
            // any number of characteristics for the token."
            let mut keywords = super::words::keywords(face.keywords);
            if face
                .keywords
                .contains(Keywords::TRAMPLE.union(Keywords::HASTE))
            {
                // Token creation text puts trample before haste when it grants both.
                let trample = keywords.iter().position(|word| word == "trample");
                let haste = keywords.iter().position(|word| word == "haste");
                if let (Some(trample), Some(haste)) = (trample, haste) {
                    keywords.swap(trample, haste);
                }
            }
            // An ability of a token is the token's own, so its quoted text names the
            // token ("Sacrifice this token: Add {C}."), not the spell that creates it.
            let spell_this = std::mem::replace(&mut self.this, "this token".to_owned());
            // The size is said as its power and toughness ("an X/X"), not quoted.
            keywords.extend(
                (face.abilities.iter())
                    .filter(|ability| !ability.is_sized_by_x())
                    .map(|ability| self.quoted(ability)),
            );
            self.this = spell_this;
            let with = if keywords.is_empty() {
                String::new()
            } else {
                format!(" with {}", super::words::list(&keywords, "and"))
            };
            let mut supertypes = super::words::supertypes(face.supertypes).join(" ");
            if !supertypes.is_empty() {
                supertypes.push(' ');
            }
            let size = size.map_or_else(|| format!("{power}/{toughness}"), str::to_owned);
            let named = format!("{adjectives}{supertypes}{size} {colors} {subtypes} {types}");
            // A token the effect names, as "create Marit Lage, a legendary 20/20 black Avatar
            // creature token" does. One the effect doesn't name is named by its subtypes and
            // the word "Token" (CR 111.4), which the text doesn't say.
            if token.name != format!("{subtypes} Token") && count == Amount::Fixed(1) {
                return format!(
                    "{}, {}",
                    token.name,
                    with_article(&format!("{named} token{with}"))
                );
            }
            (
                format!("{named} token{with}"),
                format!("{named} tokens{with}"),
            )
        } else {
            (
                format!("{adjectives}{subtypes} token"),
                format!("{adjectives}{subtypes} tokens"),
            )
        };
        self.count_of(count, &one, &many)
    }
}

/// Every way to choose `n` of `kinds` with repeats, each in the order of `kinds` and the
/// choices in that order too: {W}{W}, {W}{U}, {U}{U}.
fn choices(kinds: &[ManaColor], n: usize) -> Vec<Vec<ManaColor>> {
    if n == 0 {
        return vec![Vec::new()];
    }
    let mut out = Vec::new();
    for (i, &kind) in kinds.iter().enumerate() {
        for mut rest in choices(&kinds[i..], n - 1) {
            rest.insert(0, kind);
            out.push(rest);
        }
    }
    out
}

/// The one condition of a product whose terms' amounts are each fixed or one of two fixed
/// amounts under it ([`Amount::If`]); `None` for any other product.
fn instead_condition(terms: &[Term]) -> Option<crate::Condition> {
    let mut found = None;
    for term in terms {
        match term.amount {
            Amount::If {
                condition,
                then: Amount::Fixed(_),
                otherwise: Amount::Fixed(_),
            } => match found {
                None => found = Some(*condition),
                Some(seen) if seen == *condition => {}
                Some(_) => return None,
            },
            Amount::Fixed(_) => {}
            Amount::X
            | Amount::ThatMany
            | Amount::Carried
            | Amount::ThoseOf(_)
            | Amount::Count(_)
            | Amount::Times(..)
            | Amount::Plus(..)
            | Amount::DividedBy { .. }
            | Amount::Half { .. }
            | Amount::CardTypesAmong(_)
            | Amount::DifferentPowers(_)
            | Amount::Party(_)
            | Amount::Power(_)
            | Amount::Toughness(_)
            | Amount::Devoured(_)
            | Amount::ManaValue(_)
            | Amount::Counters(..)
            | Amount::Life(_)
            | Amount::Most(..)
            | Amount::Fewest(..)
            | Amount::SpellsCast(_)
            | Amount::SpellsCastThisGame(_)
            | Amount::Speed(_)
            | Amount::CardsDrawn(_)
            | Amount::SpellsCastBefore
            | Amount::TimesReplicated
            | Amount::TimesKicked
            | Amount::ColorsSpent
            | Amount::ManaSpent(_)
            | Amount::PlayerCounters(..)
            | Amount::PlayersWho(..)
            | Amount::Devotion { .. }
            | Amount::If { .. } => return None,
        }
    }
    found
}

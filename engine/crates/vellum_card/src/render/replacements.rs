//! The template of a replacement effect's clauses ([`Replacement`]), such as "this land
//! enters tapped".

use super::Ctx;
use super::filters::{Kind, zone_name};
use super::words::{number, ordinal, with_article};
use crate::ability::Ability;
use crate::continuous::{ChosenKind, Draws, Replaced, Replacement, Rewrite};
use crate::counter::CounterKind;
use crate::effect::{Amount, Players};
use crate::filter::Filter;
use crate::ids::Zone;

impl Ctx {
    /// What "enters tapped unless you control" asks for. Oracle text says "other" of a count
    /// of two or more and "a" of one: "three or more other Islands", "an Island".
    fn controlled(&mut self, n: u8, filter: Filter) -> String {
        let kind = Kind::Permanent;
        let noun = self.noun(filter, kind);
        if n == 1 {
            with_article(&noun.singular(kind))
        } else {
            format!("{} or more other {}", number(n), noun.plural(kind))
        }
    }

    /// A replacement effect's clauses, such as "this land enters tapped" or "if you would
    /// draw a card while your library has no cards in it, you win the game instead"
    /// ([CR 614.1](https://yawgatog.com/resources/magic-rules/#R6141)).
    pub(super) fn replacement(&mut self, ability: &Ability) -> Vec<String> {
        let this = self.this.clone();
        let &Replacement { replaces, rewrite } =
            ability.replacement().unwrap_or(&Replacement::NONE);
        let mut clauses = match (replaces, rewrite) {
            (_, Rewrite::EntersTapped) => vec![format!("{this} enters tapped")],
            (_, Rewrite::EntersPrepared) => vec![format!("{this} enters prepared")],
            (_, Rewrite::Sunburst) => vec![self.sunburst_clause(&this)],
            (_, Rewrite::Devour { per, filter }) => self.devour_clauses(&this, per, filter),
            (_, Rewrite::EntersTappedUnlessFewLands(n)) => vec![format!(
                "{this} enters tapped unless you control {} or fewer other lands",
                number(n)
            )],
            (_, Rewrite::EntersTappedUnlessYouControl(n, filter)) => {
                vec![format!(
                    "{this} enters tapped unless you control {}",
                    self.controlled(n, *filter)
                )]
            }
            (_, Rewrite::EntersWithCounters(kind, n)) => {
                vec![self.enters_with_counters(&this, kind, *n)]
            }
            (_, Rewrite::EntersTappedUnlessPayLife(n)) => vec![
                format!("as {this} enters, you may pay {n} life"),
                "if you don't, it enters tapped".to_owned(),
            ],
            (_, Rewrite::Choose(kind, None)) => {
                vec![format!("as {this} enters, choose {}", chosen_kind(kind))]
            }
            // "As this creature enters, choose a nonland card name", as Meddling Mage says.
            (_, Rewrite::Choose(_, Some(among))) => {
                let kind = Kind::Card(None);
                let what = self.noun(*among, kind).indefinite(kind);
                vec![format!("as {this} enters, choose {what} name")]
            }
            (_, Rewrite::EntersUnless { cost, may }) => self.enters_unless(&this, cost, may),
            (_, Rewrite::EnterAsCopy { of, except }) => vec![self.enter_as_copy(*of, except)],
            (Replaced::PutInto(&objects, zone), Rewrite::ToZone(instead)) => {
                vec![self.replaced_put_into(objects, zone, instead, None)]
            }
            (Replaced::PutInto(&objects, zone), Rewrite::ToZoneWithCounter(instead, kind)) => {
                vec![self.replaced_put_into(objects, zone, instead, Some(kind))]
            }
            (Replaced::ThisPutInto(zone), Rewrite::RevealAndShuffleIntoLibrary) => {
                vec![shuffled_instead(&this, zone)]
            }
            (Replaced::Enters { objects, not_cast }, Rewrite::ToZone(instead)) => {
                vec![self.replaced_enter(*objects, not_cast, instead)]
            }
            (Replaced::Draw(players, draws), Rewrite::Instead) => {
                return self.replaced_draw(ability, players, draws);
            }
            (Replaced::DrawOfAny(players), Rewrite::Plus(n)) => {
                return vec![self.replaced_draw_count(ability, players, n)];
            }
            (Replaced::BeginTurn, Rewrite::MaySkipTurnToUntap) => vec![format!(
                "if you would begin your turn while {this} is tapped, you may skip that turn instead. If you do, untap {this}"
            )],
            (Replaced::Damage, Rewrite::Multiply(n)) => vec![super::prevention::multiplied(n)],
            (Replaced::DamageTo(players), Rewrite::PreventAll) => {
                vec![self.prevented_to(players)]
            }
            (
                Replaced::Tokens { .. } | Replaced::Counters { .. },
                Rewrite::Multiply(_) | Rewrite::Plus(_),
            ) => vec![self.replaced_number(replaces, Count::of(rewrite))],
            (
                Replaced::None
                | Replaced::ThisEnters
                | Replaced::Draw(..)
                | Replaced::DrawOfAny(_)
                | Replaced::PutInto(..)
                | Replaced::Enters { .. }
                | Replaced::Discarded
                | Replaced::ThisPutInto(_)
                | Replaced::BeginTurn
                | Replaced::Damage
                | Replaced::DamageTo(_)
                | Replaced::Tokens { .. }
                | Replaced::Counters { .. },
                Rewrite::None
                | Rewrite::ToZone(_)
                | Rewrite::ToZoneWithCounter(..)
                | Rewrite::MaySkipTurnToUntap
                | Rewrite::Instead
                | Rewrite::Dredge(_)
                | Rewrite::Multiply(_)
                | Rewrite::Plus(_)
                | Rewrite::Madness
                | Rewrite::PreventAll
                | Rewrite::RevealAndShuffleIntoLibrary,
            ) => self.body(ability.body()),
        };
        if let Some(&condition) = ability.condition() {
            let condition = self.condition(condition);
            if let Some(first) = clauses.first_mut() {
                *first = format!("if {condition}, {first}");
            }
        }
        clauses
    }

    /// "If this land would enter, you may sacrifice an untapped Island instead. If you do, put
    /// this land onto the battlefield. If you don't, put it into its owner's graveyard."
    fn enters_unless(
        &mut self,
        this: &str,
        cost: &crate::cost::CostPart,
        may: bool,
    ) -> Vec<String> {
        let may = if may { "you may " } else { "" };
        let cost = self.cost_part(*cost).unwrap_or_default();
        vec![
            format!("if {this} would enter, {may}{cost} instead"),
            format!("if you do, put {this} onto the battlefield"),
            "if you don't, put it into its owner's graveyard".to_owned(),
        ]
    }

    fn replaced_enter(&mut self, objects: Filter, not_cast: bool, instead: Zone) -> String {
        let kind = Kind::Permanent;
        let what = with_article(&self.noun(objects, kind).singular(kind));
        let cast = if not_cast { " and it wasn't cast" } else { "" };
        let instead = replacement_destination(instead);
        format!("if {what} would enter{cast}, {instead}")
    }

    /// "If [objects] would be put into [zone] from anywhere, [instead]."
    fn replaced_put_into(
        &mut self,
        objects: Filter,
        zone: Zone,
        instead: Zone,
        counter: Option<CounterKind>,
    ) -> String {
        // A card (not a token) owned by an opponent is put into "an opponent's graveyard", as the Leylines say.
        let opponents_graveyard = zone == Zone::Graveyard
            && matches!(
                objects,
                Filter::Owned(&Players::EachOpponent)
                    | Filter::All(
                        &[
                            Filter::Owned(&Players::EachOpponent),
                            Filter::Not(&Filter::Token)
                        ] | &[
                            Filter::Not(&Filter::Token),
                            Filter::Owned(&Players::EachOpponent)
                        ]
                    )
            );
        // "If a permanent would be put into a graveyard, exile it instead": the filter is the
        // battlefield, so the move is from there and Oracle text does not say "from anywhere"
        // (Samurai of the Pale Curtain).
        let from_battlefield = objects == Filter::InZone(Zone::Battlefield);
        let what = if from_battlefield {
            "a permanent".to_owned()
        } else if objects == Filter::Any {
            "a card or token".to_owned()
        } else if opponents_graveyard {
            "a card".to_owned()
        } else {
            let kind = Kind::Card(None);
            with_article(&self.noun(objects, kind).singular(kind))
        };
        let place = match zone {
            Zone::Graveyard if opponents_graveyard => "an opponent's graveyard".to_owned(),
            Zone::Exile => "exile".to_owned(),
            zone @ (Zone::Library
            | Zone::Hand
            | Zone::Battlefield
            | Zone::Graveyard
            | Zone::Stack
            | Zone::Nowhere
            | Zone::Merged
            | Zone::Command) => with_article(zone_name(zone)),
        };
        let instead = match (instead, counter) {
            (Zone::Exile, Some(kind)) => {
                let counter = with_article(&format!("{} counter", kind.name()));
                format!("instead exile it with {counter} on it")
            }
            (zone, _) => replacement_destination(zone),
        };
        let from = if from_battlefield {
            ""
        } else {
            " from anywhere"
        };
        format!("if {what} would be put into {place}{from}, {instead}")
    }

    /// "If [player] would draw one or more cards, they draw that many cards plus N instead."
    fn replaced_draw_count(&mut self, ability: &Ability, players: Players, n: u8) -> String {
        let who = self.would_draw(players);
        let draws = if players == Players::You {
            "you draw"
        } else {
            "they draw"
        };
        let n = number(n);
        let condition = ability
            .condition()
            .map(|&c| format!("as long as {}, ", self.condition(c)))
            .unwrap_or_default();
        format!(
            "{condition}if {who} would draw one or more cards, {draws} that many cards plus {n} instead"
        )
    }

    /// "If [player] would draw a card", including any restriction on which draws it replaces.
    fn replaced_draw(&mut self, ability: &Ability, players: Players, draws: Draws) -> Vec<String> {
        let card = match draws {
            Draws::Each => "a card".to_owned(),
            Draws::ExceptFirstInDrawStep => {
                "a card except the first one they draw in each of their draw steps".to_owned()
            }
            Draws::Nth(n) => {
                let their = if players == Players::You {
                    "your"
                } else {
                    "their"
                };
                format!("{their} {} card each turn", ordinal(n))
            }
        };
        let condition = ability
            .condition()
            .map(|&c| format!(" while {}", self.condition(c)))
            .unwrap_or_default();
        let who = self.would_draw(players);
        let mut instead = self.body(ability.body());
        if let Some(first) = instead.first_mut() {
            let you = if first.starts_with("you ") || first.starts_with("that player ") {
                ""
            } else {
                "you "
            };
            *first = format!("if {who} would draw {card}{condition}, {you}{first} instead");
        }
        instead
    }

    /// The player who would draw, named in the singular.
    fn would_draw(&mut self, players: Players) -> String {
        match players {
            Players::EachPlayer => "a player".to_owned(),
            Players::EachOpponent => "an opponent".to_owned(),
            players @ (Players::You
            | Players::Target(_)
            | Players::ControllerOf(_)
            | Players::OwnerOf(_)
            | Players::Enchanted
            | Players::DefendingPlayer
            | Players::GiftRecipient
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::EachOther(_)) => self.player(players),
        }
    }

    /// A replacement of how many tokens are created or counters are put.
    fn replaced_number(&mut self, replaces: Replaced, count: Count) -> String {
        match replaces {
            Replaced::Tokens { players } => self.replaced_tokens(players, count),
            Replaced::Counters {
                objects,
                kind,
                only_effects,
            } => self.replaced_counters(objects, kind, only_effects, count),
            Replaced::None
            | Replaced::ThisEnters
            | Replaced::Draw(..)
            | Replaced::DrawOfAny(_)
            | Replaced::PutInto(..)
            | Replaced::Enters { .. }
            | Replaced::Discarded
            | Replaced::ThisPutInto(_)
            | Replaced::BeginTurn
            | Replaced::Damage
            | Replaced::DamageTo(_) => String::new(),
        }
    }

    /// "If an effect would create one or more tokens under [players'] control, it creates
    /// [count] instead."
    fn replaced_tokens(&mut self, players: Players, count: Count) -> String {
        let under = match players {
            Players::You => "your".to_owned(),
            Players::EachOpponent => "an opponent's".to_owned(),
            Players::EachPlayer => "a player's".to_owned(),
            players @ (Players::Target(_)
            | Players::ControllerOf(_)
            | Players::OwnerOf(_)
            | Players::Enchanted
            | Players::DefendingPlayer
            | Players::GiftRecipient
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::EachOther(_)) => format!("{}'s", self.player(players)),
        };
        let many = match count {
            Count::Multiply(2) => "twice that many of those tokens".to_owned(),
            Count::Multiply(n) => format!("{} times that many of those tokens", number(n)),
            Count::Plus(1) => "those tokens plus an additional token".to_owned(),
            Count::Plus(n) => format!("that many tokens plus {}", number(n)),
        };
        format!(
            "if an effect would create one or more tokens under {under} control, it creates {many} \
             instead"
        )
    }

    /// "If an effect would put one or more counters on a permanent you control, it puts twice
    /// that many of those counters on that permanent instead", or without `only_effects`, "If
    /// one or more +1/+1 counters would be put on a creature you control, that many plus one
    /// +1/+1 counters are put on it instead".
    fn replaced_counters(
        &mut self,
        objects: &Filter,
        kind: Option<CounterKind>,
        only_effects: bool,
        count: Count,
    ) -> String {
        let noun = self.noun(*objects, Kind::Permanent);
        let on = noun.indefinite(Kind::Permanent);
        let counters = match kind {
            Some(kind) => format!("{} counters", kind.name()),
            None => "counters".to_owned(),
        };
        let many = match count {
            Count::Multiply(2) => "twice that many".to_owned(),
            Count::Multiply(n) => format!("{} times that many", number(n)),
            Count::Plus(n) => format!("that many plus {}", number(n)),
        };
        if only_effects {
            let that = noun.that_permanent();
            format!(
                "if an effect would put one or more {counters} on {on}, it puts {many} of those \
                 counters on {that} instead"
            )
        } else {
            let rest = match kind {
                Some(_) => counters.clone(),
                None => "of those counters".to_owned(),
            };
            format!(
                "if one or more {counters} would be put on {on}, {many} {rest} are put on it \
                 instead"
            )
        }
    }

    /// "This creature enters with N +1/+1 counters on it", or "with a +1/+1 counter on it for
    /// each instant and sorcery card exiled with it", where the count follows "on it".
    /// "This creature enters tapped with a stun counter on it": an "enters tapped" replacement
    /// and, in the same paragraph after it, an "enters with counters" one
    /// ([`crate::phrases::enters_tapped_with_counters`]).
    pub(super) fn enters_tapped_with_counters(
        &mut self,
        before: &Ability,
        ability: &Ability,
    ) -> Option<String> {
        let (
            Some(Replacement {
                rewrite: Rewrite::EntersTapped,
                ..
            }),
            Some(Replacement {
                rewrite: Rewrite::EntersWithCounters(kind, n),
                ..
            }),
        ) = (before.replacement(), ability.replacement())
        else {
            return None;
        };
        let this = self.this.clone();
        let text = self.enters_with_counters(&this, *kind, **n);
        let text = text.replacen(" enters with ", " enters tapped with ", 1);
        Some(super::abilities::sentences(&[text]))
    }

    fn enters_with_counters(&mut self, this: &str, kind: CounterKind, n: Amount) -> String {
        let singular = format!("{} counter", kind.name());
        if let Amount::Count(objects) = n {
            let each = self.one_of_counted(*objects);
            return format!(
                "{this} enters with {} on it for each {each}",
                with_article(&singular)
            );
        }
        if let Amount::TimesKicked = n {
            return format!(
                "{this} enters with {} on it for each time it was kicked",
                with_article(&singular)
            );
        }
        let counters = self.count_of(n, &singular, &format!("{singular}s"));
        format!("{this} enters with {counters} on it")
    }
}

/// How a replacement of a number of tokens or counters rewrites it.
#[derive(Clone, Copy)]
enum Count {
    Multiply(u8),
    Plus(u8),
}

impl Count {
    /// The count `rewrite` makes: a `Plus` for every rewrite but `Multiply`, which the callers
    /// pass only with `Multiply` or `Plus`.
    fn of(rewrite: Rewrite) -> Count {
        match rewrite {
            Rewrite::Multiply(n) => Count::Multiply(n),
            Rewrite::Plus(n) => Count::Plus(n),
            Rewrite::None
            | Rewrite::ToZone(_)
            | Rewrite::ToZoneWithCounter(..)
            | Rewrite::EntersTapped
            | Rewrite::EntersPrepared
            | Rewrite::Sunburst
            | Rewrite::EntersTappedUnlessFewLands(_)
            | Rewrite::EntersTappedUnlessYouControl(..)
            | Rewrite::EntersTappedUnlessPayLife(_)
            | Rewrite::EntersWithCounters(..)
            | Rewrite::MaySkipTurnToUntap
            | Rewrite::Instead
            | Rewrite::Dredge(_)
            | Rewrite::Choose(..)
            | Rewrite::Madness
            | Rewrite::PreventAll
            | Rewrite::EntersUnless { .. }
            | Rewrite::Devour { .. }
            | Rewrite::EnterAsCopy { .. }
            | Rewrite::RevealAndShuffleIntoLibrary => Count::Plus(0),
        }
    }
}

/// What a replacement does when it changes where an object goes.
fn replacement_destination(zone: Zone) -> String {
    match zone {
        Zone::Exile => "exile it instead".to_owned(),
        zone @ (Zone::Library
        | Zone::Hand
        | Zone::Battlefield
        | Zone::Graveyard
        | Zone::Stack
        | Zone::Nowhere
        | Zone::Merged
        | Zone::Command) => {
            format!("put it into its owner's {} instead", zone_name(zone))
        }
    }
}

/// What a player chooses a value of `kind` as: "a color", "a card name".
pub(super) const fn chosen_kind(kind: ChosenKind) -> &'static str {
    match kind {
        ChosenKind::Color => "a color",
        ChosenKind::CreatureType => "a creature type",
        ChosenKind::CardName => "a card name",
        ChosenKind::Word => "a color word or a basic land type",
    }
}

/// "If Darksteel Colossus would be put into a graveyard from anywhere, reveal Darksteel
/// Colossus and shuffle it into its owner's library instead."
fn shuffled_instead(this: &str, zone: Zone) -> String {
    let place = match zone {
        Zone::Exile => "exile".to_owned(),
        Zone::Library
        | Zone::Hand
        | Zone::Battlefield
        | Zone::Graveyard
        | Zone::Stack
        | Zone::Nowhere
        | Zone::Merged
        | Zone::Command => with_article(zone_name(zone)),
    };
    format!(
        "if {this} would be put into {place} from anywhere, reveal {this} and shuffle it into its owner's library instead"
    )
}

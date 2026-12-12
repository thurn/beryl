//! Templates for instructions that move objects between zones by naming where they go: into
//! a library, onto the battlefield, and whose zone that is (CR 400.3).

use super::Ctx;
use super::filters::Kind;
use super::moves::dig_rest_place;
use super::references::mentions_owner;
use super::words::{counted, number, ordinal, plural, with_article, zone_name};
use crate::effect::{
    Amount, Effect, ExileMatch, LibraryPosition, LibraryRest, Objects, Players, PutOnto, Taken,
};
use crate::filter::Filter;
use crate::ids::{Zone, ZoneSet};

impl Ctx {
    /// A default draw followed by the alternative the city's blessing enables.
    pub(super) fn draw_instead_if_blessed(
        &mut self,
        condition: crate::Condition,
        then: &Effect,
        otherwise: Option<&Effect>,
    ) -> Option<Vec<String>> {
        let otherwise = otherwise?;
        if !matches!(
            condition,
            crate::Condition::Holds(_, crate::PlayerDesignation::CitysBlessing)
        ) || !matches!(then, Effect::Draw { .. })
            || !matches!(otherwise, Effect::Draw { .. })
        {
            return None;
        }
        let condition = self.condition(condition);
        let mut clauses = self.effect(otherwise);
        let draw = self.effect(then).join(". ");
        clauses.push(format!("if {condition}, {draw} instead"));
        Some(clauses)
    }

    /// Every object in `zone` that passes `filter`: "all creatures", "all artifacts and
    /// enchantments", "all creature cards in all graveyards". Oracle text says "each" of
    /// permanents whose mana value is compared with an amount the effect works out: "each
    /// artifact, creature, and enchantment with mana value less than or equal to the amount of
    /// {E} paid this way".
    pub(super) fn all_objects(&mut self, zone: Zone, filter: Filter) -> String {
        if zone == Zone::Battlefield && filter.reads_amount().is_some() {
            return format!("each {}", self.every_object(zone, filter, false));
        }
        format!("all {}", self.every_object(zone, filter, true))
    }

    pub(super) fn every_object(
        &mut self,
        zone: Zone,
        filter: Filter,
        plural_objects: bool,
    ) -> String {
        let kind = Kind::of_zone(zone);
        let noun = self.noun(filter, kind);
        let place = match (zone, mentions_owner(filter)) {
            (Zone::Battlefield | Zone::Stack, _) | (_, true) => String::new(),
            (zone, false) => format!(" in all {}", plural(zone_name(zone))),
        };
        format!("{}{place}", noun.every(kind, plural_objects))
    }

    /// An instruction that ends the turn or restarts the game with carried cards in exile.
    pub(super) fn end_or_restart(&mut self, effect: &Effect) -> Vec<String> {
        let Effect::RestartGame { filter } = *effect else {
            return vec!["end the turn".to_owned()];
        };
        let kind = Kind::Card(Some(Zone::Exile));
        let cards = self.noun(filter, kind).plural(kind);
        vec![
            format!(
                "restart the game, leaving in exile all {cards} exiled with {}",
                self.this
            ),
            "then put those cards onto the battlefield under your control".to_owned(),
        ]
    }

    /// "Look at the top four cards of your library. Put two of them into your hand and the
    /// rest on the bottom of your library in any order." With `top_optional`, the cards put
    /// on top are "up to" `top`: "Put up to one of them on top of your library and the rest
    /// on the bottom of your library in a random order", or, when the rest are exiled, "You
    /// may put one of those cards back on top of your library. Exile the rest."
    pub(super) fn dig(
        &mut self,
        player: Players,
        look: Amount,
        take: Taken,
        top: u8,
        top_optional: bool,
        rest: LibraryRest,
    ) -> Vec<String> {
        if matches!(take, Taken::None) && top == 0 && rest == LibraryRest::Top {
            let looks = self.clause(player, ("look", "looks"), |c| {
                let put = c.verb("put", "puts");
                format!(
                    "at {}, then {put} them back in any order",
                    c.top_cards(player, look)
                )
            });
            return vec![looks];
        }
        let reveals = matches!(take, Taken::OneOfEachType | Taken::MayTakeRevealed(_));
        let looks = if reveals {
            self.clause(player, ("reveal", "reveals"), |c| c.top_cards(player, look))
        } else {
            self.clause(player, ("look", "looks"), |c| {
                format!("at {}", c.top_cards(player, look))
            })
        };
        let takes = match take {
            Taken::None => return self.dig_none(player, looks, (top, top_optional), rest),
            Taken::ExileFaceDown => return self.dig_exile_one(player, looks, rest),
            // One sentence puts every pile.
            Taken::Put(n) => {
                let both = self.dig_puts(player, look, n, (top, top_optional), rest);
                return vec![looks, both];
            }
            Taken::PutIf {
                base,
                condition,
                instead,
            } => {
                let base = self.dig_puts(player, look, base, (top, top_optional), rest);
                let condition = self.condition(*condition);
                let instead = self.dig_placement(
                    player,
                    look,
                    instead,
                    (top, top_optional),
                    rest,
                    ("instead put", "instead puts"),
                );
                return vec![looks, base, format!("if {condition}, {instead}")];
            }
            Taken::OneOfEachType => {
                self.may = true;
                let pick = self.clause(player, ("put", "puts"), |c| {
                    format!(
                        "a card of that type from among the revealed cards into {} hand",
                        c.possessive(player)
                    )
                });
                format!("for each card type, {pick}")
            }
            Taken::MayTakeRevealed(filter) => {
                self.may = true;
                self.clause(player, ("put", "puts"), |c| {
                    let card = c
                        .noun(filter, Kind::Card(None))
                        .indefinite(Kind::Card(None));
                    format!("{card} from among them into {} hand", c.possessive(player))
                })
            }
            Taken::MayReveal(filter) => {
                self.may = true;
                self.clause(player, ("reveal", "reveals"), |c| {
                    let card = c
                        .noun(filter, Kind::Card(None))
                        .indefinite(Kind::Card(None));
                    let put = c.verb("put", "puts");
                    format!(
                        "{card} from among them and {put} it into {} hand",
                        c.possessive(player)
                    )
                })
            }
        };
        let rest_clause = if top == 0 && rest == LibraryRest::Exile {
            self.clause(player, ("exile", "exiles"), |_| "the rest".to_owned())
        } else {
            self.clause(player, ("put", "puts"), |c| {
                let library = c.possessive(player);
                if top > 0 {
                    format!(
                        "{}{} of the rest on top of {library} library and {}",
                        up_to(top_optional),
                        number(top),
                        dig_rest(c, rest, &library)
                    )
                } else {
                    format!("the rest {}", dig_rest_place(rest, &library))
                }
            })
        };
        vec![looks, takes, rest_clause]
    }

    /// The piles of a dig that takes no card into the hand.
    fn dig_none(
        &mut self,
        player: Players,
        looks: String,
        (top, top_optional): (u8, bool),
        rest: LibraryRest,
    ) -> Vec<String> {
        if top > 0 && top_optional && rest == LibraryRest::Exile {
            self.may = true;
            let puts = self.clause(player, ("put", "puts"), |c| {
                format!(
                    "{} of those cards back on top of {} library",
                    number(top),
                    c.possessive(player)
                )
            });
            let exiles = self.clause(player, ("exile", "exiles"), |_| "the rest".to_owned());
            return vec![looks, puts, exiles];
        }
        if top == 0 && rest == LibraryRest::Exile {
            let exiles = self.clause(player, ("exile", "exiles"), |_| "them".to_owned());
            return vec![looks, exiles];
        }
        let puts = self.clause(player, ("put", "puts"), |c| {
            let library = c.possessive(player);
            if top > 0 {
                format!(
                    "{}{} of them on top of {library} library and {}",
                    up_to(top_optional),
                    number(top),
                    dig_rest(c, rest, &library)
                )
            } else {
                format!("them {}", dig_rest_place(rest, &library))
            }
        });
        vec![looks, puts]
    }

    /// The hand, top and rest piles of a dig with a fixed number of hand picks.
    fn dig_puts(
        &mut self,
        player: Players,
        look: Amount,
        n: u8,
        (top, top_optional): (u8, bool),
        rest: LibraryRest,
    ) -> String {
        self.dig_placement(player, look, n, (top, top_optional), rest, ("put", "puts"))
    }

    fn dig_placement(
        &mut self,
        player: Players,
        look: Amount,
        n: u8,
        (top, top_optional): (u8, bool),
        rest: LibraryRest,
        verb: (&str, &str),
    ) -> String {
        self.clause(player, verb, |c| {
            let library = c.possessive(player);
            if top > 0 {
                if let Amount::Fixed(total) = look
                    && !top_optional
                    && matches!(rest, LibraryRest::Bottom(_))
                    && u16::from(n) + u16::from(top) + 1 == u16::from(total)
                {
                    format!(
                        "{} of those cards into {library} hand, {} on top of {library} \
                                 library, and one on the bottom of {library} library",
                        number(n),
                        number(top)
                    )
                } else {
                    format!(
                        "{} of those cards into {library} hand, {}{} on top of {library} \
                                 library, and {}",
                        number(n),
                        up_to(top_optional),
                        number(top),
                        dig_rest(c, rest, &library)
                    )
                }
            } else {
                format!(
                    "{} of them into {library} hand and {}",
                    number(n),
                    dig_rest(c, rest, &library)
                )
            }
        })
    }

    /// "Look at the top card of target player's library. You may put that card on the
    /// bottom of that player's library" (CR 701.29a).
    pub(super) fn fateseal(
        &mut self,
        player: Players,
        library: Players,
        count: Amount,
    ) -> Vec<String> {
        let looks = self.clause(player, ("look", "looks"), |c| {
            format!("at {}", c.top_cards(library, count))
        });
        self.may = true;
        let them = if matches!(count, Amount::Fixed(1)) {
            "that card"
        } else {
            "any number of them"
        };
        let puts = self.clause(player, ("put", "puts"), |c| {
            format!("{them} on the bottom of {} library", c.possessive(library))
        });
        vec![looks, puts]
    }

    /// Exile objects. A combat damage trigger's controller exiles from the damaged player's
    /// library. A group instruction such as "each player exiles" states the actors.
    pub(super) fn exile_clauses(&mut self, objects: Objects) -> Vec<String> {
        let clause = if let Objects::LibraryTop { players, .. } = objects
            && (self.group.is_some() || *players != Players::ThatPlayer)
        {
            self.clause(*players, ("exile", "exiles"), |c| c.objects(objects))
        } else if objects == Objects::TriggeredOnIn(Zone::Stack)
            && self.trigger.is_some_and(|trigger| trigger.event.is_cast())
        {
            "that player exiles it".to_owned()
        } else {
            self.acts(("exile", "exiles"), objects, "")
        };
        self.done_this_way = Some("exiled");
        // Sunfall's "Incubate X, where X is the number of creatures exiled this way."
        if matches!(objects, Objects::All { .. }) {
            let counted = self.counted_objects(objects);
            self.exiled_this_way = Some(format!("the number of {counted} exiled this way"));
        }
        vec![clause]
    }

    /// Exile from the top of a library and describe what happens to the matching card.
    pub(super) fn exile_until_clauses(
        &mut self,
        player: Players,
        matching: ExileMatch,
        when_found: &Effect,
    ) -> Vec<String> {
        let exile = self.clause(player, ("exile", "exiles"), |c| {
            let library = c.possessive(player);
            match matching {
                ExileMatch::ManaValueBelow { filter, below } => {
                    let kind = Kind::Card(None);
                    let matched = with_article(&c.noun(filter, kind).singular(kind));
                    let limit = c.amount(below);
                    format!("cards from the top of {library} library until you exile {matched} whose mana value is less than {limit}")
                }
                ExileMatch::SharesTypeWithTriggeringSpell => {
                    format!("it, then exiles cards from the top of {library} library until they exile a card that shares a card type with it")
                }
            }
        });
        self.plural = false;
        let mut clauses = vec![exile];
        let mut found = self.effect(when_found);
        if matches!(matching, ExileMatch::SharesTypeWithTriggeringSpell)
            && let Some(clause) = found.first_mut()
        {
            *clause = clause.replacen("cast it", "cast that card", 1);
        }
        clauses.extend(found);
        clauses
    }

    /// "Target player reveals cards from the top of their library until they reveal a land
    /// card". What it revealed is "those cards" next.
    pub(super) fn reveal_until(&mut self, player: Players, filter: Filter) -> String {
        self.discarded = None;
        self.those_named = None;
        let clause = self.clause(player, ("reveal", "reveals"), |c| {
            let library = c.possessive(player);
            let kind = Kind::Card(None);
            let matched = with_article(&c.noun(filter, kind).singular(kind));
            // "Until you reveal", "until they reveal": the pronoun takes the plain verb.
            let who = if player == Players::You {
                "you"
            } else {
                "they"
            };
            format!("cards from the top of {library} library until {who} reveal {matched}")
        });
        self.plural = true;
        clause
    }

    /// A sequence that begins by revealing cards and then acts on them, which Oracle text says
    /// in words of its own, followed by the clauses of the instructions after.
    pub(super) fn revealed_then(&mut self, effects: &[Effect]) -> Option<Vec<String>> {
        let (mut clauses, used) = if let Some(clauses) = self.revealed_until_into_graveyard(effects)
        {
            (clauses, 2)
        } else {
            (self.revealed_hand_choose(effects)?, 3)
        };
        clauses.extend(self.sequence(&effects[used..]));
        Some(clauses)
    }

    /// Balustrade Spy and Undercity Informer: "reveals cards from the top of their library
    /// until they reveal a land card, then puts those cards into their graveyard". The cards
    /// stay the revealing player's, so the graveyard is theirs.
    pub(super) fn revealed_until_into_graveyard(
        &mut self,
        effects: &[Effect],
    ) -> Option<Vec<String>> {
        let &[
            Effect::RevealUntil { player, filter },
            Effect::PutIntoGraveyard(Objects::Those),
            ..,
        ] = effects
        else {
            return None;
        };
        let reveal = self.reveal_until(player, filter);
        self.continued = true;
        let put = self.clause(player, ("put", "puts"), |c| {
            format!("those cards into {} graveyard", c.possessive(player))
        });
        Some(vec![format!("{reveal}, then {put}")])
    }

    /// "The top card of your library", "the top four cards of target player's library".
    pub(super) fn top_cards(&mut self, player: Players, count: Amount) -> String {
        let cards = match count {
            Amount::Fixed(1) => "card".to_owned(),
            Amount::Fixed(n) => format!("{} cards", number(n)),
            Amount::X => "X cards".to_owned(),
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
            | Amount::ManaSpent(_)) => format!("{} cards", self.amount(other)),
        };
        let whose = self.possessive(player);
        format!("the top {cards} of {whose} library")
    }

    /// A fixed number of cards goes on top, or any number goes on the bottom.
    pub(super) fn put_from_hand(&mut self, player: Players, count: Option<Amount>) -> Vec<String> {
        vec![self.clause(player, ("put", "puts"), |c| {
            let whose = c.possessive(player);
            if let Some(count) = count {
                let cards = c.count_of(count, "card", "cards");
                format!("{cards} from {whose} hand on top of {whose} library in any order")
            } else {
                format!("any number of cards from {whose} hand on the bottom of {whose} library")
            }
        })]
    }

    /// "Put [objects] into their owners' libraries [position]" (CR 400.3).
    pub(super) fn put_into_library(
        &mut self,
        objects: Objects,
        position: LibraryPosition,
    ) -> Vec<String> {
        if let (
            Objects::InZoneOf {
                zone: Zone::Graveyard,
                players,
                filter: Filter::Any,
            },
            LibraryPosition::BottomRandom,
        ) = (objects, position)
        {
            self.discarded = None;
            self.those_named = None;
            let clause = self.clause(*players, ("put", "puts"), |c| {
                let whose = c.possessive(*players);
                format!(
                    "all the cards from {whose} graveyard on the bottom of {whose} library in a random order"
                )
            });
            self.plural = true;
            return vec![clause];
        }
        let plural = self.is_plural(objects);
        // "Put target instant or sorcery card from your graveyard on top of your library": a
        // card in a graveyard is in its owner's (CR 404.1), so its owner is "you".
        // "For each of those cards [in your hand], ... put the card on top of your library."
        let each_yours =
            objects == Objects::Each && self.each.as_ref().is_some_and(|each| each.yours);
        let library = if self.own_graveyard_target(objects) || each_yours {
            "your library".to_owned()
        } else {
            owners(plural, "library")
        };
        match position {
            LibraryPosition::Top => {
                vec![self.acts(("put", "puts"), objects, &format!(" on top of {library}"))]
            }
            LibraryPosition::TopAnyOrder => vec![self.acts(
                ("put", "puts"),
                objects,
                &format!(" on top of {library} in any order"),
            )],
            // "Put all creatures on the bottom of their owners' libraries": the owners
            // arranging them is the rule (CR 401.4), which the card does not say.
            LibraryPosition::Bottom | LibraryPosition::BottomAnyOrder => vec![self.acts(
                ("put", "puts"),
                objects,
                &format!(" on the bottom of {library}"),
            )],
            LibraryPosition::BottomRandom => vec![self.acts(
                ("put", "puts"),
                objects,
                &format!(" on the bottom of {library} in a random order"),
            )],
            LibraryPosition::FromTop(n) => vec![self.acts(
                ("put", "puts"),
                objects,
                &format!(" into {library} {} from the top", ordinal(n)),
            )],
            LibraryPosition::TopOrBottom => {
                // "Choose up to one target creature spell. Its owner puts it on their choice
                // of the top or bottom of their library": the target is said first.
                let mut clauses = Vec::new();
                let what = self.objects(objects);
                let (whose, it) = if matches!(what.as_str(), "it" | "them") {
                    (if plural { "their owners" } else { "its owner" }, what)
                } else if matches!(objects, Objects::Target(_)) {
                    clauses.push(format!("choose {what}"));
                    ("its owner", "it".to_owned())
                } else {
                    (if plural { "their owners" } else { "its owner" }, what)
                };
                let puts = if plural { "put" } else { "puts" };
                clauses.push(format!(
                    "{whose} {puts} {it} on their choice of the top or bottom of their library"
                ));
                self.plural = plural;
                clauses
            }
        }
    }

    /// "Put a creature card from among them onto the battlefield with three +1/+1 counters on
    /// it": a pick among the members of a set that pass a filter ([`Objects::Matching`]),
    /// then the card picked put onto the battlefield under its owner's control. The set is
    /// "them" when the instruction before revealed or exiled it. `None` for any other pair.
    pub(super) fn chosen_put(
        &mut self,
        previous: Option<&Effect>,
        choose: &Effect,
        next: &Effect,
    ) -> Option<String> {
        let (
            &Effect::Choose {
                player,
                among: Objects::Matching(set, filter),
                optional,
                hidden: false,
                ..
            },
            &Effect::PutOntoBattlefield(&PutOnto {
                objects: Objects::Those,
                under,
                tapped,
                linked: false,
                attacking: None,
                counters,
            }),
        ) = (choose, next)
        else {
            return None;
        };
        // "Put a creature card exiled with this creature onto the battlefield under your
        // control" (Emperor of Bones): the pick is among the cards this object exiled, which
        // the text says as a phrase on the noun, not as "from among".
        let linked_exile = *set == Objects::ExiledWithThis;
        let said = matches!(previous, Some(&(Effect::Reveal(o) | Effect::Exile(o))) if o == *set);
        self.may |= optional;
        let tapped = if tapped { " tapped" } else { "" };
        let counters = counters.map_or_else(String::new, |(kind, n)| {
            let name = kind.name();
            let what = counted(n, &format!("{name} counter"), &format!("{name} counters"));
            format!(" with {what} on it")
        });
        let kind = Kind::of_matching(*set);
        let clause = self.clause(player, ("put", "puts"), |c| {
            let noun = c.noun(filter, kind).indefinite(kind);
            let among = if said {
                "them".to_owned()
            } else if linked_exile {
                format!("exiled with {}", c.this_word())
            } else {
                c.objects(*set)
            };
            let control = match under {
                Some(Players::You) => " under your control",
                _ => "",
            };
            if linked_exile {
                format!("{noun} {among} onto the battlefield{tapped}{control}{counters}")
            } else {
                format!("{noun} from among {among} onto the battlefield{tapped}{control}{counters}")
            }
        });
        self.discarded = None;
        self.those_named = None;
        self.plural = false;
        if linked_exile {
            // One card was put, so Oracle text names it "it" after: "It gains haste.
            // Sacrifice it at the beginning of the next end step."
            self.put_from_hand = Some("it".to_owned());
        }
        Some(clause)
    }

    /// "Each player may put an artifact card from their hand onto the battlefield": each
    /// player's hidden pick of a card of their zone (CR 101.4a), and then the cards picked put
    /// onto the battlefield under their owners' control, said as one instruction. One
    /// player's pick, not inside [`Effect::ForEachPlayer`], says "that opponent may put ...".
    /// `None` for any other pair.
    pub(super) fn hidden_put(&mut self, effect: &Effect, next: &Effect) -> Option<String> {
        let (players, choose) = if let Effect::ForEachPlayer { players, effect } = *effect {
            (Some(players), effect)
        } else {
            (None, effect)
        };
        let (
            &Effect::Choose {
                player,
                among:
                    Objects::InZoneOf {
                        zone,
                        players: whose,
                        filter,
                    },
                hidden: true,
                ..
            },
            &Effect::PutOntoBattlefield(&PutOnto {
                objects: Objects::Those,
                under: None,
                tapped,
                linked: false,
                attacking: None,
                counters: None,
            }),
        ) = (choose, next)
        else {
            return None;
        };
        let saved = match players {
            Some(players) => self.group.replace(players),
            None => self.group,
        };
        self.may = true;
        let tapped = if tapped { " tapped" } else { "" };
        let clause = self.clause(player, ("put", "puts"), |c| {
            let owner = c.possessive(*whose);
            let noun = c
                .noun(filter, Kind::Card(None))
                .indefinite(Kind::Card(None));
            format!(
                "{noun} from {owner} {} onto the battlefield{tapped}",
                zone_name(zone)
            )
        });
        self.group = saved;
        // One player's pick is named again by its kind, as Oracle text says "that creature".
        if players.is_none() {
            self.put_from_hand = Some(self.noun(filter, Kind::Card(None)).that_permanent());
        }
        Some(Self::opponent_wording(player, clause))
    }

    /// "Return enchanted creature card to the battlefield under your control", for a
    /// [`PutOnto`]. A card "returns" to the battlefield from a graveyard or from exile.
    pub(super) fn put_onto(&mut self, onto: &PutOnto) -> String {
        let tapped = match (onto.tapped, onto.attacking.is_some()) {
            (true, true) => " tapped and attacking",
            (true, false) => " tapped",
            (false, true) => " attacking",
            (false, false) => "",
        };
        if onto.objects == Objects::This
            && onto.under.is_none()
            && let Some(ability) = self.ability
        {
            let from = match ability.zones() {
                ZoneSet::GRAVEYARD => Some("your graveyard"),
                zones if zones == ZoneSet::GRAVEYARD.union(ZoneSet::EXILE) => {
                    Some("your graveyard or from exile")
                }
                _ => None,
            };
            if let Some(from) = from {
                return format!("return this card from {from} to the battlefield{tapped}");
            }
            if ability.zones() == ZoneSet::HAND {
                // Ninjutsu puts the destination first (CR 702.49a).
                return if onto.attacking.is_some() {
                    format!("put this card onto the battlefield from your hand{tapped}")
                } else {
                    format!("put this card from your hand onto the battlefield{tapped}")
                };
            }
        }
        let plural = self.is_plural(onto.objects);
        let control = match onto.under {
            None => owners(plural, "control"),
            Some(player) => {
                let who = self.player(player);
                if who == "you" {
                    "your control".to_owned()
                } else {
                    format!("{} control", super::abilities::possessive(&who))
                }
            }
        };
        let mut what = self.moved_card(onto.objects);
        let from_graveyard = matches!(onto.objects, Objects::Target(spec) if
            self.targets.get(spec.index()).is_some_and(|target|
                target.kind == crate::TargetKind::GraveyardCard));
        let (verbs, destination) = if from_graveyard && onto.under.is_some() {
            if what.ends_with(" graveyard") {
                what = what.replacen(" in ", " from ", 1);
            } else {
                what.push_str(" from a graveyard");
            }
            (("put", "puts"), "onto")
        } else {
            (("return", "returns"), "to")
        };
        let counters = onto.counters.map_or_else(String::new, |(kind, n)| {
            let name = kind.name();
            let what = counted(n, &format!("{name} counter"), &format!("{name} counters"));
            format!(
                " with {what} on {}",
                if plural { "each of them" } else { "it" }
            )
        });
        let rest = format!(" {destination} the battlefield{tapped} under {control}{counters}");
        self.discarded = None;
        self.those_named = None;
        let clause = self.clause(Players::You, verbs, |_| format!("{what}{rest}"));
        self.plural = plural;
        clause
    }
}

/// "Its owner's hand", or "their owners' hands" for several (CR 400.3).
pub(super) fn owners(plural: bool, zone: &str) -> String {
    if plural {
        let zones = if zone == "control" {
            "control".to_owned()
        } else {
            super::words::plural(zone)
        };
        format!("their owners' {zones}")
    } else {
        format!("its owner's {zone}")
    }
}

/// "Up to " before the number of cards a dig puts on top, when that number is a most.
const fn up_to(optional: bool) -> &'static str {
    if optional { "up to " } else { "" }
}

/// The cards left over from a dig and where they go, after "and": "the rest on the bottom
/// of your library in a random order", or "exile the rest".
fn dig_rest(c: &Ctx, rest: LibraryRest, library: &str) -> String {
    if rest == LibraryRest::Exile {
        format!("{} the rest", c.verb("exile", "exiles"))
    } else {
        format!("the rest {}", dig_rest_place(rest, library))
    }
}

impl Ctx {
    /// Whether `objects` is a target that must be a card in its chooser's own graveyard.
    pub(super) fn own_graveyard_target(&self, objects: Objects) -> bool {
        let Objects::Target(spec) = objects else {
            return false;
        };
        let yours = |filter: &Filter| matches!(filter, Filter::Whose(Players::You));
        self.targets.get(spec.index()).is_some_and(|t| {
            t.kind == crate::TargetKind::GraveyardCard
                && t.filter
                    .conjunction()
                    .map_or_else(|| yours(&t.filter), |parts| parts.iter().any(yours))
        })
    }
}

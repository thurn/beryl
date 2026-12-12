//! Templates for instructions that move an object by what happens to it: it is countered,
//! destroyed, returned, put into a graveyard, or found by a search of a library or outside
//! the game. Where it goes is named by `zones.rs`'s words for a zone and its owner.

use super::Ctx;
use super::filters::{Kind, zone_name};
use super::words::{list, with_article};
use super::zones::owners;
use crate::effect::{
    Amount, Effect, Found, LibraryOrder, LibraryRest, Objects, Players, Regeneration,
};
use crate::filter::Filter;
use crate::ids::Zone;

impl Ctx {
    /// A dig that exiles one card face down, as hideaway's trigger does: "Look at the top
    /// four cards of your library. Exile one of them face down and put the rest on the bottom
    /// of your library in a random order."
    pub(super) fn dig_exile_one(
        &mut self,
        player: Players,
        looks: String,
        rest: LibraryRest,
    ) -> Vec<String> {
        let exile = self.clause(player, ("exile", "exiles"), |c| {
            let put = c.verb("put", "puts");
            let library = c.possessive(player);
            let rest = dig_rest_place(rest, &library);
            format!("one of them face down and {put} the rest {rest}")
        });
        vec![looks, exile]
    }

    /// "Counter target spell. If that spell is countered this way, exile it instead of
    /// putting it into its owner's graveyard." (Or "put it on top of its owner's library
    /// instead of into that player's graveyard.")
    pub(super) fn counter_into(&mut self, spells: Objects, zone: Zone) -> Vec<String> {
        let counter = self.acts(("counter", "counters"), spells, "");
        let second = match zone {
            Zone::Exile => {
                "if that spell is countered this way, exile it instead of putting it into its \
                 owner's graveyard"
                    .to_owned()
            }
            Zone::Library => {
                "if that spell is countered this way, put it on top of its owner's library \
                 instead of into that player's graveyard"
                    .to_owned()
            }
            other @ (Zone::Hand
            | Zone::Battlefield
            | Zone::Graveyard
            | Zone::Stack
            | Zone::Nowhere
            | Zone::Merged
            | Zone::Command) => format!(
                "if that spell is countered this way, put it into its owner's {} instead of \
                 putting it into its owner's graveyard",
                zone_name(other)
            ),
        };
        vec![counter, second]
    }

    /// "Destroy target creature", with "It can't be regenerated" when no shield applies.
    pub(super) fn destroy(&mut self, objects: Objects, regeneration: Regeneration) -> Vec<String> {
        let destroy = self.acts(("destroy", "destroys"), objects, "");
        match regeneration {
            Regeneration::Allowed => vec![destroy],
            Regeneration::Forbidden => vec![destroy, self.not_regenerated(objects)],
        }
    }

    /// "It can't be regenerated", or "They can't be regenerated" after several
    /// ([CR 701.19c](https://yawgatog.com/resources/magic-rules/#R70119c)). An overload card's
    /// text serves both of its spells, so it names what was destroyed instead of using a
    /// pronoun that "each" would make wrong: "A creature destroyed this way can't be
    /// regenerated."
    fn not_regenerated(&mut self, objects: Objects) -> String {
        let overloaded = self.face.is_some_and(|face| {
            face.casting
                .iter()
                .any(|option| matches!(option, crate::CastingOption::Overload { .. }))
        });
        if overloaded
            && let Objects::Target(n) = objects
            && let Some(&spec) = self.targets.get(n.index())
        {
            let noun = self.target_noun(spec);
            return format!(
                "{} destroyed this way can't be regenerated",
                with_article(&noun)
            );
        }
        let they = if self.is_plural(objects) {
            "they"
        } else {
            "it"
        };
        format!("{they} can't be regenerated")
    }

    /// A player chooses a permanent they control, then returns it to its owner's hand.
    pub(super) fn chosen_return_to_hand(
        &mut self,
        choose: &Effect,
        bounce: &Effect,
    ) -> Option<String> {
        let Effect::Choose {
            player,
            among,
            optional,
            hidden: false,
            ..
        } = choose
        else {
            return None;
        };
        let (among, other) = if let Objects::Other(inner) = *among {
            (*inner, true)
        } else {
            (*among, false)
        };
        let Objects::InZoneOf {
            zone: Zone::Battlefield,
            players,
            filter,
        } = among
        else {
            return None;
        };
        if *player != *players || !matches!(bounce, Effect::ReturnToHand(Objects::Those)) {
            return None;
        }
        self.discarded = None;
        self.those_named = None;
        self.plural = false;
        self.may |= optional;
        Some(self.clause(*player, ("return", "returns"), |ctx| {
            let kind = Kind::Permanent;
            let noun = ctx.noun(filter, kind);
            let perm = if other {
                format!("another {}", noun.singular(kind))
            } else {
                noun.indefinite(kind)
            };
            let control = if *player == Players::You {
                "you control"
            } else {
                "they control"
            };
            format!("{perm} {control} to its owner's hand")
        }))
    }

    /// Ad Nauseam and Pain Seer: "Reveal the top card of your library and put that card into
    /// your hand." The card is in its owner's library, and the hand it goes to is the
    /// owner's, who is the player who revealed it.
    pub(super) fn revealed_top_into_hand(&mut self, effects: &[Effect]) -> Option<Vec<String>> {
        let &[
            Effect::Reveal(Objects::LibraryTop {
                players: &Players::You,
                count: 1,
            }),
            Effect::ReturnToHand(Objects::Those),
            ..,
        ] = effects
        else {
            return None;
        };
        self.discarded = None;
        self.those_named = None;
        self.plural = false;
        self.revealed_card = true;
        Some(vec![
            "reveal the top card of your library and put that card into your hand".to_owned(),
        ])
    }

    /// "Return target creature to its owner's hand".
    pub(super) fn return_to_hand(&mut self, objects: Objects) -> Vec<String> {
        // "Return target land card from your graveyard to your hand": the cards a target in
        // its controller's own graveyard names are theirs.
        if self.own_graveyard_target(objects) {
            return vec![self.acts(("return", "returns"), objects, " to your hand")];
        }
        // "Return the exiled card to its owner's hand", as Ugin's Labyrinth says of the card its
        // imprint ability exiled.
        if objects == Objects::ExiledWithThis {
            return vec!["return the exiled card to its owner's hand".to_owned()];
        }
        let to = owners(self.is_plural(objects), "hand");
        vec![self.acts(("return", "returns"), objects, &format!(" to {to}"))]
    }

    /// "Return that card to the battlefield", with "transformed" for its back face
    /// and a controller when the text names one.
    pub(super) fn return_to_battlefield(
        &mut self,
        objects: Objects,
        transformed: bool,
        under: Option<Players>,
    ) -> Vec<String> {
        // "Return this card from your graveyard to the battlefield": a card goes to its
        // owner's graveyard (CR 404.1), and a triggered ability of an object with no
        // controller is its owner's (CR 113.8), so "your" names the card's owner, under whose
        // control it returns.
        if objects == Objects::This && self.in_graveyard && !transformed {
            let rest = " from your graveyard to the battlefield";
            return vec![self.acts(("return", "returns"), objects, rest)];
        }
        // "Each player returns to the battlefield all cards they own exiled with it" (Parallax
        // Wave, Parallax Tide): the cards exiled with this permanent that any player owns, each
        // returning under its owner's control.
        if under.is_none()
            && !transformed
            && let Objects::Matching(Objects::ExiledWithThis, Filter::Owned(Players::EachPlayer)) =
                objects
        {
            return vec![
                "each player returns to the battlefield all cards they own exiled with it"
                    .to_owned(),
            ];
        }
        let how = if transformed { " transformed" } else { "" };
        // "Return target creature card from your graveyard to the battlefield": a permanent
        // enters under the control of the player who put it there unless the effect says
        // otherwise (CR 110.2), and a card from your own graveyard is yours.
        let implicit_owner = under.is_none() && self.own_graveyard_target(objects);
        let plural = self.is_plural(objects);
        let clause = self.acts(("return", "returns"), objects, "");
        let control = match under {
            Some(player) => format!("{} control", self.possessive(player)),
            None if implicit_owner => return vec![format!("{clause} to the battlefield{how}")],
            None => owners(plural, "control"),
        };
        vec![format!("{clause} to the battlefield{how} under {control}")]
    }

    /// "Put target card into its owner's graveyard".
    pub(super) fn put_into_graveyard(&mut self, objects: Objects) -> Vec<String> {
        let to = owners(self.is_plural(objects), "graveyard");
        vec![self.acts(("put", "puts"), objects, &format!(" into {to}"))]
    }

    /// "Search your library for a basic land card, reveal it, put it into your hand, then
    /// shuffle" ([CR 701.23](https://yawgatog.com/resources/magic-rules/#R70123)).
    pub(super) fn search(
        &mut self,
        player: Players,
        filter: Filter,
        count: Amount,
        found: Found,
    ) -> Vec<String> {
        let several = !matches!(count, Amount::Fixed(1));
        let optional = self.may;
        vec![self.clause(player, ("search", "searches"), |c| {
            let noun = c.noun(filter, Kind::Card(None));
            let (one, many) = (
                noun.singular(Kind::Card(None)),
                noun.plural(Kind::Card(None)),
            );
            // A search for cards with a quality may find fewer than it names (see CR 701.23b),
            // which Oracle says as "up to" for more than one.
            let cards = if let Amount::Fixed(n) = count
                && n > 1
            {
                format!("up to {}", c.count_of(count, &one, &many))
            } else {
                c.count_of(count, &one, &many)
            };
            let library = c.possessive(player);
            let it = if several { "them" } else { "it" };
            let that = if several { "those cards" } else { "that card" };
            let verb = |base, third| if optional { base } else { c.verb(base, third) };
            let shuffle = verb("shuffle", "shuffles");
            let put = verb("put", "puts");
            let found = match found {
                Found::OnTopAfterShuffle => {
                    return format!(
                        "{library} library for {cards}, then {shuffle} and {put} {that} on top"
                    );
                }
                Found::RevealOnTopAfterShuffle => {
                    let reveal = verb("reveal", "reveals");
                    return format!(
                        "{library} library for {cards}, {reveal} {it}, then {shuffle} and {put} {that} on top"
                    );
                }
                Found::IntoGraveyard => format!("{put} {that} into {library} graveyard"),
                Found::ToHand => format!("{put} {that} into {library} hand"),
                Found::RevealToHand => format!(
                    "{} {it}, {} {it} into {library} hand",
                    verb("reveal", "reveals"),
                    put
                ),
                Found::OntoBattlefield => {
                    format!("{put} {it} onto the battlefield")
                }
                Found::OntoBattlefieldTapped => {
                    format!("{put} {it} onto the battlefield tapped")
                }
                Found::Exile => format!("{} {it}", verb("exile", "exiles")),
                Found::ExileFaceDown => format!("{} {it} face down", verb("exile", "exiles")),
            };
            format!("{library} library for {cards}, {found}, then {shuffle}")
        })]
    }

    /// "Search its owner's graveyard, hand, and library for any number of cards with the same
    /// name as that card and exile them. Then that player shuffles." A search of the
    /// searcher's own zones reads as [`Ctx::search`] does: "exile them, then shuffle".
    pub(super) fn search_zones(
        &mut self,
        searcher: Players,
        owner: Players,
        zones: &[Zone],
        filter: Filter,
        count: Amount,
        found: Found,
    ) -> Vec<String> {
        let several = !matches!(count, Amount::Fixed(1));
        let library = zones.contains(&Zone::Library);
        let own = owner == searcher;
        let search = self.clause(searcher, ("search", "searches"), |c| {
            // The owner is said first, so a target both name is "that card" in the filter.
            let whose = c.possessive(owner);
            let noun = c.noun(filter, Kind::Card(None));
            let (one, many) = (
                noun.singular(Kind::Card(None)),
                noun.plural(Kind::Card(None)),
            );
            let names: Vec<String> = zones.iter().map(|&z| zone_name(z).to_owned()).collect();
            let cards = c.count_of(count, &one, &many);
            let it = if several { "them" } else { "it" };
            let found = match found {
                Found::Exile => format!("{} {it}", c.verb("exile", "exiles")),
                Found::ExileFaceDown => format!("{} {it} face down", c.verb("exile", "exiles")),
                Found::ToHand => format!("{} {it} into {whose} hand", c.verb("put", "puts")),
                Found::RevealToHand => format!(
                    "{} {it}, {} {it} into {whose} hand",
                    c.verb("reveal", "reveals"),
                    c.verb("put", "puts")
                ),
                Found::OntoBattlefield => {
                    format!("{} {it} onto the battlefield", c.verb("put", "puts"))
                }
                Found::OntoBattlefieldTapped => {
                    format!("{} {it} onto the battlefield tapped", c.verb("put", "puts"))
                }
                Found::IntoGraveyard => {
                    format!("{} {it} into {whose} graveyard", c.verb("put", "puts"))
                }
                Found::OnTopAfterShuffle | Found::RevealOnTopAfterShuffle => {
                    let zones = list(&names, "and");
                    let search = format!("{whose} {zones} for {cards}");
                    let search = if found == Found::RevealOnTopAfterShuffle {
                        format!("{search}, {} {it}", c.verb("reveal", "reveals"))
                    } else {
                        search
                    };
                    let put = c.verb("put", "puts");
                    let that = if several { "those cards" } else { "that card" };
                    return if own {
                        let shuffle = c.verb("shuffle", "shuffles");
                        format!("{search}, then {shuffle} and {put} {that} on top")
                    } else {
                        format!(
                            "{search}, then {whose} library is shuffled and {that} placed on top"
                        )
                    };
                }
            };
            let zones = list(&names, "and");
            if own && library {
                let shuffle = c.verb("shuffle", "shuffles");
                format!("{whose} {zones} for {cards}, {found}, then {shuffle}")
            } else {
                format!("{whose} {zones} for {cards} and {found}")
            }
        });
        // "Exile them, then cast those cards": later instructions name what was found.
        self.plural = several;
        let mut clauses = vec![search];
        if library
            && !own
            && !matches!(
                found,
                Found::OnTopAfterShuffle | Found::RevealOnTopAfterShuffle
            )
        {
            // The owner was named in the search, so the shuffle refers back to them.
            clauses.push("then that player shuffles".to_owned());
        }
        clauses
    }

    /// "You may reveal a sorcery card you own from outside the game and put it into your
    /// hand."
    pub(super) fn wish(&mut self, filter: Filter) -> Vec<String> {
        self.may = true;
        vec![self.clause(Players::You, ("reveal", "reveals"), |c| {
            let noun = c.noun(filter, Kind::Card(None)).singular(Kind::Card(None));
            format!(
                "{} you own from outside the game and put it into your hand",
                with_article(&noun)
            )
        })]
    }
}

/// The destination of cards left over from a dig.
pub(super) fn dig_rest_place(rest: LibraryRest, library: &str) -> String {
    match rest {
        LibraryRest::Bottom(LibraryOrder::Any) => {
            format!("on the bottom of {library} library in any order")
        }
        LibraryRest::Bottom(LibraryOrder::Random) => {
            format!("on the bottom of {library} library in a random order")
        }
        LibraryRest::Top => format!("on top of {library} library in any order"),
        LibraryRest::Graveyard => format!("into {library} graveyard"),
        LibraryRest::Exile => "into exile".to_owned(),
    }
}

//! What an effect that has a player choose objects says: "choose a creature you control",
//! "search your library for a card", "choose an artifact and a creature ..., then sacrifice
//! the rest".

use super::super::Ctx;
use super::super::filters::Kind;
use super::super::words::{list, types as type_words, with_article};
use super::own_cards;
use crate::characteristics::Types;
use crate::effect::{Objects, Players};
use crate::filter::Filter;

impl Ctx {
    /// "Each opponent chooses an artifact and a creature from among the nonland permanents
    /// they control, then sacrifices the rest."
    pub(super) fn keep_by_type(
        &mut self,
        players: Players,
        among: Filter,
        categories: &[Types],
    ) -> String {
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
    pub(super) fn choose(
        &mut self,
        player: Players,
        among: Objects,
        optional: bool,
    ) -> Vec<String> {
        self.may |= optional;
        let clause = self.clause(player, ("choose", "chooses"), |c| c.one_of(among));
        self.plural = false;
        vec![clause]
    }

    /// "Search your library and graveyard for five cards" (a pick for a search), or "choose two
    /// cards from among the cards in your hand", which later instructions name as "them".
    pub(super) fn choose_cards(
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
    pub(super) fn choose_at_random(&mut self, among: Objects) -> Vec<String> {
        let clause = self.clause(Players::You, ("choose", "chooses"), |c| {
            format!("{} at random", c.one_of(among))
        });
        self.plural = false;
        vec![clause]
    }
}

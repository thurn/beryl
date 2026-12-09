//! Neighbours of library and outside-the-game search instructions.

use vellum_card::{Effect, Filter};

use super::super::super::Kind;
use super::super::super::operands::amounts;

pub(super) fn neighbours(effect: Effect, add: &mut impl FnMut(Kind, String, Effect)) {
    match effect {
        Effect::Wish { filter } => {
            if filter != Filter::Any {
                add(
                    Kind::SearchFilter,
                    "filter Filter::Any".to_owned(),
                    vellum_card::prelude::wish(Filter::Any),
                );
            }
        }
        Effect::Search {
            player,
            filter,
            count,
            found,
        } => {
            if filter != Filter::Any {
                add(
                    Kind::SearchFilter,
                    "filter Filter::Any".to_owned(),
                    Effect::Search {
                        player,
                        filter: Filter::Any,
                        count,
                        found,
                    },
                );
            }
            for (name, count) in amounts(count) {
                add(
                    Kind::Amount,
                    name,
                    Effect::Search {
                        player,
                        filter,
                        count,
                        found,
                    },
                );
            }
        }
        Effect::SearchZones {
            searcher,
            owner,
            zones,
            filter,
            count,
            found,
        } => {
            let with = |filter, count| Effect::SearchZones {
                searcher,
                owner,
                zones,
                filter,
                count,
                found,
            };
            if filter != Filter::Any {
                add(
                    Kind::SearchFilter,
                    "filter Filter::Any".to_owned(),
                    with(Filter::Any, count),
                );
            }
            for (name, count) in amounts(count) {
                add(Kind::Amount, name, with(filter, count));
            }
        }
        _ => unreachable!("only search instructions"),
    }
}

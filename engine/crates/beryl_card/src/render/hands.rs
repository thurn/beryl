//! A player's hand revealed, and cards discarded from it.

use super::Ctx;
use super::filters::Kind;
use crate::effect::{Effect, Objects};
use crate::ids::Zone;

impl Ctx {
    /// A player reveals their hand, then someone chooses a card from it for them to discard.
    pub(super) fn revealed_hand_discard(&mut self, effects: &[Effect]) -> Option<Vec<String>> {
        let [
            Effect::Reveal(Objects::InZoneOf {
                zone: Zone::Hand,
                players,
                filter: crate::Filter::Any,
            }),
            Effect::Choose {
                player,
                among:
                    Objects::InZoneOf {
                        zone: Zone::Hand,
                        players: from,
                        filter,
                    },
                optional,
                hidden: false,
                ..
            },
            Effect::DiscardCards(Objects::Those),
            ..,
        ] = effects
        else {
            return None;
        };
        if players != from {
            return None;
        }
        let reveal = self.clause(**players, ("reveal", "reveals"), |c| {
            format!("{} hand", c.possessive(**players))
        });
        self.may |= optional;
        let choose = self.stated(*player, ("choose", "chooses"), |c| {
            let kind = Kind::Card(Some(Zone::Hand));
            format!("{} from it", c.noun(*filter, kind).indefinite(kind))
        });
        self.plural = false;
        self.those_named = None;
        let discard = self.discard_named(Objects::Those, Some(**players));
        Some(vec![reveal, choose, discard])
    }

    /// A player reveals their hand and discards every card of it a filter accepts: "target
    /// player reveals their hand and discards all cards with that name", as Cabal Therapy says.
    pub(super) fn revealed_hand_discard_all(
        &mut self,
        reveal: &Effect,
        discard: &Effect,
    ) -> Option<String> {
        let &Effect::Reveal(Objects::InZoneOf {
            zone: Zone::Hand,
            players,
            filter: crate::Filter::Any,
        }) = reveal
        else {
            return None;
        };
        let &Effect::DiscardCards(Objects::InZoneOf {
            zone: Zone::Hand,
            players: from,
            filter,
        }) = discard
        else {
            return None;
        };
        if players != from || filter == crate::Filter::Any {
            return None;
        }
        self.plural = false;
        self.those_named = None;
        let reveal = self.clause(*players, ("reveal", "reveals"), |c| {
            format!("{} hand", c.possessive(*players))
        });
        let cards = self.noun(filter, Kind::Card(None)).plural(Kind::Card(None));
        let discards = if reveal.starts_with("reveal ") {
            "discard"
        } else {
            "discards"
        };
        Some(format!("{reveal} and {discards} all {cards}"))
    }
}

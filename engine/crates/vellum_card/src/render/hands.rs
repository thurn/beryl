//! A player's hand revealed, and cards chosen from it.

use super::Ctx;
use super::filters::Kind;
use crate::effect::{Effect, Objects};
use crate::ids::Zone;

impl Ctx {
    /// A player reveals their hand, then someone chooses a card to discard or exile.
    pub(super) fn revealed_hand_choose(&mut self, effects: &[Effect]) -> Option<Vec<String>> {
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
            action,
            ..,
        ] = effects
        else {
            return None;
        };
        let exile = matches!(action, Effect::Exile(Objects::Those));
        if players != from || (!exile && !matches!(action, Effect::DiscardCards(Objects::Those))) {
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
        if exile {
            self.done_this_way = Some("exiled");
            return Some(vec![reveal, format!("{choose} and exile that card")]);
        }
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

    /// "Mill three cards. You may put a land card from among them into your hand": a pick among
    /// the cards the instruction before milled, revealed or exiled ([`Objects::Matching`] of
    /// [`Objects::Those`]), then the card picked returned to its owner's hand, said as one
    /// instruction. `None` for any other pair.
    pub(super) fn chosen_hand_from_among(
        &mut self,
        previous: Option<&Effect>,
        choose: &Effect,
        next: &Effect,
    ) -> Option<String> {
        let (
            &Effect::Choose {
                player,
                among: Objects::Matching(&Objects::Those, filter),
                optional,
                hidden: false,
                ..
            },
            &Effect::ReturnToHand(Objects::Those),
        ) = (choose, next)
        else {
            return None;
        };
        if !matches!(
            previous,
            Some(Effect::Mill { .. } | Effect::Reveal(_) | Effect::Exile(_))
        ) {
            return None;
        }
        self.may |= optional;
        let kind = Kind::of_matching(Objects::Those);
        let clause = self.clause(player, ("put", "puts"), |c| {
            let noun = c.noun(filter, kind).indefinite(kind);
            format!("{noun} from among them into {} hand", c.possessive(player))
        });
        self.discarded = None;
        self.those_named = None;
        self.plural = false;
        Some(clause)
    }
}

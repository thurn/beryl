//! Clauses written from a choice and the instruction that acts on the chosen object: a card
//! chosen at random and returned, a card chosen from a hand and exiled, and a permanent each
//! player chooses and sacrifices.

use super::super::Ctx;
use crate::effect::{Effect, Objects, Players};

impl Ctx {
    /// A card chosen at random from a zone and returned to its owner's hand.
    pub(super) fn chosen_at_random(&mut self, choose: &Effect, next: &Effect) -> Option<String> {
        let &Effect::ChooseAtRandom(Objects::InZoneOf {
            zone,
            players,
            filter,
        }) = choose
        else {
            return None;
        };
        let &Effect::ReturnToHand(Objects::Those) = next else {
            return None;
        };
        self.discarded = None;
        self.those_named = None;
        self.plural = false;
        Some(self.clause(Players::You, ("return", "returns"), |c| {
            let kind = super::super::filters::Kind::Card(None);
            let card = c.noun(filter, kind).indefinite(kind);
            let from = c.possessive(*players);
            let to = if *players == Players::You {
                "your hand"
            } else {
                "its owner's hand"
            };
            format!(
                "{card} at random from {from} {} to {to}",
                super::super::filters::zone_name(zone)
            )
        }))
    }

    /// A player chooses a card from their own hand to exile.
    pub(super) fn chosen_exile(&mut self, choose: &Effect, exile: &Effect) -> Option<String> {
        let Effect::Choose {
            player,
            among:
                Objects::InZoneOf {
                    zone: crate::Zone::Hand,
                    players,
                    filter,
                },
            optional,
            hidden: false,
            ..
        } = choose
        else {
            return None;
        };
        if player != *players
            || !matches!(
                exile,
                Effect::Exile(Objects::Those) | Effect::ExileLinked(Objects::Those)
            )
        {
            return None;
        }
        self.discarded = None;
        self.those_named = None;
        self.plural = false;
        self.may |= optional;
        Some(self.clause(*player, ("exile", "exiles"), |ctx| {
            let kind = super::super::filters::Kind::Card(Some(crate::Zone::Hand));
            let card = ctx.noun(*filter, kind).indefinite(kind);
            format!("{card} from {} hand", ctx.possessive(*player))
        }))
    }

    /// A player chooses a permanent they control, then sacrifices the chosen permanent.
    pub(super) fn chosen_sacrifice(&mut self, effects: &[Effect]) -> Option<String> {
        let [
            Effect::ForEachPlayer {
                players,
                effect:
                    Effect::Choose {
                        player: Players::ThatPlayer,
                        among:
                            Objects::InZoneOf {
                                zone: crate::Zone::Battlefield,
                                players: Players::ThatPlayer,
                                filter,
                            },
                        optional: false,
                        hidden: false,
                        ..
                    },
            },
            Effect::Sacrifice(Objects::Those),
        ] = effects
        else {
            return None;
        };
        let kind = super::super::filters::Kind::Permanent;
        self.plural = true;
        Some(self.clause(*players, ("sacrifice", "sacrifices"), |ctx| {
            format!(
                "{} of their choice",
                ctx.noun(*filter, kind).indefinite(kind)
            )
        }))
    }
}

//! Instructions that every player carries out in turn, one step at a time: "each player
//! exiles all creature cards from their graveyard, then sacrifices all creatures they
//! control, then puts all cards they exiled this way onto the battlefield".

use super::Ctx;
use super::filters::Kind;
use crate::effect::{Effect, Objects, Players, PutOnto};
use crate::ids::Zone;

impl Ctx {
    /// Three steps that each finish for every player before the next starts
    /// ([`Effect::ForEachPlayer`] of an exile, then of a sacrifice, and a put of what was
    /// exiled), written as one sentence with the players as its subject.
    pub(super) fn each_player_steps(&mut self, effects: &[Effect]) -> Option<Vec<String>> {
        let [
            Effect::ForEachPlayer {
                players,
                effect:
                    Effect::ExileLinked(Objects::InZoneOf {
                        zone: Zone::Graveyard,
                        players: Players::ThatPlayer,
                        filter: exiled,
                    }),
            },
            Effect::ForEachPlayer {
                players: same,
                effect:
                    Effect::Sacrifice(Objects::InZoneOf {
                        zone: Zone::Battlefield,
                        players: Players::ThatPlayer,
                        filter: sacrificed,
                    }),
            },
            Effect::PutOntoBattlefield(PutOnto {
                objects: Objects::ExiledWithThis,
                ..
            }),
        ] = effects
        else {
            return None;
        };
        if players != same {
            return None;
        }
        let who = match players {
            Players::EachPlayer => "each player",
            Players::EachOpponent => "each opponent",
            Players::You
            | Players::Target(_)
            | Players::ControllerOf(_)
            | Players::OwnerOf(_)
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::EachOther(_)
            | Players::Enchanted
            | Players::DefendingPlayer
            | Players::GiftRecipient => return None,
        };
        let card = Kind::Card(Some(Zone::Graveyard));
        let cards = self.noun(*exiled, card).plural(card);
        let permanent = Kind::Permanent;
        let permanents = self.noun(*sacrificed, permanent).plural(permanent);
        Some(vec![format!(
            "{who} exiles all {cards} from their graveyard, then sacrifices all {permanents} \
             they control, then puts all cards they exiled this way onto the battlefield"
        )])
    }
}

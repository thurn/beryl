//! Conditions that ask what happened earlier in the turn.

use crate::{ColorWords, Colors, Players};

use super::super::words::{colors as color_names, list};
use super::Ctx;

impl Ctx {
    /// A cast of any spell of one of the supplied colors this turn.
    pub(super) fn cast_spell_of_color(
        &mut self,
        players: Players,
        colors: Colors,
        positive: bool,
    ) -> String {
        let (who, verb) = match players {
            Players::EachOpponent if positive => ("an opponent".to_owned(), "has"),
            Players::EachOpponent => ("no opponent".to_owned(), "has"),
            Players::EachPlayer if positive => ("a player".to_owned(), "has"),
            Players::EachPlayer => ("no player".to_owned(), "has"),
            Players::You if positive => (self.player(players), "have"),
            Players::You => (self.player(players), "haven't"),
            other @ (Players::Target(_)
            | Players::ControllerOf(_)
            | Players::OwnerOf(_)
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::EachOther(_)
            | Players::Enchanted
            | Players::DefendingPlayer
            | Players::GiftRecipient) => {
                (self.player(other), if positive { "has" } else { "hasn't" })
            }
        };
        let colors = color_names(ColorWords::new(colors).read(&self.words));
        format!(
            "{who} {verb} cast a {} spell this turn",
            list(&colors, "or")
        )
    }

    /// "[A|No] permanent left the battlefield under [whose] control this turn" (revolt).
    pub(super) fn left_battlefield(&mut self, players: Players, which: &str) -> String {
        let whose = self.possessive(players);
        format!("{which} permanent left the battlefield under {whose} control this turn")
    }

    /// "[An opponent|No opponent] was dealt damage this turn" (bloodthirst), "you were dealt
    /// damage this turn".
    pub(super) fn dealt_damage(&mut self, players: Players, positive: bool) -> String {
        let (who, verb) = match players {
            Players::EachOpponent => (
                if positive {
                    "an opponent"
                } else {
                    "no opponent"
                }
                .to_owned(),
                "was",
            ),
            Players::EachPlayer => (
                if positive { "a player" } else { "no player" }.to_owned(),
                "was",
            ),
            Players::You => ("you".to_owned(), if positive { "were" } else { "weren't" }),
            other @ (Players::Target(_)
            | Players::ControllerOf(_)
            | Players::OwnerOf(_)
            | Players::ThatPlayer
            | Players::SubgameNonwinners
            | Players::EachOther(_)
            | Players::Enchanted
            | Players::DefendingPlayer
            | Players::GiftRecipient) => {
                (self.player(other), if positive { "was" } else { "wasn't" })
            }
        };
        format!("{who} {verb} dealt damage this turn")
    }
}

//! Conditions that ask which colors were cast this turn.

use crate::{ColorWords, Colors, Players};

use super::Ctx;
use super::super::words::{colors as color_names, list};

impl Ctx {
    /// A cast of any spell of one of the supplied colors this turn.
    pub(super) fn cast_spell_of_color(&mut self, players: Players, colors: Colors, positive: bool) -> String {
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
            | Players::DefendingPlayer) => {
                (self.player(other), if positive { "has" } else { "hasn't" })
            }
        };
        let colors = color_names(ColorWords::new(colors).read(&self.words));
        format!(
            "{who} {verb} cast a {} spell this turn",
            list(&colors, "or")
        )
    }
}

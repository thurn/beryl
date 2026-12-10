//! Wording for the most or the fewest any of some players has ([`Amount::Most`],
//! [`Amount::Fewest`]), and for a condition on the fewest.

use crate::{Amount, Comparison, Players, Zone};

use super::{Ctx, how_many, whole_zone, zone_name};

impl Ctx {
    /// "The greatest [amount] among [players]", or "the least" for [`Amount::Fewest`].
    pub(in crate::render) fn among_players(
        &mut self,
        amount: Amount,
        players: Players,
        inner: Amount,
    ) -> String {
        let most = if matches!(amount, Amount::Most(..)) {
            "greatest"
        } else {
            "least"
        };
        let (inner, who) = (self.amount(inner), self.player(players));
        format!("the {most} {inner} among {who}")
    }
}

/// "A library has twenty or fewer cards in it", "an opponent has 10 or less life": the fewest
/// any of `players` has of `inner`, held against `n`. `None` for a shape cards don't print,
/// which the caller words generically.
pub(super) fn fewest_has(
    players: Players,
    inner: Amount,
    comparison: Comparison,
    n: u8,
) -> Option<String> {
    let many = how_many(comparison, n);
    let each_player = players == Players::EachPlayer;
    if !each_player && players != Players::EachOpponent {
        return None;
    }
    let who = if each_player {
        "a player"
    } else {
        "an opponent"
    };
    if let Amount::Count(objects) = inner {
        // Each player's own zone, read in their place: "a library".
        let (Players::You, zone @ (Zone::Library | Zone::Graveyard)) = whole_zone(*objects)? else {
            return None;
        };
        let zone = zone_name(zone);
        // Oracle spells out a library's twenty.
        let many = if n == 20 {
            many.replacen("20", "twenty", 1)
        } else {
            many
        };
        let whose = if each_player {
            format!("a {zone}")
        } else {
            format!("{who}'s {zone}")
        };
        return Some(format!("{whose} has {many} cards in it"));
    }
    if inner == Amount::Life(Players::You) {
        let many = many.replace("fewer", "less");
        return Some(format!("{who} has {many} life"));
    }
    None
}

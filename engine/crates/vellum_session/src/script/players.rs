//! Changes to what the players hold that the table shows outside its zones.

use super::build::Builder;
use super::{Act, Fact, Subject};
use crate::protocol::{PlayerDesignation, Side};

impl Builder<'_> {
    /// `player` takes `designation`, such as the monarch, which only one player holds at a time:
    /// both players' badges change as the step begins, as Arena moves the monarch's badge to
    /// its new holder while the ability that made them the monarch resolves (`gIhJjyoJ0_M`
    /// 38:23.95). The other designations each player holds are the view's.
    pub(super) fn take_designation(
        &mut self,
        player: Side,
        designation: PlayerDesignation,
        cause: Option<Subject>,
    ) {
        let players = self.players;
        for (side, _) in players.sides() {
            if designation == PlayerDesignation::CitysBlessing && side != player {
                continue;
            }
            let held = &self.players.at(side).designations;
            let mut designations: Vec<PlayerDesignation> = (held.iter().copied())
                .filter(|&d| d != designation)
                .collect();
            if side == player {
                // In the view's order, where the view lists it; otherwise last.
                let at = held.iter().position(|&d| d == designation);
                designations.insert(at.unwrap_or(designations.len()), designation);
            }
            let fact = Fact::Designations {
                player: side,
                designations,
            };
            self.emit(Act::Set { fact }, cause);
        }
    }
}

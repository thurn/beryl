//! The players of a game, as the rules name them: sets and orders, never "the other player"
//! (the crate's contract, "Players"). Each answer holds for any number of players, and a
//! caller that asks one of these needs no change when a game seats more.
//!
//! Implements: none. The queries read player sets and order from the game state.

use vellum_card::Zone;

use crate::bitboard::Bitboard;
use crate::ids::Seat;
use crate::layout::{Item, Layout, Seating as _, Table};
use crate::player_set::PlayerSet;
use crate::state::{AttackTarget, State, ZoneKey};

impl<L: Layout> State<L> {
    /// Every player still in the game (see [CR 102.1]): "A player is one of the people in the
    /// game."
    ///
    /// In a game of more than two players some leave before the game ends (see [CR 104.3a]: "A
    /// player who concedes leaves the game immediately"), and this leaves them out. A game of
    /// two ends when either player leaves, so there it is always both.
    ///
    /// [CR 102.1]: https://yawgatog.com/resources/magic-rules/#R1021
    /// [CR 104.3a]: https://yawgatog.com/resources/magic-rules/#R1043a
    #[inline]
    pub fn players(&self) -> PlayerSet {
        let seating = self.seating;
        let mut players = seating.seated();
        for player in seating.left().in_seat_order() {
            players.remove(player);
        }
        players
    }

    /// Every player dealt into the game, those who have left it included: for what reads a
    /// player's last known information after they left (see [CR 800.4i]): "the effect uses the
    /// last known information about that player before they left the game."
    ///
    /// [CR 800.4i]: https://yawgatog.com/resources/magic-rules/#R8004i
    #[inline]
    pub fn seated(&self) -> PlayerSet {
        self.seating.seated()
    }

    /// Whether any player has left the game. Always false in [`crate::Small`], whose seating
    /// records no departure, so a test of it there compiles to nothing: what only a game with a
    /// departed player does sits behind it (see [CR 800.4]): "multiplayer games can continue
    /// after one or more players have left the game."
    ///
    /// [CR 800.4]: https://yawgatog.com/resources/magic-rules/#R8004
    #[inline]
    pub fn has_departures(&self) -> bool {
        !self.seating.left().is_empty()
    }

    /// Records that `player` has left the game, so that they are no longer among
    /// [`State::players`] (see [CR 800.4a]): "When a player leaves the game, all objects ... owned
    /// by that player leave the game". What else leaving does is the rules' to do.
    ///
    /// # Panics
    ///
    /// In [`crate::Small`], whose game of two ends instead.
    ///
    /// [CR 800.4a]: https://yawgatog.com/resources/magic-rules/#R8004a
    #[cold]
    pub fn mark_left(&mut self, player: Seat) {
        self.seating.leave(player);
    }

    /// The opponents of `player` (see [CR 102.2]): "In a two-player game, a player's opponent is the
    /// other player."
    ///
    /// With more players and no teams it is every other player, as written here. Between teams,
    /// "the player's opponents are all players not on their team" (see [CR 102.3]).
    ///
    /// [CR 102.2]: https://yawgatog.com/resources/magic-rules/#R1022
    /// [CR 102.3]: https://yawgatog.com/resources/magic-rules/#R1023
    #[inline]
    pub fn opponents_of(&self, player: Seat) -> PlayerSet {
        self.players().without(player)
    }

    /// The player after `player` in turn order (see [CR 103.1]): "The game's default turn order begins
    /// with the starting player and proceeds clockwise." It is who takes the next turn, and who
    /// receives priority when `player` passes it (see [CR 117.3d]): "Then the next player in turn order
    /// receives priority."
    ///
    /// Clockwise is ascending seat order, wrapping around. At a table of two that is the other
    /// player. With more it is the next seat still in the game (see [CR 800.4a]: "priority passes
    /// to the next player in turn order who's still in the game"). It is defined for a player who
    /// has left too, as who comes after their seat: who takes the turn they would have begun
    /// (see [CR 800.4k]: "If a player who has left the game would begin a turn, that turn
    /// doesn’t begin.").
    ///
    /// # Panics
    ///
    /// If nobody is left in the game.
    ///
    /// [CR 103.1]: https://yawgatog.com/resources/magic-rules/#R1031
    /// [CR 117.3d]: https://yawgatog.com/resources/magic-rules/#R1173d
    /// [CR 800.4a]: https://yawgatog.com/resources/magic-rules/#R8004a
    /// [CR 800.4k]: https://yawgatog.com/resources/magic-rules/#R8004k
    #[inline]
    pub fn next_player(&self, player: Seat) -> Seat {
        debug_assert!(self.seated().contains(player));
        self.seating
            .next(player)
            .expect("a player still in the game")
    }

    /// `players` in the order they act when several do (see [CR 101.4]): "If multiple players would
    /// make choices and/or take actions at the same time, the active player ... makes any choices
    /// required, then the next player in turn order ... makes any choices required, followed by the
    /// remaining nonactive players in turn order."
    ///
    /// [CR 101.4]: https://yawgatog.com/resources/magic-rules/#R1014
    #[inline]
    pub fn players_in_turn_order(
        &self,
        players: PlayerSet,
    ) -> impl Iterator<Item = Seat> + Clone + use<L> {
        self.players_in_turn_order_from(self.turn.active, players)
    }

    /// `players` in turn order from `first`: the order of what the rules have each player do in
    /// turn from a named one, as the start of the game does from the starting player (see [CR 103.5]):
    /// "First, the starting player declares whether they will take a mulligan. Then each other
    /// player in turn order does the same."
    ///
    /// [CR 103.5]: https://yawgatog.com/resources/magic-rules/#R1035
    #[inline]
    pub fn players_in_turn_order_from(
        &self,
        first: Seat,
        players: PlayerSet,
    ) -> impl Iterator<Item = Seat> + Clone + use<L> {
        debug_assert!(self.seated().contains(first));
        L::Seating::in_turn_order(players, first)
    }

    /// The defending players of this turn's combat (see [CR 506.2]): "During the combat phase of a
    /// two-player game, the nonactive player is the defending player; that player, planeswalkers
    /// they control, and battles they protect may be attacked."
    ///
    /// With more players it is the same set (see [CR 802.2]): "all the attacking player's opponents are
    /// defending players during the combat phase."
    ///
    /// [CR 506.2]: https://yawgatog.com/resources/magic-rules/#R5062
    /// [CR 802.2]: https://yawgatog.com/resources/magic-rules/#R8022
    #[inline]
    pub fn defending_players(&self) -> PlayerSet {
        self.opponents_of(self.turn.active)
    }

    /// The defending player an attacking creature attacks now: the player, the controller of the
    /// planeswalker, or the protector of the battle (see [CR 508.5]): "the defending player it's referring to is the player that
    /// creature is attacking, the controller of the planeswalker that creature is attacking, or the
    /// protector of the battle that creature is attacking." Nobody for a creature that is not
    /// attacking, and for one whose planeswalker was removed from combat (see [CR 506.4c]): "It
    /// continues to be an attacking creature, although it is not attacking any player,
    /// planeswalker, or battle."
    ///
    /// [CR 508.5]: https://yawgatog.com/resources/magic-rules/#R5085
    /// [CR 506.4c]: https://yawgatog.com/resources/magic-rules/#R5064c
    #[inline]
    pub fn defending_player(&self, attacker: L::Slot) -> Option<Seat> {
        match self.object(attacker).attack_target()? {
            AttackTarget::Player(player) => Some(player),
            AttackTarget::Planeswalker(walker) => Some(self.controller(walker)),
            AttackTarget::Battle(battle) => self.protector(battle),
            AttackTarget::Removed => None,
        }
    }

    /// The players who know the identity of the object in `slot` ([`State::knows`]).
    #[inline]
    pub fn who_knows(&self, slot: L::Slot) -> PlayerSet {
        self.players().filter(|player| self.knows(player, slot))
    }

    /// Every object in `zone`, whoever owns it: both libraries, say, or every card in exile
    /// (see [CR 400.1]): "Each player has their own library, hand, and graveyard. The other zones are
    /// shared by all players."
    ///
    /// Components of a merged permanent have no zone of their own ([`Zone::Merged`]).
    ///
    /// [CR 400.1]: https://yawgatog.com/resources/magic-rules/#R4001
    #[inline]
    pub fn in_zone(&self, zone: Zone) -> Bitboard<L::Slot> {
        match zone {
            Zone::Stack => self.zone(ZoneKey::Stack),
            Zone::Nowhere | Zone::Merged => Bitboard::EMPTY,
            Zone::Command => self.command_zone(),
            Zone::Library | Zone::Hand | Zone::Battlefield | Zone::Graveyard | Zone::Exile => self
                .zones
                .members
                .iter()
                .fold(Bitboard::EMPTY, |all, owned| all | owned[zone.index()]),
        }
    }
}

/// The entries of the per-player `table` for the `seated` players, who sit in the first seats:
/// what a write to every player's entry changes, so that a seat nobody sits in keeps its
/// starting value.
#[inline]
pub(crate) fn seated_entries<T: Item>(seated: PlayerSet, table: &mut impl Table<T>) -> &mut [T] {
    let seats = seated.count() as usize;
    debug_assert_eq!(
        seated,
        PlayerSet::seats(seats),
        "the first seats are seated"
    );
    &mut table.as_mut_slice()[..seats]
}

#[cfg(test)]
mod tests {
    use crate::ids::Seat;
    use crate::layout::Small;
    use crate::profile::Profile;
    use crate::state::State;

    #[test]
    fn merged_components_have_no_zone_membership() {
        let state = State::<Small>::empty(Profile::EXACT);
        assert!(state.in_zone(vellum_card::Zone::Merged).is_empty());
    }

    #[test]
    fn the_rules_name_players_by_sets_and_orders() {
        let mut s = State::<Small>::empty(Profile::EXACT);
        s.board().set_active(Seat::P1);
        let everyone = s.players();
        assert_eq!(everyone.count(), 2);
        assert!(everyone.contains(Seat::P0) && everyone.contains(Seat::P1));
        assert_eq!(s.opponents_of(Seat::P0).sole(), Some(Seat::P1));
        assert_eq!(s.defending_players(), s.opponents_of(Seat::P1));
        assert_eq!(s.next_player(Seat::P1), Seat::P0);

        let order = |players: &mut dyn Iterator<Item = Seat>| players.collect::<Vec<_>>();
        // The active player first (CR 101.4), or a named one; a decision lists them by seat.
        assert_eq!(
            order(&mut s.players_in_turn_order(everyone)),
            [Seat::P1, Seat::P0]
        );
        assert_eq!(
            order(&mut s.players_in_turn_order_from(Seat::P0, everyone)),
            [Seat::P0, Seat::P1]
        );
        assert_eq!(order(&mut everyone.in_seat_order()), [Seat::P0, Seat::P1]);
        assert_eq!(
            order(&mut s.players_in_turn_order(s.opponents_of(Seat::P1))),
            [Seat::P0]
        );
    }
}

//! Builders for instructions that change the turn or end the game.

use crate::{AbilityIx, Effect, Filter, Objects, PlayerDesignation, Players};

/// [`Effect::ControlPlayer`]: "you control [player] during that player's next turn".
pub const fn control_player(player: Players) -> Effect {
    Effect::ControlPlayer(player)
}

/// [`Effect::ExtraTurn`]: "[player] takes an extra turn after this one".
pub const fn extra_turn(player: Players) -> Effect {
    Effect::ExtraTurn(player, None)
}

/// An extra turn with a delayed ability tied to that turn. Use a trigger made with
/// [`crate::Trigger::during_extra_turn`] at index `ability` on this face, counting from zero.
pub const fn extra_turn_with_trigger(player: Players, ability: u8) -> Effect {
    Effect::ExtraTurn(player, Some(AbilityIx::new(ability)))
}

/// [`Effect::EndTurn`]: "End the turn".
pub const fn end_turn() -> Effect {
    Effect::EndTurn
}

/// [`Effect::RestartGame`]: restart the game, keeping the linked exiled cards matching
/// `filter` for the ability's controller to put onto the battlefield after mulligans.
pub const fn restart_game(filter: Filter) -> Effect {
    Effect::RestartGame { filter }
}

/// [`Effect::WinGame`]: "[player] wins the game".
pub const fn win_game(player: Players) -> Effect {
    Effect::WinGame(player)
}

/// [`Effect::LoseGame`]: "[player] loses the game".
pub const fn lose_game(player: Players) -> Effect {
    Effect::LoseGame(player)
}

/// [`Effect::TakeDesignation`] of the monarch: "[player] becomes the monarch".
pub const fn become_monarch(player: Players) -> Effect {
    Effect::TakeDesignation {
        player,
        designation: PlayerDesignation::Monarch,
    }
}

/// [`Effect::TakeDesignation`] of the initiative: "[player] takes the initiative".
pub const fn take_initiative(player: Players) -> Effect {
    Effect::TakeDesignation {
        player,
        designation: PlayerDesignation::Initiative,
    }
}

/// [`Effect::Venture`]: "[player] ventures into the dungeon".
pub const fn venture(player: Players) -> Effect {
    Effect::Venture { player }
}

/// [`Effect::RingTempts`]: "the Ring tempts [players]". A card that says it lists the Ring's
/// emblems among what it creates ([`crate::designations::RING_LEVELS`]).
pub const fn ring_tempts(players: Players) -> Effect {
    Effect::RingTempts(players)
}

/// [`Effect::VentureIntoUndercity`]: "[player] ventures into Undercity".
pub const fn venture_into_undercity(player: Players) -> Effect {
    Effect::VentureIntoUndercity { player }
}

/// [`Effect::SkipNextUntap`]: "[objects] don't untap during their controller's next untap
/// step".
pub const fn skip_next_untap(objects: Objects) -> Effect {
    Effect::SkipNextUntap(objects)
}

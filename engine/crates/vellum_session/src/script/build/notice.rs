//! What a pill or a banner says of an event the script announces.

use super::super::Notice;
use crate::protocol::{GameEvent, Side};

/// What a pill or a banner says of `event`, if it is one that is announced.
pub(super) fn notice(event: &GameEvent) -> Option<Notice> {
    match *event {
        GameEvent::CoinFlip {
            player,
            won,
            source,
        } => Some(Notice::Coin {
            player,
            won,
            source,
        }),
        GameEvent::DieRolled {
            player,
            sides,
            result,
            ..
        } => Some(Notice::DieRoll {
            player,
            sides,
            result,
        }),
        GameEvent::Scry {
            player,
            top,
            bottom,
        } => Some(Notice::Scry {
            player,
            top,
            bottom,
        }),
        // Arena shows the opponent's surveil only as the trigger and the cards' moves, with
        // no result pill; the viewer's own surveil keeps its pill.
        GameEvent::Surveil {
            player: player @ Side::YOU,
            top,
            graveyard,
        } => Some(Notice::Surveil {
            player,
            top,
            graveyard,
        }),
        // The viewer's own choice needs no telling.
        GameEvent::TopOrBottom { player, top } if player != Side::YOU => {
            Some(Notice::TopOrBottom { player, top })
        }
        GameEvent::ValueChosen { player, ref value } => Some(Notice::Chosen {
            player,
            value: value.clone(),
        }),
        _ => None,
    }
}

// Generated from the card store by `just card header`: notes go below the end marker.
//! Trove Tracker {2}{U}
//! Creature — Human Pirate, 2/2
//!
//! When this creature dies, draw a card.
//! Encore {5}{U}{U} ({5}{U}{U}, Exile this card from your graveyard: For each opponent, create a
//! token copy that attacks that opponent this turn if able. They gain haste. Sacrifice them at the
//! beginning of the next end step. Activate only as a sorcery.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::TroveTracker
    .abilities(&[
        Ability::triggered(&Trigger::DIES).effect(&draw(you(), 1)),
        Ability::encore(
            mana("{5}{U}{U}"),
            &for_each_player(each_opponent(), &sequence(&Ability::encore_steps(2))),
        ),
        Ability::encore_sacrifice(),
    ])
    .card();

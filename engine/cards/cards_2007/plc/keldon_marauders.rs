// Generated from the card store by `just card header`: notes go below the end marker.
//! Keldon Marauders {1}{R}
//! Creature — Human Warrior, 3/3
//!
//! Vanishing 2 (This creature enters with two time counters on it. At the beginning of your upkeep,
//! remove a time counter from it. When the last is removed, sacrifice it.)
//! When this creature enters or leaves the battlefield, it deals 1 damage to target player or
//! planeswalker.
// End of the generated card header.

use crate::prelude::*;

/// "Target player or planeswalker".
const PLAYER_OR_PLANESWALKER: TargetSpec = TargetSpec::one(
    TargetKind::PermanentOrPlayer,
    Filter::Types(Types::PLANESWALKER),
);

/// "It deals 1 damage to target player or planeswalker", said once for both triggers.
static PING: Effect = deal_damage_to_any_target(1);

pub static CARD: CardDef = Printed::KeldonMarauders
    .abilities(&[
        Ability::vanishing(2),
        Ability::vanishing_upkeep(),
        Ability::vanishing_sacrifice(),
        when_enters(&PING).target(&PLAYER_OR_PLANESWALKER),
        when_leaves(&PING)
            .target(&PLAYER_OR_PLANESWALKER)
            .in_paragraph_before(),
    ])
    .card();

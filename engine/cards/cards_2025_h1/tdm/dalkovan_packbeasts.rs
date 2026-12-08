// Generated from the card store by `just card header`: notes go below the end marker.
//! Dalkovan Packbeasts {2}{W}
//! Creature — Ox, 0/4
//!
//! Vigilance
//! Mobilize 3 (Whenever this creature attacks, create three tapped and attacking 1/1 red Warrior
//! creature tokens. Sacrifice them at the beginning of the next end step.)
// End of the generated card header.

use crate::prelude::*;

pub static WARRIOR: CardDef = Token::WarriorToken.card();

pub static CARD: CardDef = Printed::DalkovanPackbeasts
    .keywords(Keywords::VIGILANCE)
    .abilities(&[
        Ability::mobilize(&sequence(&Ability::mobilize_steps(3, 1, &WARRIOR))),
        Ability::mobilize_sacrifice(),
    ])
    .card()
    .creating(&[&WARRIOR]);

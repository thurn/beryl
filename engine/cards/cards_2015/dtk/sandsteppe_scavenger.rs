// Generated from the card store by `just card header`: notes go below the end marker.
//! Sandsteppe Scavenger {4}{G}
//! Creature — Dog Scout, 2/2
//!
//! When this creature enters, bolster 2. (Choose a creature with the least toughness among
//! creatures you control and put two +1/+1 counters on it.)
// End of the generated card header.

use crate::prelude::*;

static BOLSTER: Effect = bolster(2);

pub static CARD: CardDef = Printed::SandsteppeScavenger
    .abilities(&[when_enters(&BOLSTER)])
    .card();

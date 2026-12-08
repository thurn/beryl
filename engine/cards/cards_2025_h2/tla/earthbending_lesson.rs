// Generated from the card store by `just card header`: notes go below the end marker.
//! Earthbending Lesson {3}{G}
//! Sorcery — Lesson
//!
//! Earthbend 4. (Target land you control becomes a 0/0 creature with haste that's still a land. Put
//! four +1/+1 counters on it. When it dies or is exiled, return it to the battlefield tapped.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::EarthbendingLesson
    .abilities(&[Ability::spell()
        .target(&earthbend_target())
        .effect(&earthbend(target(), Amount::Fixed(4)))])
    .card();

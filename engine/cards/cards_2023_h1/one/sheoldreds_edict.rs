// Generated from the card store by `just card header`: notes go below the end marker.
//! Sheoldred's Edict {1}{B}
//! Instant
//!
//! Choose one —
//! • Each opponent sacrifices a nontoken creature of their choice.
//! • Each opponent sacrifices a creature token of their choice.
//! • Each opponent sacrifices a planeswalker of their choice.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SheoldredsEdict
    .abilities(&[Ability::modal(&Modal {
        choose: 1,
        repeat: false,
        modes: &[
            Mode {
                effect: &sequence(&[
                    for_each_player(each_opponent(), &choose(that_player(), permanents_controlled_by(&that_player(), Filter::All(&[creature(), nontoken()])), Prompt::new(Purpose::Choose).most(1))),
                    sacrifice(those()),
                ]),
                targets: &[],
            },
            Mode {
                effect: &sequence(&[
                    for_each_player(each_opponent(), &choose(that_player(), permanents_controlled_by(&that_player(), Filter::All(&[creature(), Filter::Token])), Prompt::new(Purpose::Choose).most(1))),
                    sacrifice(those()),
                ]),
                targets: &[],
            },
            Mode {
                effect: &sequence(&[
                    for_each_player(each_opponent(), &choose(that_player(), permanents_controlled_by(&that_player(), Filter::Types(Types::PLANESWALKER)), Prompt::new(Purpose::Choose).most(1))),
                    sacrifice(those()),
                ]),
                targets: &[],
            },
        ],
    })])
    .card();

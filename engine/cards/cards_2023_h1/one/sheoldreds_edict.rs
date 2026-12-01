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
                    for_each_player(
                        each_opponent(),
                        &choose(
                            that_player(),
                            permanents_controlled_by(
                                &that_player(),
                                Filter::All(&[creature(), nontoken()]),
                            ),
                            Prompt::new(Purpose::Sacrifice).most(1),
                        ),
                    ),
                    sacrifice(those()),
                ]),
                targets: &[],
            },
            Mode {
                effect: &sequence(&[
                    for_each_player(
                        each_opponent(),
                        &choose(
                            that_player(),
                            permanents_controlled_by(
                                &that_player(),
                                Filter::All(&[creature(), Filter::Token]),
                            ),
                            Prompt::new(Purpose::Sacrifice).most(1),
                        ),
                    ),
                    sacrifice(those()),
                ]),
                targets: &[],
            },
            Mode {
                effect: &sequence(&[
                    for_each_player(
                        each_opponent(),
                        &choose(
                            that_player(),
                            permanents_controlled_by(
                                &that_player(),
                                Filter::Types(Types::PLANESWALKER),
                            ),
                            Prompt::new(Purpose::Sacrifice).most(1),
                        ),
                    ),
                    sacrifice(those()),
                ]),
                targets: &[],
            },
        ],
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Opponent chooses a nontoken creature to sacrifice")
            .hand(P0, &[Card::SheoldredsEdict])
            .battlefield(P0, &[Card::Swamp; 2])
            .battlefield(P1, &[Prop::Vanilla, Prop::Flier])
            .actions(&[
                ME.casts(Card::SheoldredsEdict),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                Resolve,
                THEM.picks(Prop::Flier),
                THEM.has(Zone::Graveyard, Prop::Flier, 1),
                THEM.controls(Prop::Vanilla, 1),
            ]),
        Scenario::new("You choose a nontoken creature to sacrifice")
            .hand(P1, &[Card::SheoldredsEdict])
            .battlefield(P1, &[Card::Swamp; 2])
            .battlefield(P0, &[Prop::Vanilla, Prop::Flier])
            .actions(&[
                THEM.casts(Card::SheoldredsEdict),
                THEM.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                Resolve,
                ME.picks(Prop::Flier),
                ME.has(Zone::Graveyard, Prop::Flier, 1),
                ME.controls(Prop::Vanilla, 1),
            ]),
    ];
}

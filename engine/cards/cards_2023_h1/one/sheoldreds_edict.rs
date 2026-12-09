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
        tiered: false,
        choose: 1,
        repeat: false,
        extra: None,
        modes: &[
            Mode::new(
                &sequence(&[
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
                &[],
            ),
            Mode::new(
                &sequence(&[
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
                &[],
            ),
            Mode::new(
                &sequence(&[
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
                &[],
            ),
        ],
        spree: false,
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
        Scenario::new("Sheoldred's Edict token mode against Young Pyromancer's tokens")
            .interaction(&[Card::YoungPyromancer, Card::LightningBolt])
            .hand(P0, &[Card::SheoldredsEdict])
            .battlefield(P0, &[Card::Swamp; 2])
            .hand(P1, &[Card::LightningBolt])
            .battlefield(P1, &[Card::Mountain, Card::YoungPyromancer])
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Card::LightningBolt),
                THEM.targets_player(ME),
                Resolve,
                Resolve,
                THEM.controls("Elemental Token", 1),
                THEM.passes(),
                ME.casts(Card::SheoldredsEdict),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.controls("Elemental Token", 0),
                THEM.controls(Card::YoungPyromancer, 1),
            ]),
        Scenario::new("Sheoldred's Edict nontoken mode against Phantasmal Image")
            .interaction(&[Card::PhantasmalImage])
            .hand(P0, &[Card::SheoldredsEdict])
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Prop::Vanilla])
            .hand(P1, &[Card::PhantasmalImage])
            .battlefield(P1, &[Card::Island, Card::Island])
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Card::PhantasmalImage),
                Resolve,
                THEM.picks_up_to(Prop::Vanilla),
                THEM.controls(Prop::Vanilla, 1),
                ME.casts(Card::SheoldredsEdict),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.has(Zone::Graveyard, Card::PhantasmalImage, 1),
                THEM.controls(Prop::Vanilla, 0),
            ]),
    ];
}

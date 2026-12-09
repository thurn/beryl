// Generated from the card store by `just card header`: notes go below the end marker.
//! Ocelot Pride {W}
//! Creature — Cat, 1/1
//!
//! First strike, lifelink
//! Ascend (If you control ten or more permanents, you get the city's blessing for the rest of the
//! game.)
//! At the beginning of your end step, if you gained life this turn, create a 1/1 white Cat creature
//! token. Then if you have the city's blessing, for each token you control that entered this turn,
//! create a token that's a copy of it.
// End of the generated card header.

use crate::prelude::*;

static CAT: CardDef = Token::CatToken.card();

pub static CARD: CardDef = Printed::OcelotPride
    .keywords(
        Keywords::ASCEND
            .union(Keywords::FIRST_STRIKE)
            .union(Keywords::LIFELINK),
    )
    .abilities(&[
        Ability::triggered(&Trigger::step(TurnStep::End, Players::You))
            .only_if(&Condition::GainedLifeThisTurn(Players::You))
            .effect(&sequence(&[
                create_tokens(you(), &CAT, 1),
                if_then(
                    Condition::Holds(you(), vellum_card::PlayerDesignation::CitysBlessing),
                    &for_each_object(
                        permanents(Filter::All(&[
                            Filter::Token,
                            yours(),
                            Filter::EnteredThisTurn,
                        ])),
                        &create_copy(you(), Objects::Each),
                    ),
                ),
            ])),
    ])
    .card()
    .creating(&[&vellum_card::designations::CITYS_BLESSING, &CAT]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const PRIDE: &str = Card::OcelotPride;
    const CAT: &str = "Cat Token";

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Lifelink combat damage makes a Cat at the end step")
            .battlefield(P0, &[PRIDE])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(PRIDE),
                advance_to(1, TurnStep::End),
                Resolve,
                ME.life(21),
                ME.controls(CAT, 1),
            ]),
        Scenario::new("Without life gained the end step makes no Cat")
            .battlefield(P0, &[PRIDE])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(1, TurnStep::End),
                ME.controls(CAT, 0),
                ME.designation(vellum_card::PlayerDesignation::CitysBlessing, false),
            ]),
        Scenario::new("The Cat that is the tenth permanent gets the blessing and is copied")
            .battlefield(
                P0,
                &[
                    PRIDE,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(PRIDE),
                advance_to(1, TurnStep::End),
                Resolve,
                ME.designation(vellum_card::PlayerDesignation::CitysBlessing, true),
                ME.controls(CAT, 2),
            ]),
    ];
}

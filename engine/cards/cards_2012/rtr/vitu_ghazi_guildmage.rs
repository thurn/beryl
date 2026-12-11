// Generated from the card store by `just card header`: notes go below the end marker.
//! Vitu-Ghazi Guildmage {G}{W}
//! Creature — Dryad Shaman, 2/2
//!
//! {4}{G}{W}: Create a 3/3 green Centaur creature token.
//! {2}{G}{W}: Populate. (Create a token that's a copy of a creature token you control.)
// End of the generated card header.

use crate::prelude::*;

pub static CENTAUR: CardDef = Token::CentaurToken.card();

pub static CARD: CardDef = Printed::VituGhaziGuildmage
    .abilities(&[
        Ability::activated(Cost::mana(mana("{4}{G}{W}"))).effect(&create_tokens(
            you(),
            &CENTAUR,
            1,
        )),
        Ability::activated(Cost::mana(mana("{2}{G}{W}"))).effect(&populate()),
    ])
    .card()
    .creating(&[&CENTAUR]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    /// The name of the token that the first ability creates.
    const CENTAUR_TOKEN: &str = "Centaur Token";

    const GUILDMAGE: &str = Card::VituGhaziGuildmage;

    /// The Guildmage and the mana for both abilities, {4}{G}{W} and {2}{G}{W}.
    const TEN_LANDS: &[&str] = &[
        GUILDMAGE,
        Card::Forest,
        Card::Forest,
        Card::Forest,
        Card::Forest,
        Card::Forest,
        Card::Forest,
        Card::Plains,
        Card::Plains,
        Card::Plains,
        Card::Plains,
    ];

    /// The Guildmage and the mana for {2}{G}{W}.
    const FOUR_LANDS: &[&str] = &[
        GUILDMAGE,
        Card::Forest,
        Card::Forest,
        Card::Plains,
        Card::Plains,
    ];

    pub const SCENARIOS: &[Scenario] = &[
        // The first ability makes a 3/3 Centaur and the second copies it, so two Centaurs
        // follow. A creature token just created may be the one copied.
        Scenario::new("Vitu-Ghazi Guildmage makes a Centaur and populates it")
            .battlefield(P0, TEN_LANDS)
            .actions(&[
                ME.activates(GUILDMAGE, 0),
                Resolve,
                ME.controls(CENTAUR_TOKEN, 1),
                ME.token_pt(CENTAUR_TOKEN, 3, 3),
                ME.activates(GUILDMAGE, 1),
                Resolve,
                ME.controls(CENTAUR_TOKEN, 2),
            ]),
        // The Guildmage is a creature but not a token, so populate has nothing to copy.
        Scenario::new("Vitu-Ghazi Guildmage populates nothing without a creature token")
            .battlefield(P0, FOUR_LANDS)
            .actions(&[
                ME.activates(GUILDMAGE, 1),
                Resolve,
                ME.controls(GUILDMAGE, 1),
                ME.controls(CENTAUR_TOKEN, 0),
            ]),
        // Only a creature token its controller has is copied: the opponent's Centaur is not.
        Scenario::new("Vitu-Ghazi Guildmage populates only creature tokens you control")
            .battlefield(P0, FOUR_LANDS)
            .permanents(P1, &[Permanent::token(CENTAUR_TOKEN)])
            .actions(&[
                ME.activates(GUILDMAGE, 1),
                Resolve,
                ME.controls(CENTAUR_TOKEN, 0),
                THEM.controls(CENTAUR_TOKEN, 1),
            ]),
    ];
}

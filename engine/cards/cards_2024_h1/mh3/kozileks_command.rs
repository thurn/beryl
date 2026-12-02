// Generated from the card store by `just card header`: notes go below the end marker.
//! Kozilek's Command {X}{C}{C}
//! Kindred Instant — Eldrazi
//!
//! Choose two —
//! • Target player creates X 0/1 colorless Eldrazi Spawn creature tokens with "Sacrifice this
//! token: Add {C}."
//! • Target player scries X, then draws a card.
//! • Exile target creature with mana value X or less.
//! • Exile up to X target cards from graveyards.
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::ELDRAZI_SPAWN;

pub static CARD: CardDef = Printed::KozileksCommand
    .abilities(&[Ability::modal(&Modal {
        choose: 2,
        repeat: false,
        modes: &[
            Mode {
                effect: &Effect::CreateTokens {
                    player: target_player(),
                    token: &ELDRAZI_SPAWN,
                    count: Amount::X,
                },
                targets: &[TargetSpec::player()],
            },
            Mode {
                effect: &sequence(&[
                    Effect::Scry {
                        player: target_player(),
                        count: Amount::X,
                    },
                    draw(target_player(), 1),
                ]),
                targets: &[TargetSpec::player()],
            },
            Mode {
                effect: &exile(target()),
                targets: &[TargetSpec::permanent(Filter::All(&[
                    creature(),
                    Filter::ManaValueAtMostX,
                ]))],
            },
            Mode {
                effect: &exile(target()),
                targets: &[TargetSpec::up_to_x(TargetKind::GraveyardCard, Filter::Any)],
            },
        ],
    })])
    .card()
    .creating(&[&ELDRAZI_SPAWN]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[];
}

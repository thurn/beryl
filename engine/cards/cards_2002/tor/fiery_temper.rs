// Generated from the card store by `just card header`: notes go below the end marker.
//! Fiery Temper {1}{R}{R}
//! Instant
//!
//! Fiery Temper deals 3 damage to any target.
//! Madness {R} (If you discard this card, discard it into exile. When you do, cast it for its
//! madness cost or put it into your graveyard.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::FieryTemper
    .casting(&[CastingOption::Madness(mana("{R}"))])
    .abilities(&[
        Ability::spell()
            .target(&TargetSpec::any_target())
            .effect(&deal_damage_to_any_target(3)),
        Ability::madness(),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const TEMPER: &str = Card::FieryTemper;
    const THIRST: &str = Card::ThirstForDiscovery;
    const CREATURE: &str = Prop::GreenCreature;

    /// P0's library, top first: three nonland cards for Thirst for Discovery to draw, so that
    /// no basic land can be discarded to it.
    const DRAWS: &[&str] = &[Prop::Artifact, Prop::Artifact, Prop::Artifact, Card::Island];

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Fiery Temper discarded is cast for its madness cost")
            .interaction(&[THIRST])
            .battlefield(
                P0,
                &[Card::Island, Card::Island, Card::Island, Card::Mountain],
            )
            .hand(P0, &[THIRST, TEMPER])
            .library(P0, DRAWS)
            .battlefield(P1, &[CREATURE])
            .actions(&[
                ME.casts(THIRST),
                Resolve,
                ME.picks(TEMPER),
                ME.yes(),
                ME.targets(CREATURE),
                Resolve,
                ME.has(Zone::Graveyard, TEMPER, 1),
                THEM.controls(CREATURE, 0),
            ]),
        Scenario::new("Fiery Temper discarded with no red mana goes to the graveyard")
            .interaction(&[THIRST])
            .battlefield(P0, &[Card::Island, Card::Island, Card::Island])
            .hand(P0, &[THIRST, TEMPER])
            .library(
                P0,
                &[Prop::Artifact, Prop::Instant, Prop::Vanilla, Card::Island],
            )
            .battlefield(P1, &[CREATURE])
            .actions(&[
                ME.casts(THIRST),
                Resolve,
                ME.picks(TEMPER),
                ME.picks(Prop::Artifact),
                Resolve,
                ME.has(Zone::Graveyard, TEMPER, 1),
                ME.has(Zone::Exile, TEMPER, 0),
                THEM.controls(CREATURE, 1),
            ]),
        Scenario::new("Fiery Temper cast from hand for its mana cost")
            .battlefield(P0, &[Card::Mountain; 3])
            .hand(P0, &[TEMPER])
            .battlefield(P1, &[CREATURE])
            .actions(&[
                ME.casts(TEMPER),
                ME.targets(CREATURE),
                Resolve,
                ME.has(Zone::Graveyard, TEMPER, 1),
                THEM.controls(CREATURE, 0),
            ]),
        Scenario::new("Fiery Temper discarded on the opponent's turn is cast for its madness cost")
            .interaction(&[THIRST])
            .battlefield(
                P0,
                &[Card::Island, Card::Island, Card::Island, Card::Mountain],
            )
            .hand(P0, &[THIRST, TEMPER])
            .library(P0, DRAWS)
            .battlefield(P1, &[CREATURE])
            .actions(&[
                advance_to(2, TurnStep::Upkeep),
                THEM.passes(),
                ME.casts(THIRST),
                Resolve,
                ME.picks(TEMPER),
                ME.yes(),
                ME.targets(CREATURE),
                Resolve,
                ME.has(Zone::Graveyard, TEMPER, 1),
                THEM.controls(CREATURE, 0),
            ]),
    ];
}

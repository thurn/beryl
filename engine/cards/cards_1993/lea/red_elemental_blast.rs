// Generated from the card store by `just card header`: notes go below the end marker.
//! Red Elemental Blast {R}
//! Instant
//!
//! Choose one —
//! • Counter target blue spell.
//! • Destroy target blue permanent.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::RedElementalBlast
    .abilities(&[Ability::modal(&Modal {
        tiered: false,
        choose: 1,
        repeat: false,
        extra: None,
        modes: &[
            Mode::new(
                &counter(target()),
                &[TargetSpec::one(
                    TargetKind::Spell,
                    Filter::Colors(Colors::BLUE),
                )],
            ),
            Mode::new(
                &destroy(target()),
                &[TargetSpec::permanent(Filter::Colors(Colors::BLUE))],
            ),
        ],
        spree: false,
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const BLAST: &str = Card::RedElementalBlast;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Red Elemental Blast counters a blue spell")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Mountain])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P0, &[BLAST])
            .hand(P1, &[Prop::Vanilla])
            .actions(&[
                THEM.casts(Prop::Vanilla),
                ME.casts(BLAST),
                stack(0),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
        Scenario::new("Red Elemental Blast offers only destruction with an empty stack")
            .battlefield(P0, &[Card::Mountain])
            .battlefield(P1, &[Prop::Vanilla, Prop::Flier])
            .hand(P0, &[BLAST])
            .actions(&[
                ME.casts(BLAST),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
                THEM.controls(Prop::Flier, 1),
            ]),
        Scenario::new("Red Elemental Blast cannot target a nonblue spell or permanent")
            .interaction(&[Card::LightningBolt])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Mountain])
            .battlefield(P1, &[Card::Mountain, Prop::Vanilla, Prop::Flier])
            .hand(P0, &[BLAST])
            .hand(P1, &[Card::LightningBolt])
            .actions(&[
                THEM.casts(Card::LightningBolt),
                THEM.targets_player(ME),
                // The destruction mode is forced, and the blue creature is its only legal target.
                ME.casts(BLAST),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
                THEM.controls(Prop::Flier, 1),
                ME.life(17),
            ]),
    ];
}

// Generated from the card store by `just card header`: notes go below the end marker.
//! Glacial Ray {1}{R}
//! Instant — Arcane
//!
//! Glacial Ray deals 2 damage to any target.
//! Splice onto Arcane {1}{R} (As you cast an Arcane spell, you may reveal this card from your hand
//! and pay its splice cost. If you do, add this card's effects to that spell.)
// End of the generated card header.

use crate::prelude::*;

/// The spells Glacial Ray splices onto.
static ARCANE: Filter = Filter::SubtypeWord(vellum_card::SubtypeWord::new(Subtype::Arcane));

pub static CARD: CardDef = Printed::GlacialRay
    .abilities(&[
        Ability::spell()
            .target(&TargetSpec::any_target())
            .effect(&deal_damage_to_any_target(2)),
        Ability::splice_onto(&ARCANE, mana("{1}{R}")),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const RAY: &str = Card::GlacialRay;
    const BREACH: &str = Card::ThroughTheBreach;
    const BEARS: &str = Prop::GreenCreature;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Glacial Ray spliced onto Through the Breach deals its damage")
            .interaction(&[BREACH])
            .battlefield(P0, &[Card::Mountain; 7])
            .hand(P0, &[BREACH, RAY, Prop::Vanilla])
            .battlefield(P1, &[BEARS])
            .actions(&[
                ME.casts(BREACH),
                ME.picks_up_to(RAY),
                ME.targets(BEARS),
                Resolve,
                ME.done_picking(),
                THEM.controls(BEARS, 0),
                ME.has(Zone::Hand, RAY, 1),
                ME.has(Zone::Graveyard, BREACH, 1),
            ]),
        Scenario::new("Glacial Ray cannot be spliced onto itself")
            .battlefield(P0, &[Card::Mountain; 6])
            .hand(P0, &[RAY])
            .battlefield(P1, &[BEARS])
            .actions(&[
                ME.casts(RAY),
                ME.targets(BEARS),
                Resolve,
                THEM.controls(BEARS, 0),
                ME.has(Zone::Graveyard, RAY, 1),
            ]),
    ];
}

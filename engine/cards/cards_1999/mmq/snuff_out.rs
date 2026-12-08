// Generated from the card store by `just card header`: notes go below the end marker.
//! Snuff Out {3}{B}
//! Instant
//!
//! If you control a Swamp, you may pay 4 life rather than pay this spell's mana cost.
//! Destroy target nonblack creature. It can't be regenerated.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SnuffOut
    .abilities(&[Ability::spell()
        .target(&TargetSpec::permanent(Filter::All(&[
            creature(),
            Filter::Not(&Filter::Colors(Colors::BLACK)),
        ])))
        .effect(&destroy_without_regeneration(target()))])
    .casting(&[CastingOption::alternative_if(
        &exists(&permanents(Filter::All(&[
            Filter::Whose(&Players::You),
            Filter::Subtype(Subtype::Swamp),
        ]))),
        ManaCost::NONE,
        &[CostPart::Life(4)],
    )])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SNUFF_OUT: &str = Card::SnuffOut;
    const ALTERNATIVE: Action = Action::Cast {
        player: P0,
        card: SNUFF_OUT,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Snuff Out costs four life with a basic Swamp")
            .battlefield(P0, &[Card::Swamp])
            .hand(P0, &[SNUFF_OUT])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ALTERNATIVE,
                ME.life(16),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
        Scenario::new(
            "A tapped nonbasic Swamp unlocks Snuff Out and regeneration cannot save its target",
        )
        .interaction(&[Card::UndercitySewers])
        .permanents(P0, &[Permanent::new(Card::UndercitySewers).tapped()])
        .hand(P0, &[SNUFF_OUT])
        .battlefield(P1, &[Card::Plains, Prop::Vanilla, Prop::FlashCreature])
        .hand(P1, &[Prop::Regeneration])
        .actions(&[
            ALTERNATIVE,
            THEM.casts(Prop::Regeneration),
            THEM.targets(Prop::Vanilla),
            ME.life(16),
            THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
            THEM.controls(Prop::FlashCreature, 1),
        ]),
        Scenario::new("An opponent's Swamp does not unlock Snuff Out")
            .interaction(&[Card::GemstoneCaverns])
            .permanents(
                P0,
                &[Permanent::new(Card::GemstoneCaverns).counters(CounterKind::Luck, 1)],
            )
            .battlefield(P1, &[Card::Swamp, Prop::Vanilla])
            .battlefield(P0, &[Card::Island; 3])
            .hand(P0, &[SNUFF_OUT])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 2),
                ME.casts(SNUFF_OUT),
                ME.tapped(Card::GemstoneCaverns, 1),
                ME.tapped(Card::Island, 3),
                ME.life(20),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
        Scenario::new("Snuff Out can only be cast for mana at three life")
            .life(P0, 3)
            .battlefield(P0, &[Card::Swamp; 4])
            .hand(P0, &[SNUFF_OUT])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 2),
                ME.casts(SNUFF_OUT),
                ME.tapped(Card::Swamp, 4),
                ME.life(3),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
    ];
}

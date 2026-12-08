// Generated from the card store by `just card header`: notes go below the end marker.
//! Wirewood Symbiote {G}
//! Creature — Insect, 1/1
//!
//! Return an Elf you control to its owner's hand: Untap target creature. Activate only once each
//! turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WirewoodSymbiote
    .abilities(&[
        Ability::activated(Cost::of_parts(&[CostPart::return_to_hand(
            Filter::Subtype(Subtype::Elf),
        )]))
        .target(&TargetSpec::creature())
        .effect(&Effect::Untap(target()))
        .once_each_turn(),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SYMBIOTE: &str = Card::WirewoodSymbiote;
    const ELF: &str = Card::GaeasHerald;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Wirewood Symbiote returns an Elf to target an untapped creature")
            .interaction(&[ELF])
            .battlefield(P0, &[SYMBIOTE, ELF])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.activates(SYMBIOTE, 0),
                ME.targets(Prop::Vanilla),
                stack(1),
                ME.has(Zone::Hand, ELF, 1),
                ME.controls(ELF, 0),
                THEM.tapped(Prop::Vanilla, 0),
                Resolve,
                THEM.tapped(Prop::Vanilla, 0),
            ]),
        Scenario::new("Wirewood Symbiote can activate again after it is recast")
            .interaction(&[ELF, Card::TauntingElf, Card::Unsummon])
            .battlefield(P0, &[SYMBIOTE, ELF, Card::TauntingElf, Card::Forest])
            .permanents(P0, &[Permanent::new(Prop::Vanilla).tapped()])
            .battlefield(P1, &[Card::Island])
            .hand(P1, &[Card::Unsummon])
            .actions(&[
                ME.activates(SYMBIOTE, 0),
                ME.targets(Prop::Vanilla),
                ME.picks(ELF),
                Resolve,
                ME.tapped(Prop::Vanilla, 0),
                ME.deciding(DecisionKind::Priority, 1),
                ME.passes(),
                THEM.casts(Card::Unsummon),
                THEM.targets(SYMBIOTE),
                ME.has(Zone::Hand, SYMBIOTE, 1),
                ME.casts(SYMBIOTE),
                Resolve,
                ME.activates(SYMBIOTE, 0),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.has(Zone::Hand, Card::TauntingElf, 1),
            ]),
    ];
}

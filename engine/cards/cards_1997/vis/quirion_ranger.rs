// Generated from the card store by `just card header`: notes go below the end marker.
//! Quirion Ranger {G}
//! Creature — Elf Ranger, 1/1
//!
//! Return a Forest you control to its owner's hand: Untap target creature. Activate only once each
//! turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::QuirionRanger
    .abilities(&[
        Ability::activated(Cost::of_parts(&[CostPart::return_to_hand(
            Filter::Subtype(Subtype::Forest),
        )]))
        .target(&TargetSpec::creature())
        .effect(&Effect::Untap(target()))
        .once_each_turn(),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const RANGER: &str = Card::QuirionRanger;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Quirion Ranger returns Dryad Arbor before untapping a creature")
            .battlefield(P0, &[RANGER, Card::DryadArbor, Card::Plains])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.activates(RANGER, 0),
                ME.targets(Prop::Vanilla),
                stack(1),
                ME.has(Zone::Hand, Card::DryadArbor, 1),
                ME.controls(Card::DryadArbor, 0),
                THEM.tapped(Prop::Vanilla, 0),
                Resolve,
                THEM.tapped(Prop::Vanilla, 0),
            ]),
        Scenario::new("Recasting Quirion Ranger allows another activation that turn")
            .interaction(&[Card::Unsummon])
            .battlefield(P0, &[RANGER, Card::Forest, Card::DryadArbor])
            .permanents(P0, &[Permanent::new(Prop::Vanilla).tapped()])
            .battlefield(P1, &[Card::Island])
            .hand(P1, &[Card::Unsummon])
            .actions(&[
                ME.activates(RANGER, 0),
                ME.targets(Prop::Vanilla),
                ME.picks(Card::DryadArbor),
                Resolve,
                ME.tapped(Prop::Vanilla, 0),
                ME.deciding(DecisionKind::Priority, 2),
                ME.passes(),
                THEM.casts(Card::Unsummon),
                THEM.targets(RANGER),
                ME.has(Zone::Hand, RANGER, 1),
                ME.casts(RANGER),
                Resolve,
                ME.activates(RANGER, 0),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.has(Zone::Hand, Card::Forest, 1),
            ]),
    ];
}

// Generated from the card store by `just card header`: notes go below the end marker.
//! Brass Squire {3}
//! Artifact Creature — Myr, 1/3
//!
//! {T}: Attach target Equipment you control to target creature you control.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::BrassSquire
    .abilities(&[Ability::activated(Cost::TAP)
        .targeting(&[
            TargetSpec::permanent(Filter::All(&[Filter::Subtype(Subtype::Equipment), yours()])),
            TargetSpec::permanent(creature_you_control()),
        ])
        .effect(&attach(target(), nth_target(1)))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // The ability costs only {T}, and it attaches an Equipment that equips nothing.
        Scenario::new("Brass Squire attaches Leonin Scimitar to a creature")
            .battlefield(P0, &[Card::BrassSquire, Prop::Equipment, Prop::Vanilla])
            .actions(&[
                ME.activates(Card::BrassSquire, 0),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.tapped(Card::BrassSquire, 1),
                ME.pt(Prop::Vanilla, 3, 2),
                ME.pt(Card::BrassSquire, 1, 3),
            ]),
    ];
}

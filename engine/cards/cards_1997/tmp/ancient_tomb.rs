// Generated from the card store by `just card header`: notes go below the end marker.
//! Ancient Tomb
//! Land
//!
//! {T}: Add {C}{C}. This land deals 2 damage to you.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::AncientTomb
    .abilities(&[Ability::mana_then(
        Cost::TAP,
        &sequence(&[
            add_mana(you(), ManaSet::of(ManaColor::Colorless, 2)),
            deal_damage_to(you(), 2),
        ]),
    )])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const TOMB: &str = Card::AncientTomb;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("tapped for mana by hand it adds two colorless and deals 2 damage")
            .battlefield(P0, &[TOMB])
            .actions(&[
                ME.activates(TOMB, 0),
                ME.tapped(TOMB, 1),
                ME.mana(ManaColor::Colorless, 2),
                ME.life(18),
            ]),
        Scenario::new("an automatic payment taps it for a spell and it deals 2 damage")
            .interaction(&[Card::Skullclamp])
            .battlefield(P0, &[TOMB])
            .hand(P0, &[Card::Skullclamp])
            .actions(&[
                ME.casts(Card::Skullclamp),
                ME.tapped(TOMB, 1),
                ME.life(18),
                Resolve,
                ME.controls(Card::Skullclamp, 1),
            ]),
    ];
}

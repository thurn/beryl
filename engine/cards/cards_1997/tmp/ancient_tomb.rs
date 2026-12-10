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
        // Blood Moon removes the land's abilities, so it taps for {R} and deals no damage.
        Scenario::new("Ancient Tomb under Blood Moon is a Mountain that deals no damage")
            .interaction(&[Card::BloodMoon, Card::LightningBolt])
            .hand(P0, &[Card::LightningBolt])
            .battlefield(P0, &[TOMB])
            .battlefield(P1, &[Card::BloodMoon])
            .actions(&[
                ME.has_subtype(TOMB, Subtype::Mountain, true),
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                ME.tapped(TOMB, 1),
                Resolve,
                THEM.life(17),
                ME.life(20),
            ]),
        // The damage is dealt after the mana is added, and state-based actions then see 0 life.
        Scenario::new("Ancient Tomb tapped at 2 life makes its controller lose")
            .life(P0, 2)
            .hand(P0, &[Prop::Equipment])
            .battlefield(P0, &[TOMB])
            .actions(&[ME.casts(Prop::Equipment), wins(THEM)]),
        // Under Yavimaya, Cradle of Growth the Tomb is a Forest, so it taps for {G} with no
        // damage or for {C}{C} with 2: it and Abundant Countryside's {C} pay Glaring
        // Fleshraker's {2}{C} only with its {C}{C}.
        Scenario::new("Ancient Tomb's two mana pays for an Eldrazi under Yavimaya")
            .interaction(&[
                Card::AbundantCountryside,
                Card::YavimayaCradleOfGrowth,
                Card::GlaringFleshraker,
            ])
            .battlefield(P0, &[TOMB, Card::AbundantCountryside])
            .battlefield(P1, &[Card::YavimayaCradleOfGrowth])
            .hand(P0, &[Card::GlaringFleshraker])
            .actions(&[
                ME.casts(Card::GlaringFleshraker),
                ME.tapped(TOMB, 1),
                ME.tapped(Card::AbundantCountryside, 1),
                ME.mana(ManaColor::Colorless, 0),
                ME.life(18),
                Resolve,
                ME.controls(Card::GlaringFleshraker, 1),
            ]),
        // With a third land the payment needs one mana from the Tomb, and taps it for {G}
        // rather than for {C}{C}: no mana is left over and it deals no damage.
        Scenario::new("Ancient Tomb under Yavimaya taps for one green when one mana is enough")
            .interaction(&[
                Card::AbundantCountryside,
                Card::YavimayaCradleOfGrowth,
                Card::GlaringFleshraker,
            ])
            .battlefield(P0, &[TOMB, Card::AbundantCountryside, Card::Wastes])
            .battlefield(P1, &[Card::YavimayaCradleOfGrowth])
            .hand(P0, &[Card::GlaringFleshraker])
            .actions(&[
                ME.casts(Card::GlaringFleshraker),
                ME.tapped(TOMB, 1),
                ME.mana(ManaColor::Colorless, 0),
                ME.life(20),
                Resolve,
                ME.controls(Card::GlaringFleshraker, 1),
            ]),
    ];
}

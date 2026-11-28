// Generated from the card store by `just card header`: notes go below the end marker.
//! Wild Growth {G}
//! Enchantment — Aura
//!
//! Enchant land
//! Whenever enchanted land is tapped for mana, its controller adds an additional {G}.
// End of the generated card header.

use crate::prelude::*;

static EXTRA_GREEN: ManaChange = ManaChange::Adds {
    tapped: Tapped::AttachedTo,
    added: Added::Of(ManaSet::one(ManaColor::Green)),
};

pub static CARD: CardDef = Printed::WildGrowth
    .abilities(&[
        Ability::spell().target(&TargetSpec::permanent(Filter::Types(Types::LAND))),
        Ability::mana_change(&EXTRA_GREEN),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // The Temple is sacrificed to make {U}{U}, and Wild Growth adds {G} for it: that pays
        // the {1}{U}{U} of the spell exactly. The land has left the battlefield, so the Aura is
        // put into its owner's graveyard as a state-based action (CR 704.5m): "If an Aura is
        // attached to an illegal object or player, or is not attached to an object or player,
        // that Aura is put into its owner's graveyard."
        Scenario::new("Wild Growth goes to the graveyard when its land leaves the battlefield")
            .interaction(&[Card::SvyeluniteTemple])
            .battlefield(P0, &[Card::Forest, Card::SvyeluniteTemple])
            .hand(P0, &[Card::WildGrowth, Prop::Removal])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(Card::WildGrowth),
                ME.targets(Card::SvyeluniteTemple),
                Resolve,
                ME.has(Zone::Battlefield, Card::WildGrowth, 1),
                ME.casts(Prop::Removal),
                Resolve,
                THEM.has(Zone::Hand, Prop::Vanilla, 1),
                ME.has(Zone::Graveyard, Card::SvyeluniteTemple, 1),
                ME.has(Zone::Graveyard, Card::WildGrowth, 1),
                ME.mana(ManaColor::Green, 0),
                ME.mana(ManaColor::Blue, 0),
            ]),
        // The {G} comes from Wild Growth, not from an ability of the land, so Reflecting Pool,
        // which reads the mana abilities of the lands its controller controls, can make {U}
        // only (the opponent's Forest is not one of them). The Island pays {1}{G} for the first
        // creature, and the Pool cannot pay the {G} of the second, which is not offered.
        Scenario::new("Reflecting Pool cannot make the {G} that Wild Growth adds")
            .interaction(&[Card::ReflectingPool])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Island, Card::ReflectingPool])
            .hand(P0, &[Prop::GreenCreature, Prop::GreenCreature])
            .library(P0, &[Card::Island; 3])
            .battlefield(P1, &[Card::Forest])
            .hand(P1, &[Card::WildGrowth])
            .library(P1, &[Card::Island; 3])
            .actions(&[
                THEM.casts(Card::WildGrowth),
                THEM.targets(Card::Island),
                Resolve,
                advance_to(3, TurnStep::PrecombatMain),
                ME.casts(Prop::GreenCreature),
                Resolve,
                ME.controls(Prop::GreenCreature, 1),
                ME.tapped(Card::Island, 1),
                ME.tapped(Card::ReflectingPool, 0),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
    ];
}

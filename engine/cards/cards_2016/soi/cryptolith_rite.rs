// Generated from the card store by `just card header`: notes go below the end marker.
//! Cryptolith Rite {1}{G}
//! Enchantment
//!
//! Creatures you control have "{T}: Add one mana of any color."
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::CryptolithRite
    .abilities(&[Ability::static_ability(&LayerSpec {
        affected: permanents(creature_you_control()),
        condition: None,
        modifications: &[Modification::grant(0)],
    })])
    .grants(&[Ability::tap_for_mana(ManaSet::any_color(1))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 508.1a: a tapped creature cannot be declared as an attacker.
        Scenario::new("A creature tapped for mana cannot attack")
            .battlefield(P0, &[Card::CryptolithRite, Prop::Vanilla, Prop::Flier])
            .hand(P0, &[Prop::Artifact])
            .actions(&[
                ME.casts(Prop::Artifact),
                ME.tapped(Prop::Vanilla, 1),
                ME.tapped(Prop::Flier, 0),
                ME.deciding(DecisionKind::Attacker, 2),
            ]),
        // CR 302.6: a creature that has not been controlled since the turn began cannot
        // activate an ability with {T} in its cost, including a newly created token.
        Scenario::new("A new Spirit token cannot tap for Cryptolith Rite's mana")
            .interaction(&[Card::StaffOfTheStoryteller])
            .battlefield(P0, &[Card::CryptolithRite, Card::Plains, Card::Plains])
            .hand(P0, &[Card::StaffOfTheStoryteller, Prop::GreenWhiteCreature])
            .actions(&[
                ME.casts(Card::StaffOfTheStoryteller),
                Resolve,
                Resolve,
                Resolve,
                ME.controls("Spirit Token", 1),
                ME.deciding(DecisionKind::Priority, 1),
            ]),
        Scenario::new("a creature taps for white mana to cast a multicolored spell")
            .battlefield(P0, &[Card::CryptolithRite, Prop::Vanilla, Card::Forest])
            .hand(P0, &[Prop::GreenWhiteCreature])
            .actions(&[
                ME.casts(Prop::GreenWhiteCreature),
                Resolve,
                ME.tapped(Prop::Vanilla, 1),
                ME.tapped(Card::Forest, 1),
                ME.controls(Prop::GreenWhiteCreature, 1),
            ]),
    ];
}

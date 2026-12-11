// Generated from the card store by `just card header`: notes go below the end marker.
//! Psionic Gift {1}{U}
//! Enchantment — Aura
//!
//! Enchant creature
//! Enchanted creature has "{T}: This creature deals 1 damage to any target."
// End of the generated card header.

use crate::prelude::*;

/// Gives a creature a damage ability of its own, so the creature is the source of noncombat
/// damage to a player.
pub static CARD: CardDef = Printed::PsionicGift
    .abilities(&[
        Ability::spell().target(&TargetSpec::creature()),
        Ability::static_ability(&LayerSpec {
            affected: Objects::AttachedTo,
            condition: None,
            modifications: &[Modification::grant(0)],
        }),
    ])
    .grants(&[Ability::activated(Cost::TAP)
        .target(&TargetSpec::any_target())
        .effect(&deal_damage_to_any_target(1))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const GIFT: &str = Card::PsionicGift;

    pub const SCENARIOS: &[Scenario] = &[
        // The enchanted creature has the ability, and only it; tapping it is the whole cost.
        Scenario::new("Psionic Gift's creature deals 1 damage to the opponent once")
            .battlefield(
                P0,
                &[Prop::Vanilla, Prop::Flier, Card::Island, Card::Island],
            )
            .hand(P0, &[GIFT])
            .actions(&[
                ME.casts(GIFT),
                ME.targets(Prop::Vanilla),
                Resolve,
                Action::activate_granted(P0, Prop::Vanilla, 0),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(19),
                ME.can_activate(Prop::Vanilla, false),
                ME.can_activate(Prop::Flier, false),
            ]),
        Scenario::new("Psionic Gift's creature deals 1 damage to a creature")
            .battlefield(P0, &[Prop::Vanilla, Card::Island, Card::Island])
            .battlefield(P1, &[Prop::Flier])
            .hand(P0, &[GIFT])
            .actions(&[
                ME.casts(GIFT),
                ME.targets(Prop::Vanilla),
                Resolve,
                Action::activate_granted(P0, Prop::Vanilla, 0),
                ME.targets(Prop::Flier),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Flier, 1),
            ]),
    ];
}

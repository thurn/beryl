// Generated from the card store by `just card header`: notes go below the end marker.
//! Mutavault
//! Land
//!
//! {T}: Add {C}.
//! {1}: This land becomes a 2/2 creature with all creature types until end of turn. It's still a
//! land.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Mutavault
    .abilities(&[
        Ability::tap_for_mana(ManaSet::one(ManaColor::Colorless)),
        Ability::activated(Cost::mana(ManaCost::generic(1))).effect(&modify(
            this(),
            &[
                Modification::AddTypes(Types::CREATURE),
                Modification::SetBasePt(&Amount::Fixed(2), &Amount::Fixed(2)),
                Modification::AddEveryCreatureType,
            ],
            Duration::EndOfTurn,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const VAULT: &str = Card::Mutavault;

    pub const SCENARIOS: &[Scenario] = &[
        // The land is a 2/2 creature of every type until end of turn and still a land, so it
        // attacks. On the opponent's turn it is no longer a creature.
        Scenario::new("Mutavault animated attacks and is a land again next turn")
            .battlefield(P0, &[VAULT, Card::Forest])
            .actions(&[
                ME.creature(VAULT, false),
                ME.activates(VAULT, 1),
                Resolve,
                ME.tapped(Card::Forest, 1),
                ME.creature(VAULT, true),
                ME.pt(VAULT, 2, 2),
                ME.has_subtype(VAULT, Subtype::Dryad, true),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(VAULT),
                advance_to(1, TurnStep::CombatDamage),
                THEM.life(18),
                advance_to(2, TurnStep::PrecombatMain),
                ME.creature(VAULT, false),
                ME.controls(VAULT, 1),
            ]),
        // Mutavault has every creature type, so Lord of Atlantis's "other Merfolk" includes it:
        // it is a 3/3 and has islandwalk, so the opponent's Island leaves the flier unable to
        // block it.
        Scenario::new("Mutavault animated under Lord of Atlantis is a Merfolk with islandwalk")
            .interaction(&[Card::LordOfAtlantis])
            .battlefield(P0, &[VAULT, Card::LordOfAtlantis, Card::Island])
            .battlefield(P1, &[Card::Island, Prop::Flier])
            .actions(&[
                ME.has_subtype(VAULT, Subtype::Merfolk, false),
                ME.activates(VAULT, 1),
                Resolve,
                ME.has_subtype(VAULT, Subtype::Merfolk, true),
                ME.pt(VAULT, 3, 3),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(VAULT),
                ME.done_attacking(),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(17),
            ]),
        // Blood Moon's land type change is applied after the animation (layer 4, by timestamp),
        // so Mutavault becomes a Mountain, keeps the creature type and the 2/2 body the
        // animation gave it, and keeps its creature types. It loses its own abilities.
        Scenario::new("Blood Moon after Mutavault animates leaves a 2/2 creature Mountain")
            .interaction(&[Card::BloodMoon])
            .battlefield(
                P0,
                &[
                    VAULT,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                ],
            )
            .hand(P0, &[Card::BloodMoon])
            .actions(&[
                ME.activates(VAULT, 1),
                Resolve,
                ME.casts(Card::BloodMoon),
                Resolve,
                ME.has_subtype(VAULT, Subtype::Mountain, true),
                ME.creature(VAULT, true),
                ME.pt(VAULT, 2, 2),
                ME.has_subtype(VAULT, Subtype::Dryad, true),
            ]),
        // The land has been under its controller's control only since this turn, so as a
        // creature it has summoning sickness: it can't attack, though the flier can.
        Scenario::new("Mutavault animated the turn it enters can't attack")
            .hand(P0, &[VAULT])
            .battlefield(P0, &[Card::Island, Prop::Flier])
            .actions(&[
                ME.plays(VAULT),
                ME.activates(VAULT, 1),
                Resolve,
                ME.creature(VAULT, true),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.deciding(DecisionKind::Attacker, 2),
            ]),
    ];
}

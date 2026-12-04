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
        // A land that becomes a creature is held to summoning sickness if its controller has
        // not controlled it since the turn began: it cannot attack, so no attacker decision
        // is made.
        Scenario::new("Mutavault played this turn and animated cannot attack")
            .hand(P0, &[VAULT])
            .battlefield(P0, &[Card::Forest])
            .battlefield(P1, &[Prop::Flier])
            .actions(&[
                ME.plays(VAULT),
                ME.activates(VAULT, 1),
                Resolve,
                ME.creature(VAULT, true),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(20),
            ]),
        // Lord of Atlantis gives other Merfolk +1/+1 and islandwalk. The animated land has every
        // creature type, so it gets both: it is 3/3 and the flier cannot block it past the
        // Island.
        Scenario::new("Mutavault animated is a Merfolk under Lord of Atlantis")
            .interaction(&[Card::LordOfAtlantis])
            .battlefield(P0, &[VAULT, Card::Forest, Card::LordOfAtlantis])
            .battlefield(P1, &[Card::Island, Prop::Flier])
            .actions(&[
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
        // Blood Moon makes the land a Mountain. The animation changes its card types and its
        // size, not its land types, so it stays a 2/2 creature until end of turn.
        Scenario::new("Mutavault animated stays a creature when Blood Moon makes it a Mountain")
            .interaction(&[Card::BloodMoon])
            .battlefield(
                P0,
                &[VAULT, Card::Mountain, Card::Mountain, Card::Mountain, Card::Mountain],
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
            ]),
    ];
}

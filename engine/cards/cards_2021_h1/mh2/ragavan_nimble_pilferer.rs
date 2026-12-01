// Generated from the card store by `just card header`: notes go below the end marker.
//! Ragavan, Nimble Pilferer {R}
//! Legendary Creature — Monkey Pirate, 2/1
//!
//! Whenever Ragavan deals combat damage to a player, create a Treasure token and exile the top card
//! of that player's library. Until end of turn, you may cast that card.
//! Dash {1}{R} (You may cast this spell for its dash cost. If you do, it gains haste, and it's
//! returned from the battlefield to its owner's hand at the beginning of the next end step.)
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::TREASURE;

pub static CARD: CardDef = Printed::RagavanNimblePilferer
    .casting(&[CastingOption::Dash(mana("{1}{R}"))])
    .abilities(&[
        Ability::triggered(&Trigger::DEALS_COMBAT_DAMAGE_TO_A_PLAYER).effect(&sequence(&[
            create_tokens(you(), &TREASURE, 1),
            exile(top_of_library(&that_player(), 1)),
            permit_cast(you(), those(), Duration::EndOfTurn, CastTerms::PLAIN),
        ])),
        Ability::dash(),
    ])
    .card()
    .creating(&[&TREASURE]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use crate::tokens::TREASURE_TOKEN;

    const RAGAVAN: &str = Card::RagavanNimblePilferer;
    const DASH: Action = Action::Cast {
        player: P0,
        card: RAGAVAN,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Ragavan casts Fire from exile under Thalia's tax")
            .interaction(&[Card::FireIce, Card::ThaliaGuardianOfThraben])
            .battlefield(
                P0,
                &[
                    RAGAVAN,
                    Card::ThaliaGuardianOfThraben,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                ],
            )
            .library(P1, &[Card::FireIce, Card::Plains])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(RAGAVAN),
                ME.done_attacking(),
                advance_to(1, TurnStep::CombatDamage),
                Resolve,
                advance_to(1, TurnStep::PostcombatMain),
                ME.casts(Card::FireIce),
                ME.target_count(1),
                ME.targets_player(THEM),
                ME.tapped(Card::Mountain, 3),
                Resolve,
                THEM.life(16),
            ]),
        Scenario::new("Ragavan casts Ice from exile")
            .interaction(&[Card::FireIce])
            .battlefield(P0, &[RAGAVAN, Card::Island, Card::Island])
            .battlefield(P1, &[Card::Plains])
            .library(P0, &[Card::Mountain, Card::Island])
            .library(P1, &[Card::FireIce, Card::Plains])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(RAGAVAN),
                advance_to(1, TurnStep::CombatDamage),
                Resolve,
                advance_to(1, TurnStep::PostcombatMain),
                ME.casts_face(Card::FireIce, FaceIx::BACK),
                ME.targets(Card::Plains),
                Resolve,
                THEM.tapped(Card::Plains, 1),
            ]),
        Scenario::new("Dashed Ragavan returns under Humility")
            .interaction(&[Card::Humility])
            .hand(P0, &[RAGAVAN])
            .battlefield(P0, &[Card::Mountain, Card::Mountain])
            .battlefield(P1, &[Card::Humility])
            .actions(&[
                DASH,
                Resolve,
                ME.controls(RAGAVAN, 1),
                advance_to(1, TurnStep::End),
                Resolve,
                ME.has(Zone::Hand, RAGAVAN, 1),
            ]),
        Scenario::new("Dash attacks immediately and casts the damaged player's card")
            .hand(P0, &[RAGAVAN])
            .battlefield(P0, &[Card::Mountain; 2])
            .library(P0, &[Card::Island])
            .library(P1, &[Prop::Artifact, Card::Plains])
            .actions(&[
                DASH,
                ME.tapped(Card::Mountain, 2),
                stack(1),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(RAGAVAN),
                advance_to(1, TurnStep::CombatDamage),
                THEM.life(18),
                stack(1),
                Resolve,
                ME.controls(TREASURE_TOKEN, 1),
                THEM.has(Zone::Exile, Prop::Artifact, 1),
                THEM.has(Zone::Library, Card::Plains, 1),
                ME.has(Zone::Library, Card::Island, 1),
                ME.deciding(DecisionKind::Priority, 1),
                advance_to(1, TurnStep::PostcombatMain),
                ME.casts(Prop::Artifact),
                ME.controls(TREASURE_TOKEN, 0),
                Resolve,
                ME.controls(Prop::Artifact, 1),
                advance_to(1, TurnStep::End),
                stack(1),
                Resolve,
                ME.has(Zone::Hand, RAGAVAN, 1),
            ]),
        Scenario::new("A normal cast stays in play and an exiled land cannot be played")
            .interaction(&[])
            .hand(P0, &[RAGAVAN])
            .battlefield(P0, &[Card::Mountain])
            .library(P0, &[Card::Counterspell, Card::Island])
            .library(P1, &[Card::Plains, Card::Forest, Card::Plains])
            .actions(&[
                ME.casts(RAGAVAN),
                Resolve,
                advance_to(1, TurnStep::End),
                stack(0),
                ME.controls(RAGAVAN, 1),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(RAGAVAN),
                advance_to(3, TurnStep::CombatDamage),
                Resolve,
                ME.controls(TREASURE_TOKEN, 1),
                THEM.has(Zone::Exile, Card::Forest, 1),
                ME.has(Zone::Library, Card::Island, 1),
                advance_to(3, TurnStep::PostcombatMain),
                ME.deciding(DecisionKind::Priority, 1),
            ]),
        Scenario::new("A tapped Treasure cannot pay for the exiled spell")
            .interaction(&[Card::FireIce])
            .battlefield(P0, &[RAGAVAN])
            .library(P0, &[Card::Counterspell])
            .battlefield(P1, &[Card::Island; 2])
            .hand(P1, &[Card::FireIce])
            .library(P1, &[Prop::Artifact, Card::Plains, Card::Island])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                THEM.passes(),
                ME.attacks_with(RAGAVAN),
                advance_to(1, TurnStep::CombatDamage),
                Resolve,
                advance_to(1, TurnStep::PostcombatMain),
                ME.deciding(DecisionKind::Priority, 2),
                ME.passes(),
                THEM.casts_face(Card::FireIce, FaceIx::BACK),
                THEM.targets(TREASURE_TOKEN),
                advance_to(1, TurnStep::PostcombatMain),
                ME.tapped(TREASURE_TOKEN, 1),
                ME.deciding(DecisionKind::Priority, 1),
                advance_to(3, TurnStep::PrecombatMain),
                ME.tapped(TREASURE_TOKEN, 0),
                THEM.has(Zone::Exile, Prop::Artifact, 1),
                ME.deciding(DecisionKind::Priority, 1),
            ]),
        Scenario::new("Combat damage to a player with an empty library still makes Treasure")
            .battlefield(P0, &[RAGAVAN])
            .library(P0, &[Card::Island])
            .library(P1, &[])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(RAGAVAN),
                advance_to(1, TurnStep::CombatDamage),
                Resolve,
                ME.controls(TREASURE_TOKEN, 1),
                ME.has(Zone::Library, Card::Island, 1),
                THEM.has_cards(Zone::Exile, 0),
            ]),
        Scenario::new("Combat damage exiles a spell that may be cast until end of turn")
            .interaction(&[Card::Brainstorm])
            .battlefield(P0, &[RAGAVAN])
            .library(P0, &[Card::Island, Card::Mountain])
            .battlefield(P1, &[Card::Island])
            .hand(P1, &[Card::Brainstorm])
            .library(P1, &[Card::PortableHole, Card::Plains])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                THEM.passes(),
                ME.attacks_with(RAGAVAN),
                advance_to(1, TurnStep::CombatDamage),
                Resolve,
                ME.controls(TREASURE_TOKEN, 1),
                THEM.has(Zone::Exile, Card::PortableHole, 1),
                advance_to(1, TurnStep::PostcombatMain),
                ME.deciding(DecisionKind::Priority, 2),
                ME.passes(),
                THEM.deciding(DecisionKind::Priority, 2),
            ]),
    ];
}

// Generated from the card store by `just card header`: notes go below the end marker.
//! Samurai of the Pale Curtain {W}{W}
//! Creature — Fox Samurai, 2/2
//!
//! Bushido 1 (Whenever this creature blocks or becomes blocked, it gets +1/+1 until end of turn.)
//! If a permanent would be put into a graveyard, exile it instead.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SamuraiOfThePaleCurtain
    .abilities(&[
        Ability::bushido(1),
        Ability::replacing(&Replacement::put_into(
            &Filter::InZone(Zone::Battlefield),
            Zone::Graveyard,
            Zone::Exile,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    use crate::tokens::HUMAN_TOKEN;

    const SAMURAI: &str = Card::SamuraiOfThePaleCurtain;
    const SUPPLIER: &str = Card::StitchersSupplier;

    pub const SCENARIOS: &[Scenario] = &[
        // Bushido triggers when it becomes blocked, and the creature it kills goes to exile.
        Scenario::new("Samurai of the Pale Curtain blocked gets +1/+1 and exiles what it kills")
            .battlefield(P0, &[SAMURAI])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(SAMURAI),
                THEM.chooses(DecisionKind::Blocker, Prop::Vanilla),
                advance_to(1, TurnStep::DeclareBlockers),
                stack(1),
                Resolve,
                ME.pt(SAMURAI, 3, 3),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 0),
                ME.has(Zone::Battlefield, SAMURAI, 1),
            ]),
        // A creature that would die is exiled instead, so it never dies and its "when this
        // dies" trigger has nothing to see. Damn destroys the Samurai and Stitcher's Supplier
        // together, and both are exiled.
        Scenario::new("Samurai of the Pale Curtain destroyed with another creature exiles both")
            .interaction(&[Card::Damn, SUPPLIER])
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    SAMURAI,
                ],
            )
            .hand(P0, &[Card::Damn])
            .battlefield(P1, &[SUPPLIER])
            .library(
                P0,
                &[Card::Island, Card::Island, Card::Island, Card::Island],
            )
            .library(
                P1,
                &[Card::Island, Card::Island, Card::Island, Card::Island],
            )
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::Damn,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Resolve,
                stack(0),
                ME.has(Zone::Exile, SAMURAI, 1),
                THEM.has(Zone::Exile, SUPPLIER, 1),
                THEM.has_cards(Zone::Graveyard, 0),
            ]),
        // A token that would die is exiled, so it is never in a graveyard either.
        Scenario::new("Samurai of the Pale Curtain exiles a token that would die")
            .interaction(&[Card::Damn, Card::AdelineResplendentCathar])
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    SAMURAI,
                    Card::AdelineResplendentCathar,
                ],
            )
            .permanents(P0, &[Permanent::token(HUMAN_TOKEN)])
            .hand(P0, &[Card::Damn])
            .library(P1, &[Card::Island])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::Damn,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Resolve,
                ME.controls(HUMAN_TOKEN, 0),
                ME.has(Zone::Exile, SAMURAI, 1),
                // Only Damn itself, which resolved.
                ME.has_cards(Zone::Graveyard, 1),
            ]),
        // Only permanents are exiled: a discarded card and a resolved instant still go to the
        // graveyard.
        Scenario::new("Samurai of the Pale Curtain leaves discarded cards and spells alone")
            .interaction(&[Card::ThrillOfPossibility])
            .battlefield(P0, &[SAMURAI, Card::Mountain, Card::Mountain])
            .hand(P0, &[Card::ThrillOfPossibility, Prop::Vanilla])
            .library(P0, &[Card::Island, Card::Island, Card::Island])
            .actions(&[
                ME.casts(Card::ThrillOfPossibility),
                Resolve,
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                ME.has(Zone::Graveyard, Card::ThrillOfPossibility, 1),
                ME.has(Zone::Exile, Prop::Vanilla, 0),
            ]),
    ];
}

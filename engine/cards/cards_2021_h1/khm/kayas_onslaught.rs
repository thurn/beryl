// Generated from the card store by `just card header`: notes go below the end marker.
//! Kaya's Onslaught {2}{W}
//! Instant
//!
//! Target creature gets +1/+1 and gains double strike until end of turn.
//! Foretell {W} (During your turn, you may pay {2} and exile this card from your hand face down.
//! Cast it on a later turn for its foretell cost.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::KayasOnslaught
    .abilities(&[
        Ability::spell()
            .target(&TargetSpec::creature())
            .effect(&modify(
                target(),
                &[
                    Modification::ModifyPt(1, 1),
                    Modification::AddKeywords(Keywords::DOUBLE_STRIKE),
                ],
                Duration::EndOfTurn,
            )),
        Ability::foretell(),
    ])
    .casting(&[CastingOption::Foretell(mana("{W}"))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ONSLAUGHT: &str = Card::KayasOnslaught;
    const FORETOLD_CAST: Action = Action::Cast {
        player: P0,
        card: ONSLAUGHT,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        // CR 702.143a: foretold for {2} in the owner's turn, cast for {W} on a later turn during
        // combat.
        Scenario::new("Kaya's Onslaught foretold for {2} is cast for {W} on a later turn")
            .hand(P0, &[ONSLAUGHT])
            .battlefield(
                P0,
                &[Card::Plains, Card::Plains, Card::Plains, Prop::Vanilla],
            )
            .library(P0, &[Card::Island; 10])
            .library(P1, &[Card::Island; 10])
            .actions(&[
                ME.activates(ONSLAUGHT, 1),
                ME.has(Zone::Exile, ONSLAUGHT, 1),
                ME.tapped(Card::Plains, 2),
                ME.done_attacking(),
                advance_to(3, TurnStep::PrecombatMain),
                ME.passes(),
                FORETOLD_CAST,
                Resolve,
                ME.pt(Prop::Vanilla, 3, 2),
                ME.tapped(Card::Plains, 1),
                ME.passes(),
                ME.done_attacking(),
                advance_to(4, TurnStep::Upkeep),
                ME.pt(Prop::Vanilla, 2, 1),
            ]),
        // Face down in exile, the foretold card has no color (see CR 708.2), but the spell it
        // becomes is white. Black Knight, the only creature, has protection from white, so the
        // spell would have no target and is not offered: priority offers passing and the land
        // P0 drew.
        Scenario::new("A foretold spell with no creature it can target is not offered")
            .interaction(&[Card::BlackKnight])
            .hand(P0, &[ONSLAUGHT])
            .battlefield(
                P0,
                &[Card::Plains, Card::Plains, Card::Plains, Card::BlackKnight],
            )
            .library(P0, &[Card::Island; 10])
            .library(P1, &[Card::Island; 10])
            .actions(&[
                ME.activates(ONSLAUGHT, 1),
                ME.has(Zone::Exile, ONSLAUGHT, 1),
                ME.done_attacking(),
                advance_to(3, TurnStep::PrecombatMain),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
        // A foretold card cannot be cast in the turn it was foretold.
        Scenario::new("Kaya's Onslaught is not castable from exile in the turn it was foretold")
            .hand(P0, &[ONSLAUGHT, Card::Plains])
            .battlefield(P0, &[Card::Plains, Card::Plains, Card::Plains])
            .library(P0, &[Card::Island; 10])
            .library(P1, &[Card::Island; 10])
            .actions(&[
                ME.activates(ONSLAUGHT, 1),
                ME.has(Zone::Exile, ONSLAUGHT, 1),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
    ];
}

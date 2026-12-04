// Generated from the card store by `just card header`: notes go below the end marker.
//! Dread Return {2}{B}{B}
//! Sorcery
//!
//! Return target creature card from your graveyard to the battlefield.
//! Flashback—Sacrifice three creatures. (You may cast this card from your graveyard for its
//! flashback cost. Then exile it.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DreadReturn
    .abilities(&[Ability::spell()
        .target(&TargetSpec::graveyard_card(Filter::All(&[
            creature(),
            yours(),
        ])))
        .effect(&return_to_battlefield(target()))])
    .casting(&[CastingOption::Flashback {
        cost: ManaCost::generic(0),
        parts: &[CostPart::sacrifice_n(creature(), 3)],
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const RETURN: &str = Card::DreadReturn;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Dread Return returns a creature card from its controller's graveyard")
            .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::Swamp, Card::Swamp])
            .hand(P0, &[RETURN])
            .graveyard(P0, &[Prop::Flier])
            .graveyard(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(RETURN),
                Resolve,
                ME.controls(Prop::Flier, 1),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
                ME.has(Zone::Graveyard, RETURN, 1),
            ]),
        Scenario::new("Dread Return flashed back by sacrificing three creatures is exiled")
            .battlefield(
                P0,
                &[Prop::Vanilla, Prop::Vanilla, Prop::Vanilla, Prop::Flier],
            )
            .graveyard(P0, &[RETURN, Prop::GreenCreature])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: RETURN,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.picks(Prop::Vanilla),
                ME.picks(Prop::Vanilla),
                ME.picks(Prop::Vanilla),
                Resolve,
                ME.controls(Prop::GreenCreature, 1),
                ME.controls(Prop::Vanilla, 0),
                ME.controls(Prop::Flier, 1),
                ME.has(Zone::Graveyard, Prop::Vanilla, 3),
                ME.has(Zone::Exile, RETURN, 1),
                ME.has(Zone::Graveyard, RETURN, 0),
            ]),
        // The target is chosen before the sacrifices, so Griselbrand was already in the
        // graveyard and is the one that returns.
        Scenario::new("Dread Return flashed back returns Griselbrand and is exiled")
            .interaction(&[Card::Griselbrand])
            .battlefield(
                P0,
                &[Prop::Vanilla, Prop::Vanilla, Prop::Vanilla, Prop::Flier],
            )
            .graveyard(P0, &[RETURN, Card::Griselbrand])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: RETURN,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.picks(Prop::Vanilla),
                ME.picks(Prop::Vanilla),
                ME.picks(Prop::Vanilla),
                Resolve,
                ME.controls(Card::Griselbrand, 1),
                ME.has(Zone::Graveyard, Prop::Vanilla, 3),
                ME.has(Zone::Exile, RETURN, 1),
                ME.has(Zone::Graveyard, RETURN, 0),
            ]),
    ];
}

// Generated from the card store by `just card header`: notes go below the end marker.
//! Cabal Therapy {B}
//! Sorcery
//!
//! Choose a nonland card name. Target player reveals their hand and discards all cards with that
//! name.
//! Flashback—Sacrifice a creature. (You may cast this card from your graveyard for its flashback
//! cost. Then exile it.)
// End of the generated card header.

use crate::prelude::*;

const NONLAND: Filter = nonland();

pub static CARD: CardDef = Printed::CabalTherapy
    .abilities(&[Ability::spell()
        .target(&TargetSpec::player())
        .effect(&sequence(&[
            choose_name_among(you(), &NONLAND),
            reveal(hand_of(&target_player())),
            discard_cards(cards_in(
                Zone::Hand,
                &target_player(),
                Filter::HasChosenName,
            )),
        ]))])
    .casting(&[CastingOption::Flashback {
        cost: ManaCost::generic(0),
        parts: &[CostPart::sacrifice(creature())],
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const THERAPY: &str = Card::CabalTherapy;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Cabal Therapy discards every card with the chosen name")
            .battlefield(P0, &[Card::Swamp])
            .hand(P0, &[THERAPY])
            .hand(P1, &[Prop::Instant, Prop::Instant, Prop::Artifact])
            .actions(&[
                ME.casts(THERAPY),
                ME.targets_player(THEM),
                Resolve,
                ME.names(Prop::Instant),
                THEM.has(Zone::Graveyard, Prop::Instant, 2),
                THEM.has(Zone::Hand, Prop::Artifact, 1),
                ME.has(Zone::Graveyard, THERAPY, 1),
            ]),
        Scenario::new("Cabal Therapy naming a card not in the hand discards nothing")
            .battlefield(P0, &[Card::Swamp])
            .hand(P0, &[THERAPY])
            .hand(P1, &[Prop::Artifact])
            .graveyard(P1, &[Prop::Instant])
            .actions(&[
                ME.casts(THERAPY),
                ME.targets_player(THEM),
                Resolve,
                ME.names(Prop::Instant),
                THEM.has(Zone::Hand, Prop::Artifact, 1),
                THEM.has_cards(Zone::Graveyard, 1),
            ]),
        Scenario::new("Cabal Therapy flashed back by sacrificing a creature is exiled")
            .battlefield(P0, &[Prop::Vanilla, Prop::Flier])
            .graveyard(P0, &[THERAPY])
            .hand(P1, &[Prop::Instant, Prop::Artifact])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: THERAPY,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.targets_player(THEM),
                ME.picks(Prop::Vanilla),
                Resolve,
                ME.names(Prop::Instant),
                ME.controls(Prop::Vanilla, 0),
                ME.controls(Prop::Flier, 1),
                THEM.has(Zone::Graveyard, Prop::Instant, 1),
                THEM.has(Zone::Hand, Prop::Artifact, 1),
                ME.has(Zone::Exile, THERAPY, 1),
            ]),
        // The sacrificed Bloodghast goes to the graveyard, and the land played afterwards
        // returns it.
        Scenario::new("Cabal Therapy flashed back by sacrificing Bloodghast, which returns")
            .interaction(&[Card::Bloodghast])
            .battlefield(P0, &[Card::Bloodghast])
            .graveyard(P0, &[THERAPY])
            .hand(P0, &[Card::Plains])
            .hand(P1, &[Prop::Instant])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: THERAPY,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.targets_player(THEM),
                Resolve,
                ME.names(Prop::Instant),
                ME.controls(Card::Bloodghast, 0),
                ME.has(Zone::Graveyard, Card::Bloodghast, 1),
                THEM.has(Zone::Graveyard, Prop::Instant, 1),
                ME.plays(Card::Plains),
                Resolve,
                ME.yes(),
                ME.controls(Card::Bloodghast, 1),
            ]),
    ];
}

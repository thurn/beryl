// Generated from the card store by `just card header`: notes go below the end marker.
//! Reverse Engineer {3}{U}{U}
//! Sorcery
//!
//! Improvise (Your artifacts can help cast this spell. Each artifact you tap after you're done
//! activating mana abilities pays for {1}.)
//! Draw three cards.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ReverseEngineer
    .keywords(Keywords::IMPROVISE)
    .abilities(&[Ability::spell().effect(&draw(you(), 3))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ENGINEER: &str = Card::ReverseEngineer;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 110.5c keeps each permanent's status until an effect or action changes it.
        // Attacking with the equipped creature does not change the Equipment's status.
        Scenario::new("an attacking equipped creature does not tap its Equipment")
            .battlefield(P0, &[Card::Plains, Prop::Equipment, Prop::GreenCreature])
            .hand(P0, &[ENGINEER])
            .actions(&[
                ME.activates(Prop::Equipment, 1),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::GreenCreature),
                ME.tapped(Prop::GreenCreature, 1),
                ME.tapped(Prop::Equipment, 0),
                ME.has(Zone::Hand, ENGINEER, 1),
            ]),
        // CR 202.3 derives mana value from the mana cost. Improvise pays
        // part of that cost but does not change the spell's mana value of five.
        Scenario::new("improvise does not change the spell's mana value")
            .interaction(&[Card::ManaDrain])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                ],
            )
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P0, &[ENGINEER])
            .hand(P1, &[Card::ManaDrain, Card::Plains])
            .actions(&[
                ME.casts(ENGINEER),
                THEM.casts(Card::ManaDrain),
                ME.has(Zone::Graveyard, ENGINEER, 1),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.passes(),
                THEM.mana(ManaColor::Colorless, 5),
            ]),
        // CR 110.5c keeps each permanent's status until an effect or action changes it.
        // Tapping Equipment for improvise does not change its creature's status.
        Scenario::new("tapping Equipment to improvise does not tap its creature")
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Island,
                    Card::Island,
                    Prop::Equipment,
                    Prop::GreenCreature,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                ],
            )
            .hand(P0, &[ENGINEER])
            .library(P0, &[Card::Island, Card::Island, Card::Island])
            .actions(&[
                ME.activates(Prop::Equipment, 1),
                ME.targets(Prop::GreenCreature),
                Resolve,
                ME.casts(ENGINEER),
                ME.chooses(DecisionKind::ManaPayment, Prop::Equipment),
                ME.tapped(Prop::Equipment, 1),
                ME.pt(Prop::GreenCreature, 3, 3),
                ME.tapped(Prop::GreenCreature, 0),
                ME.tapped(Prop::ColorlessCreature, 2),
                Resolve,
                ME.has(Zone::Hand, Card::Island, 3),
            ]),
        // CR 702.126a taps artifacts after mana abilities are activated. Mana
        // Crypt pays two generic mana, so the other artifact must pay the third.
        Scenario::new("an artifact tapped for mana cannot also improvise")
            .interaction(&[Card::ManaCrypt])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Card::ManaCrypt,
                    Prop::ColorlessCreature,
                ],
            )
            .hand(P0, &[ENGINEER])
            .library(P0, &[Card::Island, Card::Island, Card::Island])
            .actions(&[
                ME.casts(ENGINEER),
                ME.tapped(Card::ManaCrypt, 1),
                ME.tapped(Prop::ColorlessCreature, 1),
                ME.tapped(Card::Island, 2),
                Resolve,
                ME.has(Zone::Hand, Card::Island, 3),
            ]),
        // CR 601.2f adds Thalia's increase before improvise pays generic mana
        // (CR 702.126a). Four artifacts pay {4}, and two Islands pay {U}{U}.
        Scenario::new("Thalia increases the cost before artifacts improvise")
            .interaction(&[Card::ThaliaGuardianOfThraben])
            .battlefield(
                P0,
                &[
                    Card::ThaliaGuardianOfThraben,
                    Card::Island,
                    Card::Island,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                ],
            )
            .hand(P0, &[ENGINEER])
            .library(P0, &[Card::Island, Card::Island, Card::Island])
            .actions(&[
                ME.casts(ENGINEER),
                ME.tapped(Prop::ColorlessCreature, 4),
                ME.tapped(Card::Island, 2),
                Resolve,
                ME.has(Zone::Hand, Card::Island, 3),
            ]),
        // CR 702.126a applies improvise while casting a spell. Mana Tithe's
        // payment is made during resolution, so the fourth artifact cannot pay it.
        Scenario::new("Mana Tithe cannot be paid by improvising another artifact")
            .interaction(&[Card::ManaTithe])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                ],
            )
            .battlefield(P1, &[Card::Plains])
            .hand(P0, &[ENGINEER])
            .hand(P1, &[Card::ManaTithe])
            .library(P0, &[Card::Island, Card::Island, Card::Island])
            .actions(&[
                ME.casts(ENGINEER),
                ME.tapped(Prop::ColorlessCreature, 3),
                THEM.casts(Card::ManaTithe),
                ME.has(Zone::Graveyard, ENGINEER, 1),
                ME.tapped(Prop::ColorlessCreature, 3),
                ME.has(Zone::Hand, Card::Island, 0),
            ]),
        // CR 702.126a allows any untapped artifact to pay generic mana. A
        // noncreature artifact that entered this turn can be tapped this way.
        Scenario::new("an artifact that entered this turn can improvise")
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Island,
                    Card::Island,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                ],
            )
            .hand(P0, &[Prop::Artifact, ENGINEER])
            .library(P0, &[Card::Island, Card::Island, Card::Island])
            .actions(&[
                ME.casts(Prop::Artifact),
                Resolve,
                ME.casts(ENGINEER),
                ME.chooses(DecisionKind::ManaPayment, Prop::Artifact),
                ME.tapped(Prop::Artifact, 1),
                ME.tapped(Prop::ColorlessCreature, 2),
                ME.tapped(Card::Island, 2),
                Resolve,
                ME.has(Zone::Hand, Card::Island, 3),
            ]),
        // The cost is {3}{U}{U} and only two Islands make mana. Three artifacts pay the generic
        // {3} through improvise, so the spell can be cast and draws three cards. One of
        // those cards is the land that pays for Mana Tithe on the opponent's turn.
        Scenario::new("improvise pays the generic part of the cost")
            .interaction(&[Card::ManaTithe])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                ],
            )
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island])
            .hand(P0, &[ENGINEER, Card::ManaTithe])
            .hand(P1, &[Prop::UntargetedSpell])
            .library(P0, &[Card::Island, Card::Island, Card::Plains])
            .actions(&[
                ME.casts(ENGINEER),
                ME.tapped(Prop::ColorlessCreature, 3),
                ME.tapped(Card::Island, 2),
                Resolve,
                ME.has(Zone::Hand, Card::Island, 2),
                ME.plays(Card::Plains),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.casts(Prop::UntargetedSpell),
                ME.casts(Card::ManaTithe),
                THEM.has(Zone::Graveyard, Prop::UntargetedSpell, 1),
            ]),
    ];
}

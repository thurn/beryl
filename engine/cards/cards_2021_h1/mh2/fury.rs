// Generated from the card store by `just card header`: notes go below the end marker.
//! Fury {3}{R}{R}
//! Creature — Elemental Incarnation, 3/3
//!
//! Double strike
//! When this creature enters, it deals 4 damage divided as you choose among any number of target
//! creatures and/or planeswalkers.
//! Evoke—Exile a red card from your hand.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Fury
    .keywords(Keywords::DOUBLE_STRIKE)
    .abilities(&[
        when_enters(&deal_divided(4)).target(
            &TargetSpec::permanent(Filter::AnyOf(&[
                Filter::Types(Types::CREATURE),
                Filter::Types(Types::PLANESWALKER),
            ]))
            .range(0, 4),
        ),
        Ability::evoke(),
    ])
    .casting(&[CastingOption::Evoke {
        cost: ManaCost::NONE,
        parts: &[CostPart::exile(1, Zone::Hand, Filter::Colors(Colors::RED))],
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Flickerwisp exiles evoked Fury before its sacrifice")
            .interaction(&[Card::Flickerwisp, Card::ChordOfCalling])
            .battlefield(P0, &[Card::Forest; 6])
            .hand(P0, &[Card::Fury, Card::Fury, Card::ChordOfCalling])
            .library(P0, &[Card::Flickerwisp, Card::Forest])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::Fury,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, Card::Fury),
                ME.target_count(0),
                ME.casts(Card::ChordOfCalling),
                ME.x(3),
                ME.answers(DecisionKind::ManaPayment, Pick::Done),
                Resolve,
                ME.picks_up_to(Card::Flickerwisp),
                ME.targets(Card::Fury),
                Resolve,
                Resolve,
                Resolve,
                advance_to(1, TurnStep::End),
                Resolve,
                ME.target_count(0),
                Resolve,
                ME.controls(Card::Fury, 1),
            ]),
        Scenario::new("Phantasmal Image copying evoked Fury was not evoked")
            .interaction(&[Card::PhantasmalImage, Card::ChordOfCalling])
            .battlefield(P0, &[Card::Forest; 5])
            .hand(P0, &[Card::Fury, Card::Fury, Card::ChordOfCalling])
            .library(P0, &[Card::PhantasmalImage, Card::Forest])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::Fury,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, Card::Fury),
                ME.target_count(0),
                ME.casts(Card::ChordOfCalling),
                ME.x(2),
                ME.answers(DecisionKind::ManaPayment, Pick::Done),
                Resolve,
                ME.picks_up_to(Card::PhantasmalImage),
                ME.picks_up_to(Card::Fury),
                ME.target_count(0),
                Resolve,
                Resolve,
                Resolve,
                ME.controls(Card::Fury, 1),
                ME.has(Zone::Graveyard, Card::Fury, 1),
            ]),
        Scenario::new("Fury divides damage between a creature and Jace")
            .interaction(&[])
            .battlefield(P0, &[Card::Mountain; 5])
            .hand(P0, &[Card::Fury])
            .battlefield(P1, &[Prop::Flier, Card::JaceTheMindSculptor])
            .actions(&[
                ME.casts(Card::Fury),
                Resolve,
                ME.target_count(2),
                ME.targets(Prop::Flier),
                ME.targets(Card::JaceTheMindSculptor),
                ME.answers(DecisionKind::ChooseObject, Pick::Number { n: 2 }),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Flier, 1),
                THEM.has_loyalty(Card::JaceTheMindSculptor, 1),
            ]),
        Scenario::new("Fury cast for mana can choose zero targets")
            .battlefield(P0, &[Card::Mountain; 5])
            .hand(P0, &[Card::Fury])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(Card::Fury),
                Resolve,
                ME.target_count(0),
                Resolve,
                ME.controls(Card::Fury, 1),
                THEM.controls(Prop::Vanilla, 1),
            ]),
        Scenario::new("Fury divides four damage among two creatures and a planeswalker")
            .battlefield(P0, &[Card::Mountain; 5])
            .hand(P0, &[Card::Fury])
            .battlefield(P1, &[Prop::Flier, Prop::GreenCreature, Prop::Planeswalker])
            .actions(&[
                ME.casts(Card::Fury),
                Resolve,
                ME.target_count(3),
                ME.targets(Prop::Flier),
                ME.targets(Prop::GreenCreature),
                ME.targets(Prop::Planeswalker),
                ME.answers(DecisionKind::ChooseObject, Pick::Number { n: 1 }),
                ME.answers(DecisionKind::ChooseObject, Pick::Number { n: 2 }),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Flier, 1),
                THEM.has(Zone::Graveyard, Prop::GreenCreature, 1),
                THEM.controls(Prop::Planeswalker, 1),
                THEM.has_loyalty(Prop::Planeswalker, 2),
                ME.controls(Card::Fury, 1),
            ]),
        Scenario::new("Fury evoked exiles a red card, deals four damage, and is sacrificed")
            .hand(P0, &[Card::Fury, Card::Fury])
            .battlefield(P1, &[Prop::GreenWhiteCreature])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::Fury,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.has(Zone::Exile, Card::Fury, 1),
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, Card::Fury),
                ME.target_count(1),
                ME.targets(Prop::GreenWhiteCreature),
                Resolve,
                Resolve,
                THEM.has(Zone::Graveyard, Prop::GreenWhiteCreature, 1),
                ME.has(Zone::Graveyard, Card::Fury, 1),
            ]),
        Scenario::new("Another creature entering does not trigger Fury's evoke sacrifice")
            .battlefield(P0, &[Card::Swamp; 3])
            .hand(P0, &[Card::Fury, Card::Fury, Prop::FlashCreature])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: Card::Fury,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, Card::Fury),
                ME.target_count(0),
                ME.casts(Prop::FlashCreature),
                Resolve,
                stack(2),
                Resolve,
                Resolve,
                ME.has(Zone::Graveyard, Card::Fury, 1),
            ]),
    ];
}

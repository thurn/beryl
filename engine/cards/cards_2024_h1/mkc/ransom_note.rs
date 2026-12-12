// Generated from the card store by `just card header`: notes go below the end marker.
//! Ransom Note {1}
//! Artifact — Clue
//!
//! When this artifact enters, surveil 1.
//! {2}, Sacrifice this artifact: Choose one —
//! • Cloak the top card of your library.
//! • Goad target creature.
//! • Draw a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::RansomNote
    .abilities(&[
        when_enters(&surveil(you(), 1)),
        Ability::activated_modal(
            Cost::of(ManaCost::generic(2), &[CostPart::SACRIFICE]),
            &Modal {
                tiered: false,
                choose: 1,
                repeat: false,
                extra: None,
                modes: &[
                    Mode::new(&Effect::cloak_top(&Players::You, 1), &[]),
                    Mode::new(&goad(target()), &[TargetSpec::creature()]),
                    Mode::new(&draw(you(), 1), &[]),
                ],
                spree: false,
            },
        ),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const NOTE: &str = Card::RansomNote;
    const BEARS: &str = Prop::GreenCreature;

    const fn mode(n: u8) -> Action {
        ME.answers(DecisionKind::Mode, Pick::Number { n: n as u64 })
    }

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Cloaking makes a 2/2 with ward {2} that counters an unpaid bolt")
            .interaction(&[Card::LightningBolt])
            .battlefield(P0, &[NOTE, Card::Forest, Card::Forest])
            .library(P0, &[BEARS, Card::Forest])
            .hand(P1, &[Card::LightningBolt])
            .battlefield(P1, &[Card::Mountain])
            .actions(&[
                ME.activates(NOTE, 1),
                mode(0),
                Resolve,
                ME.face_down(BEARS, 1),
                ME.pt(BEARS, 2, 2),
                ME.has(Zone::Graveyard, NOTE, 1),
                ME.passes(),
                THEM.casts(Card::LightningBolt),
                THEM.targets(BEARS),
                THEM.has(Zone::Graveyard, Card::LightningBolt, 1),
                ME.face_down(BEARS, 1),
            ]),
        Scenario::new("A cloaked creature card turns face up for its mana cost and loses ward")
            .interaction(&[Card::LightningBolt])
            .permanents(P0, &[Permanent::new(BEARS).cloaked()])
            .battlefield(P0, &[NOTE, Card::Forest, Card::Forest])
            .hand(P1, &[Card::LightningBolt])
            .battlefield(P1, &[Card::Mountain])
            .actions(&[
                Action::TurnFaceUp {
                    player: P0,
                    card: BEARS,
                },
                ME.face_down(BEARS, 0),
                THEM.casts(Card::LightningBolt),
                THEM.targets(BEARS),
                ME.has(Zone::Graveyard, BEARS, 1),
            ]),
        Scenario::new("A cloaked instant stays face down")
            .battlefield(P0, &[NOTE, Card::Island, Card::Island])
            .library(P0, &[Prop::Instant, Card::Island])
            .actions(&[
                ME.activates(NOTE, 1),
                mode(0),
                Resolve,
                ME.face_down(Prop::Instant, 1),
                ME.pt(Prop::Instant, 2, 2),
            ]),
        Scenario::new("Ransom Note goads a creature in its controller's upkeep, which must attack")
            .at(2, P1, TurnStep::Upkeep)
            .battlefield(P0, &[NOTE, Card::Forest, Card::Forest])
            .battlefield(P1, &[BEARS])
            .actions(&[
                ME.activates(NOTE, 1),
                mode(1),
                advance_to(2, TurnStep::DeclareBlockers),
                THEM.attacking(BEARS, 1),
            ]),
        Scenario::new("Ransom Note draws a card")
            .battlefield(P0, &[NOTE, Card::Forest, Card::Forest])
            .library(P0, &[BEARS, Card::Forest])
            .actions(&[
                ME.activates(NOTE, 1),
                mode(2),
                Resolve,
                ME.has(Zone::Hand, BEARS, 1),
            ]),
    ];
}

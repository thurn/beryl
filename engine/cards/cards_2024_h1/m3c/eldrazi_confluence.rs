// Generated from the card store by `just card header`: notes go below the end marker.
//! Eldrazi Confluence {2}{C}{C}
//! Instant
//!
//! Choose three. You may choose the same mode more than once.
//! • Target creature gets +3/-3 until end of turn.
//! • Exile target nonland permanent, then return it to the battlefield tapped under its owner's
//! control.
//! • Create a 1/1 colorless Eldrazi Scion creature token with "Sacrifice this token: Add {C}."
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::ELDRAZI_SCION;

pub static CARD: CardDef = Printed::EldraziConfluence
    .abilities(&[Ability::modal(&Modal {
        tiered: false,
        choose: 3,
        repeat: true,
        extra: None,
        modes: &[
            Mode::new(
                &modify(
                    target(),
                    &[Modification::ModifyPt(3, -3)],
                    Duration::EndOfTurn,
                ),
                &[TargetSpec::creature()],
            ),
            Mode::new(
                &sequence(&[
                    exile(target()),
                    put_onto_battlefield(&PutOnto {
                        objects: those(),
                        under: None,
                        tapped: true,
                        linked: false,
                        attacking: None,
                        counters: None,
                    }),
                ]),
                &[TargetSpec::permanent(nonland())],
            ),
            Mode::new(&create_tokens(you(), &ELDRAZI_SCION, 1), &[]),
        ],
        spree: false,
    })])
    .card()
    .creating(&[&ELDRAZI_SCION]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SPELL: &str = Card::EldraziConfluence;
    const SCION: &str = "Eldrazi Scion Token";

    const fn setup(name: &'static str) -> Scenario {
        Scenario::new(name)
            .interaction(&[Card::StripMine])
            .hand(P0, &[SPELL])
            .battlefield(P0, &[Card::StripMine; 4])
    }

    const fn mode(n: u8) -> Action {
        ME.answers(DecisionKind::Mode, Pick::Number { n: n as u64 })
    }

    pub const SCENARIOS: &[Scenario] = &[
        setup("Two Confluence boosts kill a six-toughness creature")
            .interaction(&[Card::StripMine, Card::SpatialContortion])
            .hand(P0, &[SPELL, Card::SpatialContortion, Card::Island])
            .battlefield(P1, &[Prop::Vanilla])
            .permanents(
                P1,
                &[Permanent::new(Prop::GreenCreature).counters(CounterKind::PlusOne, 4)],
            )
            .actions(&[
                ME.casts(SPELL),
                mode(0),
                mode(0),
                mode(2),
                ME.targets(Prop::GreenCreature),
                ME.targets(Prop::GreenCreature),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::GreenCreature, 1),
                ME.token_pt(SCION, 1, 1),
                ME.plays(Card::Island),
                ME.casts(Card::SpatialContortion),
                ME.targets(Prop::Vanilla),
                ME.controls(SCION, 0),
            ]),
        setup("Confluence returns a stolen permanent tapped to its owner")
            .interaction(&[Card::StripMine, Card::ControlMagic])
            .hand(P1, &[Card::ControlMagic])
            .battlefield(P1, &[Card::Island; 4])
            .battlefield(
                P0,
                &[
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                    Prop::GreenCreature,
                ],
            )
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Card::ControlMagic),
                Resolve,
                THEM.controls(Prop::GreenCreature, 1),
                THEM.passes(),
                ME.casts(SPELL),
                mode(1),
                mode(2),
                mode(2),
                ME.targets(Prop::GreenCreature),
                advance_to(2, TurnStep::BeginningOfCombat),
                ME.controls(Prop::GreenCreature, 1),
                ME.tapped(Prop::GreenCreature, 1),
                ME.controls(SCION, 2),
            ]),
        setup("Confluence resolves its legal modes after a target leaves")
            .hand(P1, &[Prop::Removal])
            .battlefield(
                P0,
                &[
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                    Prop::GreenCreature,
                ],
            )
            .battlefield(
                P1,
                &[Card::Island, Card::Island, Card::Island, Prop::Vanilla],
            )
            .actions(&[
                ME.casts(SPELL),
                mode(0),
                mode(1),
                mode(2),
                ME.targets(Prop::GreenCreature),
                ME.targets(Prop::Vanilla),
                THEM.casts(Prop::Removal),
                THEM.targets(Prop::GreenCreature),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.has(Zone::Hand, Prop::GreenCreature, 1),
                THEM.tapped(Prop::Vanilla, 1),
                ME.controls(SCION, 1),
            ]),
    ];
}

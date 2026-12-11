// Generated from the card store by `just card header`: notes go below the end marker.
//! Kozilek's Command {X}{C}{C}
//! Kindred Instant — Eldrazi
//!
//! Choose two —
//! • Target player creates X 0/1 colorless Eldrazi Spawn creature tokens with "Sacrifice this
//! token: Add {C}."
//! • Target player scries X, then draws a card.
//! • Exile target creature with mana value X or less.
//! • Exile up to X target cards from graveyards.
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::ELDRAZI_SPAWN;

pub static CARD: CardDef = Printed::KozileksCommand
    .abilities(&[Ability::modal(&Modal {
        tiered: false,
        choose: 2,
        repeat: false,
        extra: None,
        modes: &[
            Mode::new(
                &Effect::CreateTokens {
                    player: target_player(),
                    token: &ELDRAZI_SPAWN,
                    count: Amount::X,
                },
                &[TargetSpec::player()],
            ),
            Mode::new(
                &sequence(&[
                    Effect::Scry {
                        player: target_player(),
                        count: Amount::X,
                    },
                    draw(target_player(), 1),
                ]),
                &[TargetSpec::player()],
            ),
            Mode::new(
                &exile(target()),
                &[TargetSpec::permanent(Filter::All(&[
                    creature(),
                    Filter::ManaValueAtMostX,
                ]))],
            ),
            Mode::new(
                &exile(target()),
                &[TargetSpec::up_to_x(TargetKind::GraveyardCard, Filter::Any)],
            ),
        ],
        spree: false,
    })])
    .card()
    .creating(&[&ELDRAZI_SPAWN]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const COMMAND: &str = Card::KozileksCommand;
    const SPAWN: &str = "Eldrazi Spawn Token";

    pub const SCENARIOS: &[Scenario] = &[
        // Kozilek's Command is a colorless Eldrazi spell, so two Eldrazi Temples' restricted
        // mana pays its {2}{C}{C}. The first two modes make X Spawn and scry X, then draw.
        Scenario::new("Kozilek's Command for X=2 makes two Spawn, scries two and draws")
            .interaction(&[Card::EldraziTemple])
            .battlefield(P0, &[Card::EldraziTemple, Card::EldraziTemple])
            .hand(P0, &[COMMAND])
            .library(P0, &[Card::Plains, Card::Island, Card::Mountain])
            .actions(&[
                ME.casts(COMMAND),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                ME.x(2),
                ME.targets_player(ME),
                ME.targets_player(ME),
                ME.tapped(Card::EldraziTemple, 2),
                stack(1),
                Resolve,
                // Scry 2 over the Plains and the Island: neither goes to the bottom, and the
                // Plains stays on top.
                ME.done_picking(),
                ME.picks(Card::Plains),
                stack(0),
                ME.has(Zone::Hand, Card::Plains, 1),
                ME.token_pt(SPAWN, 0, 1),
                ME.controls(SPAWN, 2),
            ]),
        // Each Spawn is sacrificed, untapped as it is summoning sick, for one {C}: paying
        // Spatial Contortion's {1}{C} takes both.
        Scenario::new("Kozilek's Command's Spawn each sacrifice for one colorless mana")
            .interaction(&[Card::EldraziTemple, Card::SpatialContortion])
            .battlefield(P0, &[Card::EldraziTemple, Card::EldraziTemple])
            .hand(P0, &[COMMAND, Card::SpatialContortion])
            .library(P0, &[Card::Plains, Card::Island, Card::Mountain])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(COMMAND),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                ME.x(2),
                ME.targets_player(ME),
                ME.targets_player(ME),
                Resolve,
                ME.done_picking(),
                ME.picks(Card::Plains),
                ME.controls(SPAWN, 2),
                ME.casts(Card::SpatialContortion),
                ME.targets(Prop::Vanilla),
                ME.controls(SPAWN, 0),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
        // A creature with {X} in its mana cost has mana value 0 on the battlefield, whatever X
        // was, so Kozilek's Command for X=0 exiles it.
        Scenario::new("Kozilek's Command for X=0 exiles a creature with X in its cost")
            .interaction(&[Card::EldraziTemple, Card::EndlessOne])
            .battlefield(P0, &[Card::EldraziTemple])
            .hand(P0, &[COMMAND])
            .permanents(
                P1,
                &[Permanent::new(Card::EndlessOne).counters(CounterKind::PlusOne, 3)],
            )
            .actions(&[
                ME.casts(COMMAND),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 2 }),
                ME.targets_player(ME),
                Resolve,
                THEM.has(Zone::Exile, Card::EndlessOne, 1),
                THEM.controls(Card::EndlessOne, 0),
            ]),
        // Up to X cards from graveyards: both players' cards are targets, and each is exiled.
        Scenario::new("Kozilek's Command for X=2 exiles up to two cards from graveyards")
            .interaction(&[Card::EldraziTemple])
            .battlefield(P0, &[Card::EldraziTemple, Card::EldraziTemple])
            .hand(P0, &[COMMAND])
            .graveyard(P0, &[Prop::Vanilla])
            .graveyard(P1, &[Prop::Flier, Prop::Artifact])
            .actions(&[
                ME.casts(COMMAND),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
                ME.answers(DecisionKind::Mode, Pick::Number { n: 3 }),
                ME.x(2),
                ME.targets_player(ME),
                ME.target_count(2),
                ME.targets(Prop::Flier),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.controls(SPAWN, 2),
                THEM.has(Zone::Exile, Prop::Flier, 1),
                ME.has(Zone::Exile, Prop::Vanilla, 1),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
            ]),
        // Kindred is a card type of its own: Kozilek's Command in a graveyard counts as kindred and
        // as instant, so a Tarmogoyf sees two card types and is a 2/3.
        Scenario::new("Kozilek's Command in a graveyard counts as kindred and instant")
            .interaction(&[Card::Tarmogoyf])
            .graveyard(P0, &[COMMAND])
            .battlefield(P0, &[Card::Tarmogoyf])
            .actions(&[ME.pt(Card::Tarmogoyf, 2, 3)]),
    ];
}

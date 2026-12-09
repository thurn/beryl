// Generated from the card store by `just card header`: notes go below the end marker.
//! Icetill Explorer {2}{G}{G}
//! Creature — Insect Scout, 2/4
//!
//! You may play an additional land on each of your turns.
//! You may play lands from your graveyard.
//! Landfall — Whenever a land you control enters, mill a card.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::IcetillExplorer
    .abilities(&[
        Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::ExtraLandPlays(1),
            when: When::AsUsual,
        }),
        Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::PlayLandsFrom(Zone::Graveyard),
            when: When::AsUsual,
        }),
        Ability::triggered(&Trigger::of(
            TriggerEvent::Enters,
            vellum_card::Subject::A(Filter::All(&[land(), yours()])),
        ))
        .landfall()
        .effect(&mill(you(), 1)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const EXPLORER: &str = Card::IcetillExplorer;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Exploration and Icetill Explorer allow three land plays")
            .interaction(&[Card::Exploration])
            .battlefield(P0, &[EXPLORER, Card::Exploration])
            .hand(P0, &[Card::Forest; 4])
            .library(P0, &[Card::Island; 4])
            .actions(&[
                ME.plays(Card::Forest),
                Resolve,
                ME.plays(Card::Forest),
                Resolve,
                ME.plays(Card::Forest),
                Resolve,
                ME.controls(Card::Forest, 3),
                ME.has(Zone::Graveyard, Card::Island, 3),
                ME.deciding(DecisionKind::Priority, 1),
            ]),
        Scenario::new("Replaying Wasteland from the graveyard mills one card each time")
            .interaction(&[Card::Wasteland])
            .battlefield(P0, &[EXPLORER])
            .battlefield(P1, &[Prop::NonbasicLand])
            .graveyard(P0, &[Card::Wasteland])
            .library(P0, &[Card::Island, Card::Forest, Card::Plains])
            .actions(&[
                ME.plays(Card::Wasteland),
                Resolve,
                ME.has(Zone::Graveyard, Card::Island, 1),
                ME.has(Zone::Graveyard, Card::Forest, 0),
                ME.activates(Card::Wasteland, 1),
                ME.targets(Prop::NonbasicLand),
                Resolve,
                ME.plays(Card::Wasteland),
                Resolve,
                ME.controls(Card::Wasteland, 1),
                ME.has(Zone::Graveyard, Card::Forest, 1),
                ME.has(Zone::Graveyard, Card::Plains, 0),
            ]),
        Scenario::new("An opponent neither plays graveyard lands nor causes landfall")
            .battlefield(P0, &[EXPLORER])
            .hand(P1, &[Card::Forest])
            .graveyard(P1, &[Card::Plains])
            .actions(&[
                ME.done_attacking(),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.deciding(DecisionKind::Priority, 3),
                THEM.plays(Card::Island),
                advance_to(2, TurnStep::PrecombatMain),
                stack(0),
                THEM.deciding(DecisionKind::Priority, 1),
                ME.has_cards(Zone::Graveyard, 0),
                THEM.has(Zone::Graveyard, Card::Plains, 1),
                THEM.has(Zone::Hand, Card::Forest, 1),
            ]),
        Scenario::new("Removing the Explorer ends permission to play a graveyard land")
            .battlefield(P0, &[EXPLORER, Card::Plains])
            .hand(P0, &[Prop::Sorcery, Card::Forest])
            .graveyard(P0, &[Card::Island])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 4),
                ME.casts(Prop::Sorcery),
                Resolve,
                ME.controls(EXPLORER, 0),
                ME.deciding(DecisionKind::Priority, 2),
                ME.plays(Card::Forest),
                ME.has(Zone::Graveyard, Card::Island, 1),
            ]),
        Scenario::new("A land in the graveyard can be played but cannot be cycled")
            .interaction(&[Card::LonelySandbar])
            .battlefield(P0, &[EXPLORER, Card::Island])
            .graveyard(P0, &[Card::LonelySandbar])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 2),
                ME.plays(Card::LonelySandbar),
                Resolve,
                ME.controls(Card::LonelySandbar, 1),
                ME.has(Zone::Graveyard, Card::Island, 1),
            ]),
        Scenario::new("Graveyard lands cannot be played while a landfall trigger is on the stack")
            .battlefield(P0, &[EXPLORER])
            .hand(P0, &[Card::Forest])
            .graveyard(P0, &[Card::Plains])
            .library(P0, &[Card::Island; 2])
            .actions(&[
                ME.plays(Card::Forest),
                stack(1),
                ME.deciding(DecisionKind::Priority, 1),
                Resolve,
                ME.plays(Card::Plains),
                Resolve,
                ME.controls(Card::Plains, 1),
            ]),
    ];
}

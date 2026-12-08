// Generated from the card store by `just card header`: notes go below the end marker.
//! Grafdigger's Cage {1}
//! Artifact
//!
//! Creature cards in graveyards and libraries can't enter the battlefield.
//! Players can't cast spells from graveyards or libraries.
// End of the generated card header.

use crate::prelude::*;

const ZONES: ZoneSet = ZoneSet::GRAVEYARD.union(ZoneSet::of(Zone::Library));

pub static CARD: CardDef = Printed::GrafdiggersCage
    .abilities(&[
        Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::EnterFromZone {
                objects: creature(),
                from: ZONES,
            },
            when: When::Never,
        }),
        Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::CastFromZone {
                zones: ZONES,
                spells: Filter::Any,
            },
            when: When::Never,
        }),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CAGE: &str = Card::GrafdiggersCage;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Grafdigger's Cage allows casting a card exiled from a library")
            .interaction(&[Card::RagavanNimblePilferer])
            .battlefield(P0, &[CAGE, Card::RagavanNimblePilferer])
            .library(P1, &[Prop::Artifact, Card::Plains])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Card::RagavanNimblePilferer),
                advance_to(1, TurnStep::CombatDamage),
                Resolve,
                THEM.has(Zone::Exile, Prop::Artifact, 1),
                advance_to(1, TurnStep::PostcombatMain),
                ME.casts(Prop::Artifact),
                Resolve,
                ME.controls(Prop::Artifact, 1),
            ]),
        Scenario::new("Grafdigger's Cage allows a basic land to be played from a graveyard")
            .interaction(&[Card::CrucibleOfWorlds])
            .battlefield(P0, &[Card::CrucibleOfWorlds])
            .battlefield(P1, &[CAGE])
            .graveyard(P0, &[Card::Forest])
            .actions(&[
                ME.plays(Card::Forest),
                ME.controls(Card::Forest, 1),
                ME.has(Zone::Graveyard, Card::Forest, 0),
            ]),
        Scenario::new("Grafdigger's Cage puts both manifest dread cards into the graveyard")
            .interaction(&[Card::AbhorrentOculus])
            .at(1, P0, TurnStep::PostcombatMain)
            .battlefield(P0, &[Card::AbhorrentOculus])
            .battlefield(P1, &[CAGE])
            .library(P0, &[Card::Plains, Prop::Artifact, Card::Island])
            .hand(P1, &[Card::Forest])
            .actions(&[
                advance_to(2, TurnStep::Upkeep),
                Resolve,
                ME.has(Zone::Graveyard, Card::Plains, 1),
                ME.has(Zone::Graveyard, Prop::Artifact, 1),
                ME.has_cards(Zone::Battlefield, 1),
                ME.library_top(&[Card::Island]),
            ]),
        Scenario::new("Grafdigger's Cage prevents manifesting the only card in the library")
            .interaction(&[Card::AbhorrentOculus])
            .at(1, P0, TurnStep::PostcombatMain)
            .battlefield(P0, &[Card::AbhorrentOculus])
            .battlefield(P1, &[CAGE])
            .library(P0, &[Card::Plains])
            .hand(P1, &[Card::Forest])
            .actions(&[
                advance_to(2, TurnStep::Upkeep),
                Resolve,
                ME.has(Zone::Graveyard, Card::Plains, 1),
                ME.has_cards(Zone::Battlefield, 1),
            ]),
        Scenario::new("Grafdigger's Cage prevents escape until it leaves the battlefield")
            .interaction(&[Card::Naturalize, Card::UnderworldBreach])
            .battlefield(
                P0,
                &[
                    Card::UnderworldBreach,
                    Card::Forest,
                    Card::Forest,
                    Card::Island,
                    Card::Island,
                ],
            )
            .battlefield(P1, &[CAGE])
            .hand(P0, &[Card::Naturalize, Card::Plains])
            .graveyard(
                P0,
                &[Prop::Vanilla, Card::Plains, Card::Plains, Card::Plains],
            )
            .actions(&[
                Action::assert(Assertion::CastAvailable {
                    player: P0,
                    zone: Zone::Graveyard,
                    card: Prop::Vanilla,
                    available: false,
                }),
                ME.casts(Card::Naturalize),
                ME.targets(CAGE),
                Resolve,
                Action::assert(Assertion::CastAvailable {
                    player: P0,
                    zone: Zone::Graveyard,
                    card: Prop::Vanilla,
                    available: true,
                }),
            ]),
    ];
}

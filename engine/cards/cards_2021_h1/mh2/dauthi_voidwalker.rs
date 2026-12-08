// Generated from the card store by `just card header`: notes go below the end marker.
//! Dauthi Voidwalker {B}{B}
//! Creature — Dauthi Rogue, 3/2
//!
//! Shadow (This creature can block or be blocked by only creatures with shadow.)
//! If a card would be put into an opponent's graveyard from anywhere, instead exile it with a void
//! counter on it.
//! {T}, Sacrifice this creature: Choose an exiled card an opponent owns with a void counter on it.
//! You may play it this turn without paying its mana cost.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DauthiVoidwalker
    .keywords(Keywords::SHADOW)
    .abilities(&[
        Ability::replacing(&Replacement::put_into_with_counter(
            &Filter::All(&[
                Filter::Owned(&Players::EachOpponent),
                Filter::Not(&Filter::Token),
            ]),
            Zone::Graveyard,
            Zone::Exile,
            CounterKind::Void,
        )),
        Ability::activated(Cost::of_parts(&[CostPart::TAP, CostPart::SACRIFICE])).effect(
            &sequence(&[
                choose(
                    you(),
                    Objects::All {
                        zone: Zone::Exile,
                        filter: Filter::All(&[
                            Filter::Owned(&Players::EachOpponent),
                            Filter::WithCounter(CounterKind::Void),
                        ]),
                    },
                    Prompt::new(Purpose::Choose).most(1),
                ),
                permit_cast(
                    you(),
                    those(),
                    Duration::EndOfTurn,
                    CastTerms::PLAIN.played().free(),
                ),
            ]),
        ),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const VOIDWALKER: &str = Card::DauthiVoidwalker;

    const fn dimir_mill(
        partners: &'static [&'static str],
        library: &'static [&'static str],
    ) -> Scenario {
        Scenario::setup()
            .interaction(partners)
            .battlefield(P0, &[VOIDWALKER])
            .battlefield(P1, &[Card::Swamp])
            .hand(P1, &[Card::DarkMatterManipulator])
            .library(P1, library)
            .library(
                P0,
                &[
                    Card::Swamp,
                    Card::Island,
                    Card::Forest,
                    Card::Plains,
                    Card::Swamp,
                ],
            )
            .at(2, P1, TurnStep::PrecombatMain)
    }

    pub const SCENARIOS: &[Scenario] = &[
        dimir_mill(
            &[Card::DarkMatterManipulator, Card::Brainstorm],
            &[Card::Brainstorm, Card::Island, Card::Swamp, Card::Forest],
        )
        .titled("Voidwalker casts a milled Brainstorm without blue mana")
        .actions(&[
            THEM.casts(Card::DarkMatterManipulator),
            Resolve,
            Resolve,
            THEM.has(Zone::Exile, Card::Brainstorm, 1),
            advance_to(3, TurnStep::PrecombatMain),
            ME.activates(VOIDWALKER, 1),
            Resolve,
            ME.picks(Card::Brainstorm),
            ME.casts(Card::Brainstorm),
            Resolve,
            ME.picks(Card::Swamp),
            ME.picks(Card::Island),
            ME.has_cards(Zone::Hand, 2),
        ]),
        dimir_mill(
            &[Card::DarkMatterManipulator, Card::MistyRainforest],
            &[
                Card::MistyRainforest,
                Card::Island,
                Card::Swamp,
                Card::Forest,
            ],
        )
        .titled("Voidwalker lets its controller play a milled Misty Rainforest")
        .actions(&[
            THEM.casts(Card::DarkMatterManipulator),
            Resolve,
            Resolve,
            THEM.has(Zone::Exile, Card::MistyRainforest, 1),
            advance_to(3, TurnStep::PrecombatMain),
            ME.activates(VOIDWALKER, 1),
            Resolve,
            ME.picks(Card::MistyRainforest),
            ME.plays(Card::MistyRainforest),
            ME.controls(Card::MistyRainforest, 1),
        ]),
        Scenario::new("An opposing Orc Army still dies under Voidwalker")
            .interaction(&[
                Card::OrcishBowmasters,
                Card::BloodArtist,
                Card::VillageRites,
            ])
            .battlefield(P0, &[VOIDWALKER, Card::BloodArtist])
            .battlefield(P1, &[Card::Swamp; 3])
            .hand(P1, &[Card::OrcishBowmasters, Card::VillageRites])
            .library(P1, &[Card::Swamp; 4])
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Card::OrcishBowmasters),
                Resolve,
                THEM.targets_player(ME),
                Resolve,
                THEM.casts(Card::VillageRites),
                THEM.chooses(DecisionKind::ChooseObject, "Orc Army Token"),
                ME.targets_player(THEM),
                Resolve,
                Resolve,
                THEM.controls("Orc Army Token", 0),
                THEM.life(19),
                ME.life(20),
            ]),
        Scenario::new("Voidwalker casts a milled Force of Will without mana or a pitch card")
            .interaction(&[
                Card::DarkMatterManipulator,
                Card::ForceOfWill,
                Card::Brainstorm,
            ])
            .battlefield(P0, &[VOIDWALKER])
            .battlefield(P1, &[Card::Swamp, Card::Island])
            .hand(P1, &[Card::DarkMatterManipulator, Card::Brainstorm])
            .library(
                P1,
                &[Card::ForceOfWill, Card::Island, Card::Island, Card::Island],
            )
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Card::DarkMatterManipulator),
                Resolve,
                Resolve,
                THEM.has(Zone::Exile, Card::ForceOfWill, 1),
                THEM.casts(Card::Brainstorm),
                ME.activates(VOIDWALKER, 1),
                Resolve,
                ME.picks(Card::ForceOfWill),
                ME.casts(Card::ForceOfWill),
                THEM.has(Zone::Graveyard, Card::Brainstorm, 1),
                THEM.has(Zone::Graveyard, Card::ForceOfWill, 1),
                ME.life(20),
            ]),
        Scenario::new("Voidwalker exiles a destroyed creature and casts it for free")
            .interaction(&[Card::GetLost])
            .battlefield(P0, &[VOIDWALKER, Card::Plains, Card::Plains])
            .hand(P0, &[Card::GetLost])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(Card::GetLost),
                ME.targets(Prop::Vanilla),
                Resolve,
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                THEM.has(Zone::Graveyard, Prop::Vanilla, 0),
                ME.activates(VOIDWALKER, 1),
                Resolve,
                ME.casts(Prop::Vanilla),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
            ]),
        Scenario::new("Voidwalker can be sacrificed with no eligible exiled card")
            .battlefield(P0, &[VOIDWALKER])
            .actions(&[
                ME.activates(VOIDWALKER, 1),
                Resolve,
                ME.has(Zone::Graveyard, VOIDWALKER, 1),
            ]),
        Scenario::new("An opposing token still dies under Voidwalker")
            .interaction(&[Card::BloodArtist, Card::NestInvader])
            .battlefield(P0, &[VOIDWALKER, Card::BloodArtist])
            .battlefield(P1, &[Card::Forest; 2])
            .hand(P1, &[Card::NestInvader, Prop::Equipment])
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Card::NestInvader),
                Resolve,
                Resolve,
                THEM.casts(Prop::Equipment),
                ME.targets_player(THEM),
                Resolve,
                Resolve,
                THEM.life(19),
                ME.life(21),
            ]),
        Scenario::new("A discarded land still triggers Megrim and Voidwalker can play it")
            .interaction(&[Card::Megrim, Card::ThrillOfPossibility])
            .battlefield(P0, &[VOIDWALKER, Card::Megrim])
            .battlefield(P1, &[Card::Mountain; 2])
            .hand(P1, &[Card::ThrillOfPossibility, Card::Swamp])
            .library(P1, &[Card::Plains; 4])
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Card::ThrillOfPossibility),
                Resolve,
                THEM.life(18),
                Resolve,
                THEM.has(Zone::Exile, Card::Swamp, 1),
                THEM.has(Zone::Exile, Card::ThrillOfPossibility, 1),
                advance_to(3, TurnStep::PrecombatMain),
                ME.activates(VOIDWALKER, 1),
                Resolve,
                ME.picks(Card::Swamp),
                ME.plays(Card::Swamp),
                ME.controls(Card::Swamp, 1),
            ]),
        Scenario::new("Voidwalker casts a milled Endless One with X equal to zero")
            .interaction(&[Card::DarkMatterManipulator, Card::EndlessOne])
            .battlefield(P0, &[VOIDWALKER, Card::Island])
            .battlefield(P1, &[Card::Swamp])
            .hand(P1, &[Card::DarkMatterManipulator])
            .library(
                P1,
                &[Card::EndlessOne, Card::Island, Card::Island, Card::Island],
            )
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Card::DarkMatterManipulator),
                Resolve,
                Resolve,
                THEM.has(Zone::Exile, Card::EndlessOne, 1),
                THEM.has(Zone::Exile, Card::Island, 2),
                THEM.has_cards(Zone::Graveyard, 0),
                advance_to(3, TurnStep::PrecombatMain),
                ME.activates(VOIDWALKER, 1),
                Resolve,
                ME.picks(Card::EndlessOne),
                ME.casts(Card::EndlessOne),
                Resolve,
                ME.controls(Card::EndlessOne, 0),
                THEM.has(Zone::Graveyard, Card::EndlessOne, 1),
            ]),
        Scenario::new(
            "The owner may choose Rest in Peace to exile a creature without a void counter",
        )
        .interaction(&[Card::GetLost, Card::RestInPeace])
        .battlefield(
            P0,
            &[VOIDWALKER, Card::RestInPeace, Card::Plains, Card::Plains],
        )
        .hand(P0, &[Card::GetLost])
        .battlefield(P1, &[Prop::Vanilla])
        .actions(&[
            ME.casts(Card::GetLost),
            ME.targets(Prop::Vanilla),
            Resolve,
            THEM.chooses(DecisionKind::ChooseObject, Card::RestInPeace),
            THEM.has(Zone::Exile, Prop::Vanilla, 1),
            ME.activates(VOIDWALKER, 1),
            Resolve,
            THEM.has(Zone::Exile, Prop::Vanilla, 1),
            ME.deciding(DecisionKind::Priority, 1),
        ]),
        Scenario::new("Voidwalker waives Village Rites' mana cost and still requires a sacrifice")
            .interaction(&[Card::VillageRites])
            .battlefield(P0, &[VOIDWALKER, Prop::Vanilla])
            .battlefield(P1, &[Card::Swamp, Prop::Vanilla])
            .hand(P1, &[Card::VillageRites])
            .library(P0, &[Card::Island; 5])
            .library(P1, &[Card::Forest; 4])
            .at(2, P1, TurnStep::PrecombatMain)
            .actions(&[
                THEM.casts(Card::VillageRites),
                Resolve,
                THEM.has(Zone::Exile, Card::VillageRites, 1),
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                advance_to(3, TurnStep::PrecombatMain),
                ME.activates(VOIDWALKER, 1),
                Resolve,
                ME.picks(Card::VillageRites),
                ME.casts(Card::VillageRites),
                Resolve,
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                ME.has(Zone::Hand, Card::Island, 3),
            ]),
        Scenario::new("Voidwalker attacks past a creature without shadow")
            .battlefield(P0, &[VOIDWALKER])
            .battlefield(P1, &[Prop::Vanilla])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(VOIDWALKER),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(17),
            ]),
        Scenario::new("Voidwalker cannot block a creature without shadow")
            .battlefield(P0, &[Prop::Vanilla])
            .permanents(P1, &[Permanent::new(VOIDWALKER).sick()])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                advance_to(1, TurnStep::PostcombatMain),
                THEM.life(18),
            ]),
        Scenario::new("A flying copy of Voidwalker evades blockers with only one evasion ability")
            .interaction(&[Card::Mockingbird])
            .battlefield(P0, &[Card::Island; 2])
            .battlefield(P1, &[VOIDWALKER, Prop::Flier])
            .hand(P0, &[Card::Mockingbird])
            .library(P0, &[Card::Island; 3])
            .library(P1, &[Card::Swamp; 3])
            .actions(&[
                ME.casts(Card::Mockingbird),
                ME.answers(DecisionKind::X, Pick::Number { n: 1 }),
                Resolve,
                ME.picks_up_to(VOIDWALKER),
                ME.controls(VOIDWALKER, 1),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.done_attacking(),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                THEM.passes(),
                ME.attacks_with(VOIDWALKER),
                advance_to(3, TurnStep::PostcombatMain),
                THEM.life(17),
            ]),
    ];
}

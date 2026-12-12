// Generated from the card store by `just card header`: notes go below the end marker.
//! Caves of Chaos Adventurer {3}{R}
//! Creature — Human Barbarian, 5/3
//!
//! Trample
//! When this creature enters, you take the initiative.
//! Whenever this creature attacks, exile the top card of your library. If you've completed a
//! dungeon, you may play that card this turn without paying its mana cost. Otherwise, you may play
//! that card this turn.
// End of the generated card header.

use crate::prelude::*;

/// The condition is read as the card is exiled, so a dungeon completed later in the turn
/// does not make the play free.
pub static CARD: CardDef = Printed::CavesOfChaosAdventurer
    .keywords(Keywords::TRAMPLE)
    .abilities(&[
        Ability::triggered(&Trigger::ENTERS).effect(&take_initiative(you())),
        Ability::triggered(&Trigger::ATTACKS).effect(&sequence(&[
            exile(top_of_library(&you(), 1)),
            if_else(
                Condition::CompletedDungeon(Players::You),
                &permit_cast(
                    you(),
                    those(),
                    Duration::EndOfTurn,
                    CastTerms::PLAIN.played().free().worded_this_turn(),
                ),
                &permit_cast(
                    you(),
                    those(),
                    Duration::EndOfTurn,
                    CastTerms::PLAIN.played().worded_this_turn(),
                ),
            ),
        ])),
    ])
    .card()
    .creating(&[
        &crate::designations::THE_INITIATIVE,
        &crate::tclb::undercity::CARD,
    ]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use crate::tclb::undercity::scenarios as undercity;
    use crate::tokens::TREASURE_TOKEN;

    const ADVENTURER: &str = Card::CavesOfChaosAdventurer;

    /// The library holds a land to find, then two copies of one spell: the search shuffles the
    /// library, and the copies make the card the attack exiles known whichever way it falls.
    /// The spell costs {W}, and nothing the Adventurer's controller has makes white mana.
    const NOT_COMPLETED: Scenario =
        Scenario::new("attacking before completing a dungeon exiles a card that must be paid for")
            .hand(P0, &[ADVENTURER])
            .battlefield(P0, &[Card::Mountain; 4])
            .library(P0, &[Card::Forest, Prop::Sorcery, Prop::Sorcery])
            .library(P1, &[Card::Island; 8])
            .actions(&[
                ME.casts(ADVENTURER),
                Resolve,
                Resolve,
                Resolve,
                Resolve,
                ME.picks_up_to(Card::Forest),
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                ME.answers(DecisionKind::Mode, Pick::Number { n: 2 }),
                Resolve,
                ME.done_picking(),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(ADVENTURER),
                Resolve,
                ME.has(Zone::Exile, Prop::Sorcery, 1),
                advance_to(3, TurnStep::PostcombatMain),
                // Only passing and playing the land found by Secret Entrance: the exiled spell costs {W}.
                ME.deciding(DecisionKind::Priority, 2),
            ]);

    /// The Throne of the Dead Three completes the dungeon on the fifth turn's upkeep, and the
    /// attack that turn exiles a spell that can then be played without paying {W}. Every card
    /// of the library but the land is the same spell, because the search shuffles the library
    /// and nothing else is then known about the top card.
    const COMPLETED: Scenario = Scenario::new(
        "attacking after completing a dungeon exiles a card that may be played for free",
    )
    .hand(P0, &[ADVENTURER])
    .battlefield(P0, &[Card::Mountain; 4])
    .library(
        P0,
        &[
            Card::Forest,
            Prop::Sorcery,
            Prop::Sorcery,
            Prop::Sorcery,
            Prop::Sorcery,
            Prop::Sorcery,
            Prop::Sorcery,
            Prop::Sorcery,
            Prop::Sorcery,
            Prop::Sorcery,
            Prop::Sorcery,
        ],
    )
    .library(P1, &[Card::Island; 8])
    .actions(&[
        ME.casts(ADVENTURER),
        Resolve,
        Resolve,
        Resolve,
        Resolve,
        ME.picks_up_to(Card::Forest),
        advance_to(3, TurnStep::Upkeep),
        Resolve,
        ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
        advance_to(3, TurnStep::BeginningOfCombat),
        ME.passes(),
        ME.done_attacking(),
        advance_to(5, TurnStep::Upkeep),
        Resolve,
        ME.answers(DecisionKind::Mode, Pick::Number { n: 3 }),
        ME.targets_player(THEM),
        Resolve,
        advance_to(5, TurnStep::BeginningOfCombat),
        ME.passes(),
        ME.done_attacking(),
        advance_to(7, TurnStep::Upkeep),
        Resolve,
        Resolve,
        advance_to(7, TurnStep::BeginningOfCombat),
        ME.passes(),
        ME.done_attacking(),
        advance_to(9, TurnStep::Upkeep),
        Resolve,
        Resolve,
        advance_to(9, TurnStep::BeginningOfCombat),
        ME.passes(),
        ME.attacks_with(ADVENTURER),
        stack(1),
        Resolve,
        ME.has(Zone::Exile, Prop::Sorcery, 1),
        advance_to(9, TurnStep::PostcombatMain),
        ME.casts(Prop::Sorcery),
        Resolve,
        ME.life(23),
    ]);

    /// The opponent's creature deals combat damage to the player with the initiative, so the
    /// opponent takes it and ventures into the Undercity themselves.
    const TAKEN_IN_COMBAT: Scenario =
        Scenario::new("combat damage to the player with the initiative takes it")
            .hand(P0, &[ADVENTURER])
            .battlefield(P0, &[Card::Mountain; 4])
            .library(P0, &[Card::Forest, Card::Island])
            .battlefield(P1, &[Prop::Vanilla])
            .library(P1, &[Card::Island, Card::Forest, Card::Island])
            .actions(&[
                ME.casts(ADVENTURER),
                Resolve,
                Resolve,
                Resolve,
                Resolve,
                ME.picks_up_to(Card::Forest),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                THEM.attacks_with(Prop::Vanilla),
                ME.answers(DecisionKind::Blocker, Pick::Done),
                advance_to(2, TurnStep::CombatDamage),
                stack(1),
                Resolve,
                Resolve,
                Resolve,
                THEM.picks_up_to(Card::Forest),
                THEM.has(Zone::Hand, Card::Forest, 1),
            ]);

    /// Ragavan, Nimble Pilferer is the opponent's creature that deals combat damage to the
    /// player with the initiative. Its controller takes the initiative and ventures into
    /// the Undercity, and Ragavan's own trigger makes a Treasure and exiles the top card
    /// of the damaged player's library.
    const RAGAVAN_HITS: Scenario = Scenario::new(
        "Ragavan dealing combat damage to the player with the initiative takes it and ventures",
    )
    .interaction(&[Card::RagavanNimblePilferer])
    .hand(P0, &[ADVENTURER])
    .battlefield(P0, &[Card::Mountain; 4])
    .library(P0, &[Card::Forest, Card::Island])
    .battlefield(P1, &[Card::RagavanNimblePilferer])
    .library(P1, &[Card::Island, Card::Forest, Card::Island])
    .actions(&[
        ME.casts(ADVENTURER),
        Resolve,
        Resolve,
        Resolve,
        Resolve,
        ME.picks_up_to(Card::Forest),
        advance_to(2, TurnStep::BeginningOfCombat),
        THEM.passes(),
        THEM.attacks_with(Card::RagavanNimblePilferer),
        ME.answers(DecisionKind::Blocker, Pick::Done),
        advance_to(2, TurnStep::CombatDamage),
        stack(2),
        Resolve,
        Resolve,
        Resolve,
        THEM.picks_up_to(Card::Forest),
        THEM.has(Zone::Hand, Card::Forest, 1),
        THEM.controls(TREASURE_TOKEN, 1),
        ME.life(18),
    ]);

    /// Mother of Runes gives the blocking creature protection from blue, so the blue attacker
    /// deals it no combat damage, and nothing is dealt to the player with the initiative: the
    /// opponent does not take it and so does not venture.
    const PROTECTED_BLOCK: Scenario =
        Scenario::new("Mother of Runes protecting the blocker leaves the initiative where it was")
            .interaction(&[Card::MotherOfRunes])
            .hand(P0, &[ADVENTURER])
            .battlefield(
                P0,
                &[
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::MotherOfRunes,
                ],
            )
            .library(P0, &[Card::Forest, Card::Island])
            .battlefield(P1, &[Prop::Vanilla])
            .library(P1, &[Card::Island, Card::Forest, Card::Island])
            .actions(&[
                ME.casts(ADVENTURER),
                Resolve,
                Resolve,
                Resolve,
                Resolve,
                ME.picks_up_to(Card::Forest),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.done_attacking(),
                advance_to(2, TurnStep::BeginningOfCombat),
                THEM.passes(),
                ME.passes(),
                THEM.attacks_with(Prop::Vanilla),
                ME.passes(),
                ME.chooses(DecisionKind::Blocker, Card::MotherOfRunes),
                ME.answers(DecisionKind::Blocker, Pick::Done),
                ME.activates(Card::MotherOfRunes, 0),
                ME.targets(Card::MotherOfRunes),
                ME.chooses_color(Colors::BLUE),
                advance_to(2, TurnStep::EndOfCombat),
                stack(0),
                ME.controls(Card::MotherOfRunes, 1),
                ME.life(20),
                THEM.has_cards(Zone::Hand, 1),
            ]);

    pub const SCENARIOS: &[Scenario] = &[
        TAKEN_IN_COMBAT,
        RAGAVAN_HITS,
        PROTECTED_BLOCK,
        NOT_COMPLETED,
        COMPLETED,
        undercity::ENTRANCE,
        undercity::FORGE_TO_THRONE,
        undercity::LOST_WELL,
        undercity::STASH_AND_CATACOMBS,
        undercity::ARENA,
    ];
}

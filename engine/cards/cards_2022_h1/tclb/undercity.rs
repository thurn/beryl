// Generated from the card store by `just card header`: notes go below the end marker.
//! Undercity
//! Dungeon — Undercity
//!
//! You can't enter this dungeon unless you "venture into Undercity."
//! Secret Entrance — Search your library for a basic land card, reveal it, put it into your hand,
//! then shuffle. (Leads to: Forge, Lost Well)
//! Forge — Put two +1/+1 counters on target creature. (Leads to: Trap!, Arena)
//! Lost Well — Scry 2. (Leads to: Arena, Stash)
//! Trap! — Target player loses 5 life. (Leads to: Archives)
//! Arena — Goad target creature. (Leads to: Archives, Catacombs)
//! Stash — Create a Treasure token. (Leads to: Catacombs)
//! Archives — Draw a card. (Leads to: Throne of the Dead Three)
//! Catacombs — Create a 4/1 black Skeleton creature token with menace. (Leads to: Throne of the
//! Dead Three)
//! Throne of the Dead Three — Reveal the top ten cards of your library. Put a creature card from
//! among them onto the battlefield with three +1/+1 counters on it. It gains hexproof until your
//! next turn. Then shuffle.
//!
//! The Initiative
//! Card
//!
//! Whenever one or more creatures a player controls deal combat damage to you, that player takes
//! the initiative.
//! Whenever you take the initiative and at the beginning of your upkeep, venture into Undercity.
//! (If you're in a dungeon, advance to the next room. If you're not, enter Undercity. You can take
//! the initiative even if you already have it.)
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::TREASURE;

static TOP_TEN: Objects = top_of_library(&Players::You, 10);

pub static SKELETON: CardDef = Token::SkeletonToken.keywords(Keywords::MENACE).card();

/// A room is one triggered ability of the dungeon's face, in printed order.
/// The back face, The Initiative, is the rules text of the designation
/// (`crate::designations::THE_INITIATIVE`): the card is its front.
pub static CARD: CardDef =
    Printed::Undercity
        .abilities(&[
            Ability::room(&Trigger::room(&Room::new(
                "Secret Entrance",
                &["Forge", "Lost Well"],
            )))
            .effect(&search(
                you(),
                Filter::All(&[land(), Filter::Supertypes(Supertypes::BASIC)]),
                Found::RevealToHand,
            )),
            Ability::room(&Trigger::room(&Room::new("Forge", &["Trap!", "Arena"])))
                .target(&TargetSpec::creature())
                .effect(&add_counters(target(), CounterKind::PlusOne, 2)),
            Ability::room(&Trigger::room(&Room::new("Lost Well", &["Arena", "Stash"])))
                .effect(&scry(you(), 2)),
            Ability::room(&Trigger::room(&Room::new("Trap!", &["Archives"])))
                .target(&TargetSpec::player())
                .effect(&lose_life(target_player(), 5)),
            Ability::room(&Trigger::room(&Room::new(
                "Arena",
                &["Archives", "Catacombs"],
            )))
            .target(&TargetSpec::creature())
            .effect(&goad(target())),
            Ability::room(&Trigger::room(&Room::new("Stash", &["Catacombs"])))
                .effect(&create_tokens(you(), &TREASURE, 1)),
            Ability::room(&Trigger::room(&Room::new(
                "Archives",
                &["Throne of the Dead Three"],
            )))
            .effect(&draw(you(), 1)),
            Ability::room(&Trigger::room(&Room::new(
                "Catacombs",
                &["Throne of the Dead Three"],
            )))
            .effect(&create_tokens(you(), &SKELETON, 1)),
            Ability::room(&Trigger::room(&Room::new("Throne of the Dead Three", &[]))).effect(
                &sequence(&[
                    reveal(TOP_TEN),
                    choose(
                        you(),
                        matching(&TOP_TEN, creature()),
                        Prompt::new(Purpose::Look)
                            .most(1)
                            .places(Place::Battlefield, Place::None),
                    ),
                    put_onto_battlefield(&PutOnto {
                        objects: those(),
                        under: None,
                        tapped: false,
                        linked: false,
                        attacking: None,
                        counters: Some((CounterKind::PlusOne, 3)),
                    }),
                    modify(
                        those(),
                        &[Modification::AddKeywords(Keywords::HEXPROOF)],
                        Duration::UntilYourNextTurn,
                    ),
                    shuffle(you()),
                ]),
            ),
        ])
        .card()
        .creating(&[&SKELETON, &TREASURE]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const ADVENTURER: &str = Card::CavesOfChaosAdventurer;
    pub const UNDERCITY: &str = crate::names::UNDERCITY;

    pub const ENTRANCE: Scenario =
        Scenario::new("venturing for the first time enters Secret Entrance and finds a basic land")
            .hand(P0, &[ADVENTURER])
            .battlefield(P0, &[Card::Mountain; 4])
            .library(P0, &[Card::Forest, Card::Island])
            .actions(&[
                ME.casts(ADVENTURER),
                Resolve,
                stack(1),
                Resolve,
                stack(1),
                Resolve,
                stack(1),
                Resolve,
                ME.picks_up_to(Card::Forest),
                ME.has(Zone::Hand, Card::Forest, 1),
            ]);

    pub const FORGE_TO_THRONE: Scenario =
        Scenario::new("Forge, Trap!, Archives and the Throne of the Dead Three")
            .hand(P0, &[ADVENTURER])
            .battlefield(
                P0,
                &[
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Prop::Flier,
                ],
            )
            .library(
                P0,
                &[
                    Card::Forest,
                    Card::Island,
                    Prop::Vanilla,
                    Prop::Vanilla,
                    Prop::Vanilla,
                    Prop::Vanilla,
                    Prop::Vanilla,
                    Prop::Vanilla,
                    Prop::Vanilla,
                    Prop::Vanilla,
                    Prop::Vanilla,
                    Prop::Vanilla,
                ],
            )
            .library(
                P1,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Plains,
                    Card::Swamp,
                    Card::Forest,
                    Card::Island,
                ],
            )
            .hand(P1, &[Prop::Removal])
            .battlefield(P1, &[Card::Island; 3])
            .actions(&[
                ME.casts(ADVENTURER),
                THEM.passes(),
                Resolve,
                Resolve,
                Resolve,
                Resolve,
                ME.picks_up_to(Card::Forest),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                THEM.passes(),
                ME.done_attacking(),
                advance_to(3, TurnStep::Upkeep),
                Resolve,
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                ME.targets(ADVENTURER),
                THEM.passes(),
                ME.counters(ADVENTURER, CounterKind::PlusOne, 2),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                THEM.passes(),
                ME.done_attacking(),
                advance_to(5, TurnStep::Upkeep),
                Resolve,
                ME.answers(DecisionKind::Mode, Pick::Number { n: 3 }),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(15),
                advance_to(5, TurnStep::BeginningOfCombat),
                ME.passes(),
                THEM.passes(),
                ME.done_attacking(),
                advance_to(7, TurnStep::Upkeep),
                Resolve,
                Resolve,
                ME.has_cards(Zone::Hand, 4),
                advance_to(7, TurnStep::BeginningOfCombat),
                ME.passes(),
                THEM.passes(),
                ME.done_attacking(),
                advance_to(9, TurnStep::Upkeep),
                Resolve,
                Resolve,
                ME.controls(Prop::Vanilla, 1),
                ME.counters(Prop::Vanilla, CounterKind::PlusOne, 3),
                ME.passes(),
                THEM.casts(Prop::Removal),
                THEM.deciding(DecisionKind::Target, 2),
            ]);

    /// The search shuffles the library, so the cards Lost Well shows are not known: only how
    /// many there are is.
    pub const LOST_WELL: Scenario = Scenario::new("Lost Well scries two cards")
        .hand(P0, &[ADVENTURER])
        .battlefield(P0, &[Card::Mountain; 4])
        .library(P0, &[Card::Forest, Card::Island, Card::Swamp, Card::Plains])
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
            ME.deciding(DecisionKind::ChooseUpTo, 3),
        ]);

    pub const STASH_AND_CATACOMBS: Scenario = Scenario::new("Lost Well, Stash and Catacombs")
        .hand(P0, &[ADVENTURER, Prop::Sorcery])
        .battlefield(P0, &[Card::Mountain; 4])
        .library(
            P0,
            &[Card::Forest, Card::Island, Card::Island, Card::Island],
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
            ME.answers(DecisionKind::Mode, Pick::Number { n: 2 }),
            Resolve,
            ME.done_picking(),
            advance_to(3, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.done_attacking(),
            advance_to(5, TurnStep::Upkeep),
            Resolve,
            ME.answers(DecisionKind::Mode, Pick::Number { n: 5 }),
            Resolve,
            ME.controls("Treasure Token", 1),
            advance_to(5, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.done_attacking(),
            advance_to(7, TurnStep::Upkeep),
            Resolve,
            Resolve,
            ME.controls("Skeleton Token", 1),
            ME.token_pt("Skeleton Token", 4, 1),
        ]);

    pub const ARENA: Scenario = Scenario::new("Forge leads to Arena, which goads a creature")
        .hand(P0, &[ADVENTURER])
        .battlefield(P0, &[Card::Mountain; 4])
        .library(
            P0,
            &[Card::Forest, Card::Island, Card::Island, Card::Island],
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
            ME.answers(DecisionKind::Mode, Pick::Number { n: 4 }),
            Resolve,
        ]);

    /// Every scenario, with the Undercity in its owner's sideboard as it is in a real game: the
    /// dungeon card a player ventures into comes from outside the game (CR 309.2a). The
    /// Adventurer's file plays the same scenarios with the dungeon its `creating` lists.
    pub const SCENARIOS: &[Scenario] = &[
        ENTRANCE
            .sideboard(P0, &[UNDERCITY])
            .interaction(&[ADVENTURER]),
        FORGE_TO_THRONE
            .sideboard(P0, &[UNDERCITY])
            .interaction(&[ADVENTURER]),
        LOST_WELL
            .sideboard(P0, &[UNDERCITY])
            .interaction(&[ADVENTURER]),
        STASH_AND_CATACOMBS
            .sideboard(P0, &[UNDERCITY])
            .interaction(&[ADVENTURER]),
        ARENA.sideboard(P0, &[UNDERCITY]).interaction(&[ADVENTURER]),
    ];
}

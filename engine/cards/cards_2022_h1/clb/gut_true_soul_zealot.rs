// Generated from the card store by `just card header`: notes go below the end marker.
//! Gut, True Soul Zealot {2}{R}
//! Legendary Creature — Goblin Shaman, 2/2
//!
//! Whenever you attack, you may sacrifice another creature or an artifact. If you do, create a 4/1
//! black Skeleton creature token with menace that's tapped and attacking. (It can't be blocked
//! except by two or more creatures.)
//! Choose a Background (You can have a Background as a second commander.)
// End of the generated card header.

use crate::prelude::*;

static SACRIFICE: Filter = Filter::AnyOf(&[creature(), Filter::Types(Types::ARTIFACT)]);

pub static SKELETON: CardDef = Token::SkeletonToken.keywords(Keywords::MENACE).card();

static SACRIFICE_ANOTHER: Effect = sacrifice_another(Players::You, SACRIFICE);

static SACRIFICE_THEN_SKELETON: Effect = sequence(&[
    may(you(), &SACRIFICE_ANOTHER),
    if_then(
        Condition::Did,
        &Effect::CreateAttackingTokens {
            player: Players::You,
            token: &SKELETON,
            count: Amount::Fixed(1),
            attacking: Players::EachOpponent,
        },
    ),
]);

pub static CARD: CardDef = Printed::GutTrueSoulZealot
    .abilities(&[
        Ability::triggered(&Trigger::attack(Players::You))
            .effect(&SACRIFICE_THEN_SKELETON),
        Ability::commander_keyword(CommanderKeyword::ChooseABackground),
    ])
    .card()
    .creating(&[&SKELETON]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const GUT: &str = Card::GutTrueSoulZealot;
    const SKELETON: &str = "Skeleton Token";

    /// Moves to combat and attacks with Gut.
    const ATTACK: [Action; 3] = [
        advance_to(1, TurnStep::BeginningOfCombat),
        ME.passes(),
        ME.attacks_with(GUT),
    ];

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Gut sacrifices an artifact and a tapped and attacking Skeleton arrives")
            .battlefield(P0, &[GUT, Prop::Artifact])
            .library(P0, &[Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                ATTACK[0],
                ATTACK[1],
                ATTACK[2],
                Resolve,
                ME.yes(),
                ME.has(Zone::Graveyard, Prop::Artifact, 1),
                ME.token_pt(SKELETON, 4, 1),
                // Gut's 2 and the Skeleton's 4 reach the unprotected opponent, so the token
                // entered attacking.
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(14),
            ]),
        Scenario::new("Gut sacrifices another creature for a Skeleton")
            .battlefield(P0, &[GUT, Prop::Vanilla])
            .library(P0, &[Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                ATTACK[0],
                ATTACK[1],
                ATTACK[2],
                ME.done_attacking(),
                Resolve,
                ME.yes(),
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                ME.controls(GUT, 1),
                ME.token_pt(SKELETON, 4, 1),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(14),
            ]),
        Scenario::new("Gut triggers when another creature attacks and need not attack itself")
            .battlefield(P0, &[GUT, Prop::Vanilla, Prop::Artifact])
            .library(P0, &[Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                ME.done_attacking(),
                Resolve,
                ME.yes(),
                ME.picks(Prop::Artifact),
                ME.has(Zone::Graveyard, Prop::Artifact, 1),
                ME.token_pt(SKELETON, 4, 1),
                advance_to(1, TurnStep::EndOfCombat),
                ME.tapped(GUT, 0),
                THEM.life(14),
            ]),
        Scenario::new("Gut that has become an artifact may sacrifice itself")
            .interaction(&[Card::LiquimetalCoating])
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[GUT, Card::LiquimetalCoating])
            .library(P0, &[Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                ME.activates(Card::LiquimetalCoating, 0),
                ME.targets(GUT),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(GUT),
                Resolve,
                ME.yes(),
                ME.picks(GUT),
                ME.has(Zone::Graveyard, GUT, 1),
                ME.token_pt(SKELETON, 4, 1),
                advance_to(1, TurnStep::EndOfCombat),
                THEM.life(16),
            ]),
        Scenario::new("Gut declines to sacrifice and no Skeleton arrives")
            .battlefield(P0, &[GUT, Prop::Artifact])
            .library(P0, &[Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                ATTACK[0],
                ATTACK[1],
                ATTACK[2],
                Resolve,
                ME.no(),
                ME.has(Zone::Battlefield, Prop::Artifact, 1),
                ME.controls(SKELETON, 0),
            ]),
        Scenario::new("Gut with nothing else to sacrifice asks nothing")
            .battlefield(P0, &[GUT])
            .library(P0, &[Card::Plains])
            .library(P1, &[Card::Plains])
            .actions(&[
                ATTACK[0],
                ATTACK[1],
                ATTACK[2],
                Resolve,
                ME.controls(GUT, 1),
                ME.controls(SKELETON, 0),
            ]),
    ];
}

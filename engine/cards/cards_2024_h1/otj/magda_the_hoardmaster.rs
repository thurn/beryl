// Generated from the card store by `just card header`: notes go below the end marker.
//! Magda, the Hoardmaster {1}{R}
//! Legendary Creature — Dwarf Berserker, 2/2
//!
//! Whenever you commit a crime, create a tapped Treasure token. This ability triggers only once
//! each turn. (Targeting opponents, anything they control, and/or cards in their graveyards is a
//! crime.)
//! Sacrifice three Treasures: Create a 4/4 red Scorpion Dragon creature token with flying and
//! haste. Activate only as a sorcery.
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::TREASURE;

static SCORPION_DRAGON: CardDef = Token::ScorpionDragonToken
    .keywords(Keywords::FLYING.union(Keywords::HASTE))
    .card();

pub static CARD: CardDef = Printed::MagdaTheHoardmaster
    .abilities(&[
        Ability::triggered(&Trigger::YOU_COMMIT_A_CRIME)
            .effect(&create_tapped_tokens(you(), &TREASURE, 1))
            .triggers_once_each_turn(),
        Ability::activated(Cost::of_parts(&[CostPart::sacrifice_n(
            Filter::Subtype(Subtype::Treasure),
            3,
        )]))
        .effect(&create_tokens(you(), &SCORPION_DRAGON, 1))
        .as_a_sorcery(),
    ])
    .card()
    .creating(&[&TREASURE, &SCORPION_DRAGON]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use crate::tokens::TREASURE_TOKEN;

    const MAGDA: &str = Card::MagdaTheHoardmaster;
    const BOLT: &str = Card::LightningBolt;
    const CREATURE: &str = Prop::Vanilla;
    const DRAGON: &str = "Scorpion Dragon Token";

    const fn setup(name: &'static str) -> Scenario {
        Scenario::new(name)
            .at(1, P0, TurnStep::PrecombatMain)
            .library(P0, &[Card::Island, Card::Island])
            .library(P1, &[Card::Island, Card::Island])
    }

    const THREE_TREASURES: &[Permanent] = &[Permanent::token(TREASURE_TOKEN).tapped(); 3];

    pub const SCENARIOS: &[Scenario] = &[
        // The crime trigger goes on the stack above the spell that committed the crime, so
        // the Treasure arrives, tapped, before the Bolt resolves.
        setup("Casting a spell at the opponent makes a tapped Treasure before the spell resolves")
            .interaction(&[BOLT])
            .battlefield(P0, &[MAGDA, Card::Mountain])
            .hand(P0, &[BOLT])
            .actions(&[
                ME.casts(BOLT),
                ME.targets_player(THEM),
                stack(2),
                Resolve,
                ME.controls(TREASURE_TOKEN, 1),
                ME.tapped(TREASURE_TOKEN, 1),
                THEM.life(20),
                Resolve,
                THEM.life(17),
            ]),
        setup("A second crime in the same turn makes no Treasure")
            .interaction(&[BOLT])
            .battlefield(P0, &[MAGDA, Card::Mountain, Card::Mountain])
            .hand(P0, &[BOLT, BOLT])
            .battlefield(P1, &[CREATURE])
            .actions(&[
                ME.casts(BOLT),
                ME.targets_player(THEM),
                Resolve,
                Resolve,
                ME.controls(TREASURE_TOKEN, 1),
                ME.casts(BOLT),
                ME.targets(CREATURE),
                stack(1),
                Resolve,
                ME.controls(TREASURE_TOKEN, 1),
            ]),
        setup("Targeting only your own creature is no crime")
            .interaction(&[BOLT])
            .battlefield(P0, &[MAGDA, Card::Mountain, CREATURE])
            .hand(P0, &[BOLT])
            .actions(&[
                ME.casts(BOLT),
                ME.targets(CREATURE),
                stack(1),
                Resolve,
                ME.controls(TREASURE_TOKEN, 0),
            ]),
        setup("Sacrificing three Treasures makes a Scorpion Dragon")
            .battlefield(P0, &[MAGDA])
            .permanents(P0, THREE_TREASURES)
            .actions(&[
                ME.activates(MAGDA, 1),
                Resolve,
                ME.controls(TREASURE_TOKEN, 0),
                ME.controls(DRAGON, 1),
                ME.token_pt(DRAGON, 4, 4),
            ]),
    ];
}

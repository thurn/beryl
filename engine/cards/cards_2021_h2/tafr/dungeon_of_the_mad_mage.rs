// Generated from the card store by `just card header`: notes go below the end marker.
//! Dungeon of the Mad Mage
//! Dungeon
//!
//! Yawning Portal — You gain 1 life. (Leads to: Dungeon Level)
//! Dungeon Level — Scry 1. (Leads to: Goblin Bazaar, Twisted Caverns)
//! Goblin Bazaar — Create a Treasure token. (Leads to: Lost Level)
//! Twisted Caverns — Target creature can't attack until your next turn. (Leads to: Lost Level)
//! Lost Level — Scry 2. (Leads to: Runestone Caverns, Muiral's Graveyard)
//! Runestone Caverns — Exile the top two cards of your library. You may play them. (Leads to: Deep
//! Mines)
//! Muiral's Graveyard — Create two 1/1 black Skeleton creature tokens. (Leads to: Deep Mines)
//! Deep Mines — Scry 3. (Leads to: Mad Wizard's Lair)
//! Mad Wizard's Lair — Draw three cards and reveal them. You may cast one of them without paying
//! its mana cost.
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::TREASURE;

static SKELETON: CardDef = Token::SkeletonToken.card();
static CANT_ATTACK: RuleChange = RuleChange {
    players: Players::You,
    what: Governed::Attack {
        attackers: target(),
        unless_defender_controls: None,
    },
    when: When::Never,
};

pub static CARD: CardDef = Printed::DungeonOfTheMadMage
    .abilities(&[
        Ability::room(&Trigger::room(&Room::new(
            "Yawning Portal",
            &["Dungeon Level"],
        )))
        .effect(&gain_life(you(), 1)),
        Ability::room(&Trigger::room(&Room::new(
            "Dungeon Level",
            &["Goblin Bazaar", "Twisted Caverns"],
        )))
        .effect(&scry(you(), 1)),
        Ability::room(&Trigger::room(&Room::new("Goblin Bazaar", &["Lost Level"])))
            .effect(&create_tokens(you(), &TREASURE, 1)),
        Ability::room(&Trigger::room(&Room::new(
            "Twisted Caverns",
            &["Lost Level"],
        )))
        .target(&TargetSpec::creature())
        .starting(&CANT_ATTACK)
        .effect(&change_rule(&CANT_ATTACK, Duration::UntilYourNextTurn)),
        Ability::room(&Trigger::room(&Room::new(
            "Lost Level",
            &["Runestone Caverns", "Muiral's Graveyard"],
        )))
        .effect(&scry(you(), 2)),
        Ability::room(&Trigger::room(&Room::new(
            "Runestone Caverns",
            &["Deep Mines"],
        )))
        .effect(&sequence(&[
            exile(top_of_library(&Players::You, 2)),
            permit_cast(
                you(),
                those(),
                Duration::Indefinite,
                CastTerms::PLAIN.played(),
            ),
        ])),
        Ability::room(&Trigger::room(&Room::new(
            "Muiral's Graveyard",
            &["Deep Mines"],
        )))
        .effect(&create_tokens(you(), &SKELETON, 2)),
        Ability::room(&Trigger::room(&Room::new(
            "Deep Mines",
            &["Mad Wizard's Lair"],
        )))
        .effect(&scry(you(), 3)),
        Ability::room(&Trigger::room(&Room::new("Mad Wizard's Lair", &[]))).effect(&sequence(&[
            draw(you(), 3),
            reveal(those()),
            may_cast_free(you(), those()),
        ])),
    ])
    .card()
    .creating(&[&SKELETON, &TREASURE]);

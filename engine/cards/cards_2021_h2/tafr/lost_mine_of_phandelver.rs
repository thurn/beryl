// Generated from the card store by `just card header`: notes go below the end marker.
//! Lost Mine of Phandelver
//! Dungeon
//!
//! Cave Entrance — Scry 1. (Leads to: Goblin Lair, Mine Tunnels)
//! Goblin Lair — Create a 1/1 red Goblin creature token. (Leads to: Storeroom, Dark Pool)
//! Mine Tunnels — Create a Treasure token. (Leads to: Dark Pool, Fungi Cavern)
//! Storeroom — Put a +1/+1 counter on target creature. (Leads to: Temple of Dumathoin)
//! Dark Pool — Each opponent loses 1 life and you gain 1 life. (Leads to: Temple of Dumathoin)
//! Fungi Cavern — Target creature gets -4/-0 until your next turn. (Leads to: Temple of Dumathoin)
//! Temple of Dumathoin — Draw a card.
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::TREASURE;

static GOBLIN: CardDef = Token::GoblinToken.card();

pub static CARD: CardDef = Printed::LostMineOfPhandelver
    .abilities(&[
        Ability::room(&Trigger::room(&Room::new(
            "Cave Entrance",
            &["Goblin Lair", "Mine Tunnels"],
        )))
        .effect(&scry(you(), 1)),
        Ability::room(&Trigger::room(&Room::new(
            "Goblin Lair",
            &["Storeroom", "Dark Pool"],
        )))
        .effect(&create_tokens(you(), &GOBLIN, 1)),
        Ability::room(&Trigger::room(&Room::new(
            "Mine Tunnels",
            &["Dark Pool", "Fungi Cavern"],
        )))
        .effect(&create_tokens(you(), &TREASURE, 1)),
        Ability::room(&Trigger::room(&Room::new(
            "Storeroom",
            &["Temple of Dumathoin"],
        )))
        .target(&TargetSpec::creature())
        .effect(&add_counters(target(), CounterKind::PlusOne, 1)),
        Ability::room(&Trigger::room(&Room::new(
            "Dark Pool",
            &["Temple of Dumathoin"],
        )))
        .effect(&sequence(&[
            lose_life(each_opponent(), 1),
            gain_life(you(), 1),
        ])),
        Ability::room(&Trigger::room(&Room::new(
            "Fungi Cavern",
            &["Temple of Dumathoin"],
        )))
        .target(&TargetSpec::creature())
        .effect(&modify(
            target(),
            &[Modification::ModifyPt(-4, 0)],
            Duration::UntilYourNextTurn,
        )),
        Ability::room(&Trigger::room(&Room::new("Temple of Dumathoin", &[])))
            .effect(&draw(you(), 1)),
    ])
    .card()
    .creating(&[&GOBLIN, &TREASURE]);

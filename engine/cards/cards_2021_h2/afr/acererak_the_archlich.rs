// Generated from the card store by `just card header`: notes go below the end marker.
//! Acererak the Archlich {2}{B}
//! Legendary Creature — Zombie Wizard, 5/5
//!
//! When Acererak enters, if you haven't completed Tomb of Annihilation, return Acererak to its
//! owner's hand and venture into the dungeon.
//! Whenever Acererak attacks, for each opponent, you create a 2/2 black Zombie creature token
//! unless that player sacrifices a creature of their choice.
// End of the generated card header.

use crate::prelude::*;
use crate::tafr::{dungeon_of_the_mad_mage, lost_mine_of_phandelver, tomb_of_annihilation};

static ZOMBIE: CardDef = Token::ZombieToken.card();

pub static CARD: CardDef = Printed::AcererakTheArchlich
    .abilities(&[
        when_enters(&sequence(&[return_to_hand(this()), venture(you())])).only_if(&Condition::Not(
            &Condition::CompletedDungeonNamed(you(), "Tomb of Annihilation"),
        )),
        Ability::triggered(&Trigger::ATTACKS).effect(&for_each_player(
            each_opponent(),
            &unless(
                &create_tokens(you(), &ZOMBIE, 1),
                that_player(),
                Cost::of_parts(&[CostPart::sacrifice(creature())]),
            ),
        )),
    ])
    .card()
    .creating(&[
        &ZOMBIE,
        &lost_mine_of_phandelver::CARD,
        &dungeon_of_the_mad_mage::CARD,
        &tomb_of_annihilation::CARD,
    ]);

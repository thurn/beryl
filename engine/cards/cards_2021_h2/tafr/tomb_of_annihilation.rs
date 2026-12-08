// Generated from the card store by `just card header`: notes go below the end marker.
//! Tomb of Annihilation
//! Dungeon
//!
//! Trapped Entry — Each player loses 1 life. (Leads to: Veils of Fear, Oubliette)
//! Veils of Fear — Each player loses 2 life unless they discard a card. (Leads to: Sandfall Cell)
//! Sandfall Cell — Each player loses 2 life unless they sacrifice a creature, artifact, or land of
//! their choice. (Leads to: Cradle of the Death God)
//! Oubliette — Discard a card and sacrifice a creature, an artifact, and a land. (Leads to: Cradle
//! of the Death God)
//! Cradle of the Death God — Create The Atropal, a legendary 4/4 black God Horror creature token
//! with deathtouch.
// End of the generated card header.

use crate::prelude::*;

static ATROPAL: CardDef = Token::TheAtropal.keywords(Keywords::DEATHTOUCH).card();

pub static CARD: CardDef = Printed::TombOfAnnihilation
    .abilities(&[
        Ability::room(&Trigger::room(&Room::new(
            "Trapped Entry",
            &["Veils of Fear", "Oubliette"],
        )))
        .effect(&lose_life(each_player(), 1)),
        Ability::room(&Trigger::room(&Room::new(
            "Veils of Fear",
            &["Sandfall Cell"],
        )))
        .effect(&for_each_player(
            each_player(),
            &unless(
                &lose_life(that_player(), 2),
                that_player(),
                Cost::of_parts(&[CostPart::discard(Filter::Any)]),
            ),
        )),
        Ability::room(&Trigger::room(&Room::new(
            "Sandfall Cell",
            &["Cradle of the Death God"],
        )))
        .effect(&for_each_player(
            each_player(),
            &unless(
                &lose_life(that_player(), 2),
                that_player(),
                Cost::of_parts(&[CostPart::sacrifice(Filter::AnyOf(&[
                    creature(),
                    Filter::Types(Types::ARTIFACT),
                    land(),
                ]))]),
            ),
        )),
        Ability::room(&Trigger::room(&Room::new(
            "Oubliette",
            &["Cradle of the Death God"],
        )))
        .effect(&sequence(&[
            discard(you(), 1),
            sacrifice_one_of_each_type(
                you(),
                Types::CREATURE.union(Types::ARTIFACT).union(Types::LAND),
            ),
        ])),
        Ability::room(&Trigger::room(&Room::new("Cradle of the Death God", &[])))
            .effect(&create_tokens(you(), &ATROPAL, 1)),
    ])
    .card()
    .creating(&[&ATROPAL]);

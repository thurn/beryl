// Generated from the card store by `just card header`: notes go below the end marker.
//! Countryside Crusher {1}{R}{R}
//! Creature — Giant Warrior, 3/3
//!
//! At the beginning of your upkeep, reveal the top card of your library. If it's a land card, put
//! it into your graveyard and repeat this process.
//! Whenever a land card is put into your graveyard from anywhere, put a +1/+1 counter on this
//! creature.
// End of the generated card header.

use vellum_card::Subject;

use crate::prelude::*;

pub static CARD: CardDef = Printed::CountrysideCrusher
    .abilities(&[
        Ability::triggered(&Trigger::step(TurnStep::Upkeep, you())).effect(&repeat_while_then(
            you(),
            &reveal(top_of_library(&Players::You, 1)),
            &Condition::Is(those(), Filter::Types(Types::LAND)),
            &put_into_graveyard(those()),
        )),
        Ability::triggered(
            &Trigger::of(
                TriggerEvent::PutIntoGraveyard { from: None },
                Subject::A(Filter::Types(Types::LAND)),
            )
            .whose(you()),
        )
        .effect(&add_counters(this(), CounterKind::PlusOne, 1)),
    ])
    .card();

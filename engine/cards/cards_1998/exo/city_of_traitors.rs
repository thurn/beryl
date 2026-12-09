// Generated from the card store by `just card header`: notes go below the end marker.
//! City of Traitors
//! Land
//!
//! When you play another land, sacrifice this land.
//! {T}: Add {C}{C}.
// End of the generated card header.

use crate::prelude::*;
use vellum_card::Subject;

pub static CARD: CardDef = Printed::CityOfTraitors
    .abilities(&[
        Ability::triggered(
            &Trigger::of(TriggerEvent::PlaysLand, Subject::Another(Filter::Any))
                .whose(Players::You),
        )
        .effect(&sacrifice(Objects::This)),
        Ability::mana(Cost::TAP, ManaSet::of(ManaColor::Colorless, 2)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CITY: &str = Card::CityOfTraitors;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("playing a second land sacrifices it")
            .battlefield(P0, &[CITY])
            .hand(P0, &[Card::Island])
            .actions(&[
                ME.plays(Card::Island),
                Resolve,
                ME.controls(CITY, 0),
                ME.has(Zone::Graveyard, CITY, 1),
                ME.controls(Card::Island, 1),
            ]),
        Scenario::new("playing the land itself does not sacrifice it")
            .hand(P0, &[CITY])
            .actions(&[ME.plays(CITY), ME.controls(CITY, 1)]),
        // "Another land played" means the special action: Show and Tell puts a land onto the
        // battlefield without playing it, so the trigger does not fire.
        Scenario::new("a land put onto the battlefield by Show and Tell does not sacrifice it")
            .interaction(&[Card::ShowAndTell])
            .battlefield(P0, &[CITY, Card::Island, Card::Island, Card::Island])
            .hand(P0, &[Card::ShowAndTell, Card::Forest])
            .actions(&[
                ME.casts(Card::ShowAndTell),
                ME.picks_up_to(Card::Forest),
                ME.controls(Card::Forest, 1),
                ME.controls(CITY, 1),
            ]),
    ];
}

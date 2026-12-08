// Generated from the card store by `just card header`: notes go below the end marker.
//! Personal Tutor {U}
//! Sorcery
//!
//! Search your library for a sorcery card, reveal it, then shuffle and put that card on top.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::PersonalTutor
    .abilities(&[Ability::spell().effect(&search(
        you(),
        Filter::Types(Types::SORCERY),
        Found::RevealOnTopAfterShuffle,
    ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LIBRARY: &[&str] = &[
        Card::Island,
        Prop::Instant,
        Prop::UntargetedSpell,
        Prop::Sorcery,
    ];

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Personal Tutor puts the revealed sorcery on top")
            .battlefield(P0, &[Card::Island])
            .hand(P0, &[Card::PersonalTutor])
            .library(P0, LIBRARY)
            .actions(&[
                ME.casts(Card::PersonalTutor),
                Resolve,
                ME.deciding(DecisionKind::ChooseUpTo, 3),
                ME.picks_up_to(Prop::Sorcery),
                ME.library_top(&[Prop::Sorcery]),
                ME.has_cards(Zone::Library, 4),
                ME.has_cards(Zone::Hand, 0),
            ]),
        Scenario::new("Personal Tutor can leave an available sorcery unfound")
            .battlefield(P0, &[Card::Island])
            .hand(P0, &[Card::PersonalTutor])
            .library(P0, LIBRARY)
            .actions(&[
                ME.casts(Card::PersonalTutor),
                Resolve,
                ME.done_picking(),
                ME.has_cards(Zone::Library, 4),
                ME.has_cards(Zone::Hand, 0),
            ]),
    ];
}

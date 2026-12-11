// Generated from the card store by `just card header`: notes go below the end marker.
//! Everflowing Chalice {0}
//! Artifact
//!
//! Multikicker {2} (You may pay an additional {2} any number of times as you cast this spell.)
//! This artifact enters with a charge counter on it for each time it was kicked.
//! {T}: Add {C} for each charge counter on this artifact.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::EverflowingChalice
    .abilities(&[
        Ability::replacing(&Replacement::enters_with_counters(
            CounterKind::Charge,
            &Amount::TimesKicked,
        )),
        Ability::mana_of(
            Cost::TAP,
            &[Term::counted(
                ManaColor::Colorless,
                Amount::Counters(Objects::This, CounterKind::Charge),
            )],
        ),
    ])
    .casting(&[CastingOption::Multikicker(mana("{2}"))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CHALICE: &str = Card::EverflowingChalice;

    /// Casts the Chalice with no payment of {2}: no count is asked when none can be paid.
    const CAST: Action = Action::Cast {
        player: P0,
        card: CHALICE,
        face: FaceIx::FRONT,
        costs: Castings::NONE,
    };

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new(
            "Everflowing Chalice kicked twice has two charge counters and taps for {C}{C}",
        )
        .hand(P0, &[CHALICE, Prop::Equipment])
        .battlefield(P0, &[Card::Island; 4])
        .actions(&[
            CAST,
            ME.answers(DecisionKind::Mode, Pick::Number { n: 2 }),
            Resolve,
            ME.counters(CHALICE, CounterKind::Charge, 2),
            ME.casts(Prop::Equipment),
            ME.tapped(CHALICE, 1),
        ]),
        Scenario::new("Everflowing Chalice kicked once has one charge counter and taps for {C}")
            .hand(P0, &[CHALICE, Prop::Equipment])
            .battlefield(P0, &[Card::Island; 2])
            .actions(&[
                CAST,
                ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
                Resolve,
                ME.counters(CHALICE, CounterKind::Charge, 1),
                ME.casts(Prop::Equipment),
                ME.tapped(CHALICE, 1),
            ]),
        Scenario::new(
            "Everflowing Chalice cast without kicking has no counters and taps for no mana",
        )
        .hand(P0, &[CHALICE, Prop::Equipment])
        .actions(&[
            CAST,
            Resolve,
            ME.controls(CHALICE, 1),
            ME.counters(CHALICE, CounterKind::Charge, 0),
            ME.can_activate(CHALICE, false),
        ]),
    ];
}

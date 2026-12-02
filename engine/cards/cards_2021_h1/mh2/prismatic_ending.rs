// Generated from the card store by `just card header`: notes go below the end marker.
//! Prismatic Ending {X}{W}
//! Sorcery
//!
//! Converge — Exile target nonland permanent if its mana value is less than or equal to the number
//! of colors of mana spent to cast this spell.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::PrismaticEnding
    .abilities(&[Ability::spell()
        .target(&TargetSpec::permanent(Filter::Not(&Filter::Types(
            Types::LAND,
        ))))
        .effect(&if_then(
            Condition::Compare(
                Amount::ManaValue(target()),
                Comparison::AtMost,
                Amount::ColorsSpent,
            ),
            &exile(target()),
        ))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const ENDING: &str = Card::PrismaticEnding;

    /// A creature of mana value 1.
    const LIONS: &str = Card::SavannahLions;

    /// A creature of mana value 2.
    const BEARS: &str = Card::GrizzlyBears;

    /// `ME` has Prismatic Ending and `lands`; the opponent controls `target`, one
    /// nonland permanent, so it is the target without being asked.
    const fn ending_against(
        name: &'static str,
        lands: &'static [&'static str],
        target: &'static [&'static str],
    ) -> Scenario {
        Scenario::new(name)
            .hand(P0, &[ENDING])
            .battlefield(P0, lands)
            .battlefield(P1, target)
    }

    pub const SCENARIOS: &[Scenario] = &[
        ending_against(
            "Prismatic Ending with one color exiles a permanent of mana value 1",
            &[Card::Plains],
            &[LIONS],
        )
        .actions(&[
            ME.casts(ENDING),
            Resolve,
            THEM.controls(LIONS, 0),
            THEM.has(Zone::Exile, LIONS, 1),
        ]),
        // The mana value is checked as the spell resolves, not when it is targeted, so the
        // Bears are a legal target that the spell leaves alone.
        ending_against(
            "Prismatic Ending with one color leaves a permanent of mana value 2",
            &[Card::Plains],
            &[BEARS],
        )
        .actions(&[ME.casts(ENDING), Resolve, THEM.controls(BEARS, 1)]),
        ending_against(
            "Prismatic Ending with two colors exiles a permanent of mana value 2",
            &[Card::Plains, Card::Island],
            &[BEARS],
        )
        .actions(&[
            ME.casts(ENDING),
            ME.x(1),
            Resolve,
            THEM.controls(BEARS, 0),
            THEM.has(Zone::Exile, BEARS, 1),
        ]),
        // Two Plains are one color of mana, counted once.
        ending_against(
            "Prismatic Ending paid with two Plains counts white once",
            &[Card::Plains, Card::Plains],
            &[BEARS],
        )
        .actions(&[ME.casts(ENDING), ME.x(1), Resolve, THEM.controls(BEARS, 1)]),
    ];
}

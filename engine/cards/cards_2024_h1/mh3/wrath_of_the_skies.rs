// Generated from the card store by `just card header`: notes go below the end marker.
//! Wrath of the Skies {X}{W}{W}
//! Sorcery
//!
//! You get X {E} (energy counters), then you may pay any amount of {E}. Destroy each artifact,
//! creature, and enchantment with mana value less than or equal to the amount of {E} paid this way.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::WrathOfTheSkies
    .abilities(&[Ability::spell().effect(&sequence(&[
        Effect::AddPlayerCounters {
            player: Players::You,
            kind: CounterKind::Energy,
            count: x(),
        },
        may_pay_any_counters(Players::You, CounterKind::Energy),
        destroy(permanents(Filter::All(&[
            Filter::Types(
                Types::ARTIFACT
                    .union(Types::CREATURE)
                    .union(Types::ENCHANTMENT),
            ),
            Filter::ManaValueAtMostOf(&Amount::ThatMany),
        ]))),
    ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const WRATH: &str = Card::WrathOfTheSkies;
    const ENERGY: CounterKind = CounterKind::Energy;

    const LIONS: &str = Card::SavannahLions;
    const PLAINS: &str = Card::Plains;
    const TWO: &[&str] = &[PLAINS, PLAINS, LIONS];
    const THREE: &[&str] = &[PLAINS, PLAINS, PLAINS, LIONS];
    const FOUR: &[&str] = &[PLAINS, PLAINS, PLAINS, PLAINS, LIONS];

    /// P0's Wrath of the Skies with `mine`, Plains and Savannah Lions (mana value 1), against
    /// Ornithopter (0), Grizzly Bears (2) and Hired Blade (3).
    const fn board(name: &'static str, mine: &'static [&'static str]) -> Scenario {
        Scenario::new(name)
            .interaction(&[LIONS])
            .battlefield(P0, mine)
            .battlefield(
                P1,
                &[Card::Ornithopter, Card::GrizzlyBears, Card::HiredBlade],
            )
            .hand(P0, &[WRATH])
    }

    pub const SCENARIOS: &[Scenario] = &[
        board(
            "Paying all the energy from X = 2 sweeps up to mana value 2",
            FOUR,
        )
        .actions(&[
            ME.casts(WRATH),
            ME.answers(DecisionKind::X, Pick::Number { n: 2 }),
            Resolve,
            ME.answers(DecisionKind::Mode, Pick::Number { n: 2 }),
            ME.player_counters(ENERGY, 0),
            THEM.controls(Card::Ornithopter, 0),
            THEM.controls(Card::GrizzlyBears, 0),
            THEM.controls(Card::HiredBlade, 1),
            ME.controls(Card::SavannahLions, 0),
            ME.controls(Card::Plains, 4),
        ]),
        board("Paying one of two energy sweeps up to mana value 1", FOUR).actions(&[
            ME.casts(WRATH),
            ME.answers(DecisionKind::X, Pick::Number { n: 2 }),
            Resolve,
            ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
            ME.player_counters(ENERGY, 1),
            THEM.controls(Card::Ornithopter, 0),
            THEM.controls(Card::GrizzlyBears, 1),
            ME.controls(Card::SavannahLions, 0),
        ]),
        // Choosing to pay no energy destroys each permanent of mana value 0 all the same
        // (ruling of 2024-06-07).
        board(
            "Paying no energy still destroys mana value 0 permanents",
            FOUR,
        )
        .actions(&[
            ME.casts(WRATH),
            ME.answers(DecisionKind::X, Pick::Number { n: 2 }),
            Resolve,
            ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
            ME.player_counters(ENERGY, 2),
            THEM.controls(Card::Ornithopter, 0),
            THEM.controls(Card::GrizzlyBears, 1),
            ME.controls(Card::SavannahLions, 1),
        ]),
        board("With X = 0 and no energy nothing is asked", TWO).actions(&[
            // Two Plains pay for X = 0 alone, so X is not asked either.
            ME.casts(WRATH),
            Resolve,
            ME.player_counters(ENERGY, 0),
            THEM.controls(Card::Ornithopter, 0),
            THEM.controls(Card::GrizzlyBears, 1),
            ME.controls(Card::SavannahLions, 1),
            ME.passes(),
        ]),
        board("Energy from before adds to the energy from X", THREE)
            .player_counters(
                P0,
                &[Counters {
                    kind: ENERGY,
                    count: 2,
                }],
            )
            .actions(&[
                ME.casts(WRATH),
                ME.answers(DecisionKind::X, Pick::Number { n: 1 }),
                Resolve,
                ME.answers(DecisionKind::Mode, Pick::Number { n: 3 }),
                ME.player_counters(ENERGY, 0),
                THEM.controls(Card::HiredBlade, 0),
                ME.controls(Card::Plains, 3),
            ]),
    ];
}

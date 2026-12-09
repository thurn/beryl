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
    const CHALICE: &str = Card::ChaliceOfTheVoid;
    const SAGA: &str = Card::UrzasSaga;
    const CONSTRUCT: &str = "Construct Token";
    const SPAWN: &str = "Eldrazi Spawn Token";
    const TEFERI: &str = Card::TeferiTimeRaveler;
    const TWO: &[&str] = &[PLAINS, PLAINS, LIONS];
    const THREE: &[&str] = &[PLAINS, PLAINS, PLAINS, LIONS];
    const FOUR: &[&str] = &[PLAINS, PLAINS, PLAINS, PLAINS, LIONS];
    const FIVE: &[&str] = &[PLAINS, PLAINS, PLAINS, PLAINS, PLAINS, LIONS];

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
        .interaction(&[
            LIONS,
            Card::TamiyoInquisitiveStudent,
            Card::ThundertrapTrainer,
            Card::RestInPeace,
            TEFERI,
        ])
        .battlefield(
            P1,
            &[
                Card::Ornithopter,
                Card::TamiyoInquisitiveStudent,
                Card::ThundertrapTrainer,
                Card::PortableHole,
                Card::RestInPeace,
                Card::HiredBlade,
                TEFERI,
            ],
        )
        .actions(&[
            ME.casts(WRATH),
            ME.answers(DecisionKind::X, Pick::Number { n: 2 }),
            Resolve,
            ME.answers(DecisionKind::Mode, Pick::Number { n: 2 }),
            ME.player_counters(ENERGY, 0),
            THEM.controls(Card::Ornithopter, 0),
            THEM.controls(Card::TamiyoInquisitiveStudent, 0),
            THEM.controls(Card::ThundertrapTrainer, 0),
            THEM.controls(Card::PortableHole, 0),
            THEM.controls(Card::RestInPeace, 0),
            THEM.controls(Card::HiredBlade, 1),
            THEM.controls(TEFERI, 1),
            ME.controls(Card::SavannahLions, 0),
            ME.controls(Card::Plains, 4),
        ]),
        board(
            "Paying one of three energy leaves two for the next turn",
            FIVE,
        )
        .actions(&[
            ME.casts(WRATH),
            ME.answers(DecisionKind::X, Pick::Number { n: 3 }),
            Resolve,
            ME.answers(DecisionKind::Mode, Pick::Number { n: 1 }),
            ME.player_counters(ENERGY, 2),
            THEM.controls(Card::Ornithopter, 0),
            THEM.controls(Card::GrizzlyBears, 1),
            ME.controls(Card::SavannahLions, 0),
            advance_to(2, TurnStep::PrecombatMain),
            ME.player_counters(ENERGY, 2),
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
        // The enchantment land itself has mana value 0 and matches the sweep.
        Scenario::new("With X = 0 and no energy, cards and tokens with mana value 0 are destroyed")
            .interaction(&[Card::MoxDiamond, SAGA])
            .battlefield(P0, &[PLAINS; 4])
            .battlefield(P1, &[Card::MoxDiamond, PLAINS])
            .hand(P0, &[SAGA, Card::Ornithopter, WRATH])
            .actions(&[
                ME.plays(SAGA),
                Resolve,
                advance_to(3, TurnStep::Draw),
                ME.passes(),
                ME.counters(SAGA, CounterKind::Lore, 2),
                Action::activate_granted(P0, SAGA, 1),
                Resolve,
                ME.controls(CONSTRUCT, 1),
                ME.casts(Card::Ornithopter),
                Resolve,
                // Only two Plains are untapped, so X is 0 without a choice.
                ME.casts(WRATH),
                Resolve,
                ME.player_counters(ENERGY, 0),
                ME.controls(Card::Ornithopter, 0),
                THEM.controls(Card::MoxDiamond, 0),
                ME.controls(CONSTRUCT, 0),
                ME.controls(SAGA, 0),
                ME.controls(PLAINS, 4),
                THEM.controls(PLAINS, 1),
                ME.passes(),
            ]),
        // The same sweep without Urza's Saga, whose granted activation the oracles cannot
        // play: Nest Invader's printed trigger creates the Eldrazi Spawn token.
        Scenario::new("With X = 0, Wrath destroys an Eldrazi Spawn token and an Ornithopter")
            .interaction(&[Card::NestInvader, LIONS])
            .battlefield(P0, &[Card::Forest, PLAINS, PLAINS, PLAINS])
            .battlefield(P1, &[Card::Ornithopter, LIONS])
            .hand(P0, &[Card::NestInvader, WRATH])
            .actions(&[
                ME.casts(Card::NestInvader),
                Resolve,
                Resolve,
                ME.controls(SPAWN, 1),
                ME.casts(WRATH),
                ME.answers(DecisionKind::X, Pick::Number { n: 0 }),
                Resolve,
                ME.player_counters(ENERGY, 0),
                ME.controls(SPAWN, 0),
                THEM.controls(Card::Ornithopter, 0),
                THEM.controls(LIONS, 1),
                ME.controls(Card::NestInvader, 1),
            ]),
        // The 2024-06-07 ruling treats X as 0 on the battlefield. The charge counter also
        // keeps Chalice from triggering on Wrath, which has mana value 2 on the stack here.
        board(
            "Paying zero energy destroys a Chalice of the Void with a charge counter",
            TWO,
        )
        .interaction(&[LIONS, CHALICE])
        .permanents(
            P1,
            &[Permanent::new(CHALICE).counters(CounterKind::Charge, 1)],
        )
        .actions(&[
            ME.casts(WRATH),
            Resolve,
            THEM.has(Zone::Graveyard, CHALICE, 1),
            THEM.controls(Card::GrizzlyBears, 1),
            ME.controls(Card::Plains, 2),
        ]),
        board("Energy from before adds to the energy from X", THREE)
            .interaction(&[LIONS, TEFERI])
            .battlefield(P1, &[Card::HiredBlade, TEFERI])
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
                THEM.controls(TEFERI, 1),
                ME.controls(Card::Plains, 3),
            ]),
    ];
}

// Generated from the card store by `just card header`: notes go below the end marker.
//! Seasoned Cryomancer {1}{U}{U}
//! Creature — Human Wizard, 2/2
//!
//! When this creature enters, draw two cards, then discard two cards. When you discard one or more
//! nonland cards this way, tap up to that many target creatures and put a stun counter on each of
//! them.
//! {3}{U}{U}, Exile this card from your graveyard: Draw two cards.
// End of the generated card header.

use crate::prelude::*;

/// The nonland cards the enters ability discarded: whether there are any decides whether the
/// reflexive ability triggers, and how many is the most targets it may choose.
const NONLAND_DISCARDED: Objects =
    Objects::Matching(&Objects::Those, Filter::Not(&Filter::Types(Types::LAND)));

pub static CARD: CardDef = Printed::SeasonedCryomancer
    .abilities(&[
        when_enters(&sequence(&[
            draw(you(), 2),
            discard(you(), 2),
            reflexive_carrying(
                Condition::Compare(
                    Amount::Count(&NONLAND_DISCARDED),
                    Comparison::AtLeast,
                    Amount::Fixed(1),
                ),
                2,
                &Amount::Count(&NONLAND_DISCARDED),
            ),
        ])),
        Ability::activated(Cost::of(
            mana("{3}{U}{U}"),
            &[CostPart::This(CostAction::Exile)],
        ))
        .in_zones(ZoneSet::GRAVEYARD)
        .effect(&draw(you(), 2)),
        Ability::triggered(&Trigger::REFLEXIVE)
            .target(&TargetSpec::up_to_carried(
                TargetKind::Permanent,
                Filter::Types(Types::CREATURE),
            ))
            .effect(&sequence(&[
                Effect::Tap(target()),
                add_counters(target(), CounterKind::Stun, 1),
            ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CRYOMANCER: &str = Card::SeasonedCryomancer;

    /// P0's library, top first: the two cards the enters ability draws, then more for P0's
    /// later draw steps.
    const LAND_AND_SPELL: &[&str] = &[
        Card::Island,
        Prop::Artifact,
        Card::Island,
        Card::Island,
        Card::Island,
    ];

    /// Cryomancer cast with a Plains in hand, so the discard is a choice among three cards.
    const fn cast_with_plains(title: &'static str, library: &'static [&'static str]) -> Scenario {
        Scenario::new(title)
            .hand(P0, &[CRYOMANCER, Card::Plains])
            .battlefield(P0, &[Card::Island; 3])
            .battlefield(P1, &[Prop::Vanilla])
            .library(P0, library)
            .library(P1, &[Card::Island; 4])
    }

    pub const SCENARIOS: &[Scenario] = &[
        // One nonland card discarded allows up to one target: the opponent's creature is tapped
        // and gets a stun counter.
        cast_with_plains(
            "discarding a land and a nonland card stuns one creature",
            LAND_AND_SPELL,
        )
        .actions(&[
            ME.casts(CRYOMANCER),
            Resolve,
            Resolve,
            ME.picks(Card::Island),
            ME.picks(Prop::Artifact),
            ME.has(Zone::Hand, Card::Plains, 1),
            ME.target_count(1),
            ME.targets(Prop::Vanilla),
            Resolve,
            THEM.tapped(Prop::Vanilla, 1),
            THEM.counters(Prop::Vanilla, CounterKind::Stun, 1),
        ]),
        // Two lands discarded are no nonland cards: the reflexive ability does not trigger.
        cast_with_plains(
            "discarding two lands triggers nothing",
            &[Card::Island, Card::Island, Card::Island],
        )
        .actions(&[
            ME.casts(CRYOMANCER),
            Resolve,
            Resolve,
            ME.picks(Card::Island),
            ME.picks(Card::Plains),
            stack(0),
            THEM.tapped(Prop::Vanilla, 0),
            THEM.counters(Prop::Vanilla, CounterKind::Stun, 0),
        ]),
        // The stun counter comes off in its controller's next untap step instead of the creature
        // untapping, and it untaps in the untap step after that.
        cast_with_plains(
            "the stunned creature untaps on its second untap step",
            LAND_AND_SPELL,
        )
        .actions(&[
            ME.casts(CRYOMANCER),
            Resolve,
            Resolve,
            ME.picks(Card::Island),
            ME.picks(Prop::Artifact),
            ME.target_count(1),
            ME.targets(Prop::Vanilla),
            Resolve,
            advance_to(2, TurnStep::PrecombatMain),
            THEM.tapped(Prop::Vanilla, 1),
            THEM.counters(Prop::Vanilla, CounterKind::Stun, 0),
            advance_to(3, TurnStep::BeginningOfCombat),
            ME.passes(),
            ME.done_attacking(),
            advance_to(4, TurnStep::PrecombatMain),
            THEM.tapped(Prop::Vanilla, 0),
        ]),
        // {3}{U}{U}, exile it from the graveyard: draw two cards.
        Scenario::new("exiling it from the graveyard draws two cards")
            .graveyard(P0, &[CRYOMANCER])
            .battlefield(P0, &[Card::Island; 5])
            .library(P0, &[Card::Island; 3])
            .actions(&[
                ME.activates(CRYOMANCER, 1),
                Resolve,
                ME.has(Zone::Exile, CRYOMANCER, 1),
                ME.has_cards(Zone::Hand, 2),
            ]),
    ];
}

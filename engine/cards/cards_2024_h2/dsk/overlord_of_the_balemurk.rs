// Generated from the card store by `just card header`: notes go below the end marker.
//! Overlord of the Balemurk {3}{B}{B}
//! Enchantment Creature — Avatar Horror, 5/5
//!
//! Impending 5—{1}{B} (If you cast this spell for its impending cost, it enters with five time
//! counters and isn't a creature until the last is removed. At the beginning of your end step,
//! remove a time counter from it.)
//! Whenever this permanent enters or attacks, mill four cards, then you may return a non-Avatar
//! creature card or a planeswalker card from your graveyard to your hand.
// End of the generated card header.

use crate::prelude::*;

const RETURNABLE: Filter = Filter::AnyOf(&[
    Filter::All(&[
        Filter::Types(Types::CREATURE),
        Filter::Not(&Filter::Subtype(Subtype::Avatar)),
    ]),
    Filter::Types(Types::PLANESWALKER),
]);
const EFFECT: Effect = sequence(&[
    mill(you(), 4),
    may_choose(
        you(),
        cards_in(Zone::Graveyard, &Players::You, RETURNABLE),
        Prompt::new(Purpose::ReturnNonAvatarOrPlaneswalker)
            .most(1)
            .places(Place::Hand, Place::None),
    ),
    return_to_hand(those()),
]);

pub static CARD: CardDef = Printed::OverlordOfTheBalemurk
    .abilities(&[
        Ability::impending(),
        Ability::impending_countdown(),
        when_enters(&EFFECT),
        whenever_attacks(&EFFECT).in_paragraph_before(),
    ])
    .casting(&[CastingOption::Impending {
        cost: mana("{1}{B}"),
        counters: 5,
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    const OVERLORD: &str = Card::OverlordOfTheBalemurk;
    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Balemurk cast normally returns a creature")
            .hand(P0, &[OVERLORD])
            .battlefield(P0, &[Card::Swamp; 5])
            .graveyard(P1, &[Prop::Flier])
            .library(
                P0,
                &[
                    Prop::Vanilla,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .actions(&[
                ME.casts(OVERLORD),
                Resolve,
                Resolve,
                ME.yes(),
                ME.has(Zone::Hand, Prop::Vanilla, 1),
                THEM.has(Zone::Graveyard, Prop::Flier, 1),
            ]),
        Scenario::new("Balemurk returns a creature when it attacks")
            .battlefield(P0, &[OVERLORD])
            .graveyard(P1, &[Prop::Flier])
            .library(
                P0,
                &[
                    Prop::Vanilla,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .library(P1, &[Card::Island; 5])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(OVERLORD),
                Resolve,
                ME.yes(),
                ME.has(Zone::Hand, Prop::Vanilla, 1),
                THEM.has(Zone::Graveyard, Prop::Flier, 1),
            ]),
        Scenario::new("Balemurk cast for impending loses its time counters")
            .hand(P0, &[OVERLORD])
            .battlefield(P0, &[Card::Swamp; 2])
            .library(P0, &[Card::Island; 12])
            .library(P1, &[Card::Island; 12])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: OVERLORD,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                Resolve,
                Resolve,
                ME.creature(OVERLORD, false),
                ME.counters(OVERLORD, CounterKind::Time, 5),
                advance_to(1, TurnStep::End),
                Resolve,
                advance_to(3, TurnStep::End),
                Resolve,
                advance_to(5, TurnStep::End),
                Resolve,
                advance_to(7, TurnStep::End),
                Resolve,
                advance_to(9, TurnStep::End),
                Resolve,
                ME.counters(OVERLORD, CounterKind::Time, 0),
                ME.creature(OVERLORD, true),
                advance_to(10, TurnStep::Upkeep),
            ]),
        Scenario::new(
            "Impending Balemurk becomes a creature after Vampire Hexmage removes its counters",
        )
        .interaction(&[Card::VampireHexmage])
        .hand(P0, &[OVERLORD])
        .battlefield(P0, &[Card::Swamp, Card::Swamp, Card::VampireHexmage])
        .library(P0, &[Card::Island; 6])
        .library(P1, &[Card::Island; 6])
        .actions(&[
            Action::Cast {
                player: P0,
                card: OVERLORD,
                face: FaceIx::FRONT,
                costs: Castings::only(0),
            },
            Resolve,
            Resolve,
            ME.creature(OVERLORD, false),
            ME.counters(OVERLORD, CounterKind::Time, 5),
            ME.activates(Card::VampireHexmage, 0),
            ME.targets(OVERLORD),
            Resolve,
            ME.counters(OVERLORD, CounterKind::Time, 0),
            ME.creature(OVERLORD, true),
        ]),
    ];
}

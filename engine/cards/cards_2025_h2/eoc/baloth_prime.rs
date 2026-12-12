// Generated from the card store by `just card header`: notes go below the end marker.
//! Baloth Prime {3}{G}
//! Creature — Beast, 10/10
//!
//! This creature enters tapped with six stun counters on it. (If a permanent with a stun counter
//! would become untapped, remove one from it instead.)
//! Whenever you sacrifice a land, create a tapped 4/4 green Beast creature token and untap this
//! creature.
//! {4}, Sacrifice a land: You gain 2 life.
// End of the generated card header.

use crate::prelude::*;

const ENTERS: [Ability; 2] = enters_tapped_with_counters(&Replacement::enters_with_counters(
    CounterKind::Stun,
    &Amount::Fixed(6),
));

pub static BEAST: CardDef = Token::BeastToken.card();

pub static CARD: CardDef = Printed::BalothPrime
    .abilities(&[
        ENTERS[0],
        ENTERS[1],
        Ability::triggered(
            &const { Trigger::sacrifices(Players::You, vellum_card::Subject::A(land())) },
        )
        .effect(&sequence(&[
            create_tapped_tokens(you(), &BEAST, 1),
            Effect::Untap(this()),
        ])),
        Ability::activated(Cost::of(
            ManaCost::generic(4),
            &[CostPart::sacrifice(land())],
        ))
        .effect(&gain_life(you(), 2)),
    ])
    .card()
    .creating(&[&BEAST]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const PRIME: &str = Card::BalothPrime;
    const BEAST: &str = "Beast Token";

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Baloth Prime sees its own ability's land sacrifice and untaps")
            .permanents(
                P0,
                &[
                    Permanent::new(PRIME).tapped(),
                    Permanent::new(Card::Forest),
                    Permanent::new(Card::Forest),
                    Permanent::new(Card::Forest),
                    Permanent::new(Card::Forest),
                    Permanent::new(Card::Forest),
                ],
            )
            .actions(&[
                ME.activates(PRIME, 3),
                ME.picks(Card::Forest),
                ME.has(Zone::Graveyard, Card::Forest, 1),
                ME.tapped(PRIME, 1),
                stack(2),
                Resolve,
                ME.tapped(PRIME, 0),
                ME.controls(BEAST, 1),
                ME.tapped(BEAST, 1),
                ME.token_pt(BEAST, 4, 4),
                Resolve,
                ME.life(22),
            ]),
        Scenario::new("a stun counter on Baloth Prime is removed instead of untapping it")
            .permanents(
                P0,
                &[
                    Permanent::new(PRIME)
                        .tapped()
                        .counters(CounterKind::Stun, 2),
                    Permanent::new(Card::Forest),
                    Permanent::new(Card::Forest),
                    Permanent::new(Card::Forest),
                    Permanent::new(Card::Forest),
                    Permanent::new(Card::Forest),
                ],
            )
            .actions(&[
                ME.activates(PRIME, 3),
                ME.picks(Card::Forest),
                Resolve,
                ME.tapped(PRIME, 1),
                ME.counters(PRIME, CounterKind::Stun, 1),
                ME.controls(BEAST, 1),
            ]),
        Scenario::new("Baloth Prime sees a land sacrificed to pay for a spell")
            .interaction(&[Card::CropRotation])
            .battlefield(P0, &[Card::Forest; 5])
            .hand(P0, &[PRIME, Card::CropRotation])
            .library(P0, &[Card::Forest, Card::Forest])
            .actions(&[
                ME.casts(PRIME),
                Resolve,
                ME.counters(PRIME, CounterKind::Stun, 6),
                ME.casts(Card::CropRotation),
                ME.picks_up_to(Card::Forest),
                ME.counters(PRIME, CounterKind::Stun, 5),
                ME.controls(BEAST, 1),
                ME.tapped(BEAST, 1),
            ]),
        Scenario::new("an opponent's land sacrifice does not trigger Baloth Prime")
            .interaction(&[Card::ElvishReclaimer])
            .at(2, P1, TurnStep::PrecombatMain)
            .permanents(
                P0,
                &[Permanent::new(PRIME).tapped(), Permanent::new(Card::Forest)],
            )
            .battlefield(
                P1,
                &[
                    Card::ElvishReclaimer,
                    Card::Forest,
                    Card::Forest,
                    Card::Forest,
                ],
            )
            .actions(&[
                THEM.activates(Card::ElvishReclaimer, 1),
                THEM.picks(Card::Forest),
                THEM.has(Zone::Graveyard, Card::Forest, 1),
                stack(1),
                ME.controls(BEAST, 0),
                ME.tapped(PRIME, 1),
            ]),
    ];
}

// Generated from the card store by `just card header`: notes go below the end marker.
//! Ugin, Eye of the Storms {7}
//! Legendary Planeswalker — Ugin, loyalty 7
//!
//! When you cast this spell, exile up to one target permanent that's one or more colors.
//! Whenever you cast a colorless spell, exile up to one target permanent that's one or more colors.
//! +2: You gain 3 life and draw a card.
//! 0: Add {C}{C}{C}.
//! −11: Search your library for any number of colorless nonland cards, exile them, then shuffle.
//! Until end of turn, you may cast those cards without paying their mana costs.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::UginEyeOfTheStorms
    .abilities(&[
        Ability::triggered(&Trigger::CAST)
            .on_the_stack()
            .target(&TargetSpec::permanent(Filter::Colored).optional())
            .effect(&exile(target())),
        Ability::triggered(&Trigger::casts(Players::You, Filter::Colorless))
            .target(&TargetSpec::permanent(Filter::Colored).optional())
            .effect(&exile(target())),
        Ability::loyalty(2).effect(&sequence(&[gain_life(you(), 3), draw(you(), 1)])),
        Ability::loyalty(0).effect(&add_mana_of_kind(
            you(),
            ManaColor::Colorless,
            Amount::Fixed(3),
        )),
        Ability::loyalty(-11).effect(&sequence(&[
            search_zones(
                you(),
                &you(),
                &[Zone::Library],
                Filter::All(&[Filter::Colorless, nonland()]),
                Found::Exile,
            ),
            permit_cast(you(), those(), Duration::EndOfTurn, CastTerms::PLAIN.free()),
        ])),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const UGIN: &str = Card::UginEyeOfTheStorms;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Ugin's cast trigger exiles a colored permanent before Ugin resolves")
            .hand(P0, &[UGIN])
            .battlefield(P0, &[Card::Plains; 7])
            .battlefield(P1, &[Prop::Vanilla, Prop::ColorlessCreature])
            .actions(&[
                ME.casts(UGIN),
                ME.target_count(1),
                stack(2),
                Resolve,
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                THEM.controls(Prop::ColorlessCreature, 1),
                ME.controls(UGIN, 0),
                Resolve,
                ME.controls(UGIN, 1),
                ME.has_loyalty(UGIN, 7),
            ]),
        Scenario::new("A spell cast while Ugin is on the stack does not trigger his cast trigger")
            .hand(P0, &[UGIN])
            .battlefield(P0, &[Card::Plains; 7])
            .hand(P1, &[Prop::FlashCreature])
            .battlefield(
                P1,
                &[
                    Card::Swamp,
                    Card::Swamp,
                    Card::Swamp,
                    Prop::Vanilla,
                    Prop::Flier,
                ],
            )
            .actions(&[
                ME.casts(UGIN),
                ME.target_count(1),
                ME.targets(Prop::Vanilla),
                // Everything on the stack resolves: the creature, Ugin's trigger and Ugin.
                THEM.casts(Prop::FlashCreature),
                THEM.controls(Prop::FlashCreature, 1),
                stack(0),
                THEM.controls(Prop::Flier, 1),
                THEM.has(Zone::Exile, Prop::Vanilla, 1),
                ME.controls(UGIN, 1),
            ]),
        Scenario::new(
            "Casting a colorless spell exiles a colored permanent, a colored spell does not",
        )
        .permanents(
            P0,
            &[Permanent::new(UGIN).counters(CounterKind::Loyalty, 7)],
        )
        .hand(P0, &[Prop::Equipment, Prop::Flier])
        .battlefield(P0, &[Card::Plains; 4])
        .battlefield(P1, &[Prop::Vanilla])
        .actions(&[
            ME.casts(Prop::Flier),
            stack(1),
            Resolve,
            THEM.controls(Prop::Vanilla, 1),
            ME.casts(Prop::Equipment),
            ME.target_count(1),
            ME.targets(Prop::Vanilla),
            stack(2),
            Resolve,
            THEM.has(Zone::Exile, Prop::Vanilla, 1),
        ]),
        Scenario::new("Ugin's +2 gains 3 life and draws a card")
            .permanents(
                P0,
                &[Permanent::new(UGIN).counters(CounterKind::Loyalty, 7)],
            )
            .library(P0, &[Card::Island, Card::Plains])
            .actions(&[
                ME.activates(UGIN, 2),
                Resolve,
                ME.life(23),
                ME.has(Zone::Hand, Card::Island, 1),
                ME.has_loyalty(UGIN, 9),
            ]),
        Scenario::new("Ugin's 0 adds three colorless mana")
            .permanents(
                P0,
                &[Permanent::new(UGIN).counters(CounterKind::Loyalty, 7)],
            )
            .actions(&[
                ME.activates(UGIN, 3),
                Resolve,
                ME.mana(ManaColor::Colorless, 3),
                ME.has_loyalty(UGIN, 7),
            ]),
        Scenario::new("Ugin's −11 exiles colorless nonland cards and leaves the rest")
            .permanents(
                P0,
                &[Permanent::new(UGIN).counters(CounterKind::Loyalty, 11)],
            )
            .library(
                P0,
                &[
                    Prop::Equipment,
                    Prop::Vanilla,
                    Prop::ColorlessCreature,
                    Card::Plains,
                    Prop::Equipment,
                ],
            )
            .actions(&[
                ME.activates(UGIN, 4),
                Resolve,
                ME.picks_up_to(Prop::Equipment),
                ME.picks_up_to(Prop::Equipment),
                ME.picks_up_to(Prop::ColorlessCreature),
                ME.has(Zone::Exile, Prop::Equipment, 2),
                ME.has(Zone::Exile, Prop::ColorlessCreature, 1),
                ME.has(Zone::Library, Prop::Vanilla, 1),
                ME.has(Zone::Library, Card::Plains, 1),
            ]),
        Scenario::new("Ugin's −11 lets its controller cast an exiled card without paying")
            .permanents(
                P0,
                &[Permanent::new(UGIN).counters(CounterKind::Loyalty, 11)],
            )
            .library(P0, &[Prop::Equipment, Card::Plains])
            .actions(&[
                ME.activates(UGIN, 4),
                Resolve,
                ME.picks_up_to(Prop::Equipment),
                ME.casts(Prop::Equipment),
                Resolve,
                ME.controls(Prop::Equipment, 1),
            ]),
    ];
}

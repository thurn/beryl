// Generated from the card store by `just card header`: notes go below the end marker.
//! Allosaurus Shepherd {G}
//! Creature — Elf Shaman, 1/1
//!
//! This spell can't be countered.
//! Green spells you control can't be countered.
//! {4}{G}{G}: Until end of turn, each Elf creature you control has base power and toughness 5/5 and
//! becomes a Dinosaur in addition to its other creature types.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::AllosaurusShepherd
    .abilities(&[
        Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::Counter(Objects::This),
            when: When::Never,
        }),
        Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::Counter(Objects::All {
                zone: Zone::Stack,
                filter: Filter::Colors(Colors::GREEN),
            }),
            when: When::Never,
        }),
        Ability::activated(Cost::mana(mana("{4}{G}{G}"))).effect(&modify(
            permanents(Filter::All(&[
                creature(),
                Filter::Subtype(Subtype::Elf),
                yours(),
            ])),
            &[
                Modification::SetBasePt(&Amount::Fixed(5), &Amount::Fixed(5)),
                Modification::AddSubtype(Subtype::Dinosaur),
            ],
            Duration::EndOfTurn,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SHEPHERD: &str = Card::AllosaurusShepherd;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("The Shepherd survives a counterspell on the stack")
            .battlefield(P0, &[Card::Forest])
            .hand(P0, &[SHEPHERD])
            .battlefield(P1, &[Card::Island; 2])
            .hand(P1, &[Prop::Instant])
            .actions(&[
                ME.casts(SHEPHERD),
                THEM.casts(Prop::Instant),
                Resolve,
                ME.controls(SHEPHERD, 1),
            ]),
        Scenario::new("Dissolve still scries when it targets a protected green spell")
            .interaction(&[Card::Dissolve])
            .battlefield(P0, &[SHEPHERD, Card::Forest, Card::Forest])
            .hand(P0, &[Prop::GreenCreature])
            .battlefield(P1, &[Card::Island; 3])
            .hand(P1, &[Card::Dissolve])
            .actions(&[
                ME.casts(Prop::GreenCreature),
                THEM.casts(Card::Dissolve),
                Resolve,
                THEM.deciding(DecisionKind::ChooseUpTo, 2),
                THEM.done_picking(),
                ME.controls(Prop::GreenCreature, 1),
            ]),
        Scenario::new("The opponent's green spell can still be countered")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[SHEPHERD, Card::Island, Card::Island])
            .hand(P0, &[Prop::Instant])
            .battlefield(P1, &[Card::Forest; 2])
            .hand(P1, &[Prop::GreenCreature])
            .actions(&[
                THEM.casts(Prop::GreenCreature),
                ME.casts(Prop::Instant),
                THEM.has(Zone::Graveyard, Prop::GreenCreature, 1),
            ]),
        Scenario::new("A nongreen spell can still be countered")
            .battlefield(P0, &[SHEPHERD, Card::Island, Card::Island])
            .hand(P0, &[Prop::Vanilla])
            .battlefield(P1, &[Card::Island; 2])
            .hand(P1, &[Prop::Instant])
            .actions(&[
                ME.casts(Prop::Vanilla),
                THEM.casts(Prop::Instant),
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
        Scenario::new("The Shepherd sets base stats and keeps counters and Elf abilities")
            .interaction(&[Card::Diminish, Card::GiantGrowth, Card::GaeasHerald])
            .permanents(
                P0,
                &[
                    Permanent::new(SHEPHERD)
                        .sick()
                        .counters(CounterKind::PlusOne, 1),
                    Permanent::new(Prop::Vanilla).sick(),
                ],
            )
            .battlefield(P0, &[Card::Forest; 13])
            .hand(P0, &[Card::GiantGrowth])
            .battlefield(P1, &[Card::Island, Card::GaeasHerald])
            .hand(P1, &[Card::Diminish])
            .actions(&[
                ME.casts(Card::GiantGrowth),
                ME.targets(SHEPHERD),
                ME.passes(),
                THEM.casts(Card::Diminish),
                THEM.targets(SHEPHERD),
                Resolve,
                Resolve,
                ME.pt(SHEPHERD, 5, 5),
                ME.activates(SHEPHERD, 2),
                Resolve,
                ME.pt(SHEPHERD, 9, 9),
                ME.has_subtype(SHEPHERD, Subtype::Elf, true),
                ME.has_subtype(SHEPHERD, Subtype::Dinosaur, true),
                ME.pt(Prop::Vanilla, 2, 1),
                THEM.pt(Card::GaeasHerald, 1, 1),
                ME.activates(SHEPHERD, 2),
                Resolve,
                ME.pt(SHEPHERD, 9, 9),
                advance_to(2, TurnStep::Upkeep),
                ME.pt(SHEPHERD, 2, 2),
                ME.has_subtype(SHEPHERD, Subtype::Dinosaur, false),
            ]),
    ];
}

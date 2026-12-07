// Generated from the card store by `just card header`: notes go below the end marker.
//! Eye of Ugin
//! Legendary Land
//!
//! Colorless Eldrazi spells you cast cost {2} less to cast.
//! {7}, {T}: Search your library for a colorless creature card, reveal it, put it into your hand,
//! then shuffle.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::EyeOfUgin
    .abilities(&[
        Ability::rule_change(&RuleChange::spell_costs(
            Players::You,
            Filter::All(&[Filter::Colorless, Filter::Subtype(Subtype::Eldrazi)]),
            SpellCost::Less(2),
        )),
        Ability::activated(Cost::of(ManaCost::generic(7), &[CostPart::TAP])).effect(&search(
            you(),
            Filter::All(&[Filter::Colorless, creature()]),
            Found::RevealToHand,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const EYE: &str = Card::EyeOfUgin;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Eye of Ugin reduces the generic cost of a colorless Eldrazi by two")
            .interaction(&[Card::GlaringFleshraker, Card::StripMine])
            .battlefield(P0, &[EYE, Card::StripMine])
            .hand(P0, &[Card::GlaringFleshraker])
            .actions(&[
                ME.casts(Card::GlaringFleshraker),
                ME.tapped(Card::StripMine, 1),
                Resolve,
                ME.controls(Card::GlaringFleshraker, 1),
            ]),
        Scenario::new("Eye of Ugin reduces an Eldrazi spell with devoid")
            .interaction(&[Card::SowingMycospawn])
            .battlefield(P0, &[EYE, Card::Forest, Card::Forest])
            .hand(P0, &[Card::SowingMycospawn])
            .actions(&[
                ME.casts(Card::SowingMycospawn),
                ME.tapped(Card::Forest, 2),
                Resolve,
                ME.picks_up_to(Card::Island),
                Resolve,
                ME.controls(Card::SowingMycospawn, 1),
            ]),
        Scenario::new("Eye of Ugin lets its controller cast a colorless changeling for free")
            .interaction(&[Card::UniversalAutomaton])
            .battlefield(P0, &[EYE])
            .hand(P0, &[Card::UniversalAutomaton])
            .actions(&[
                ME.casts(Card::UniversalAutomaton),
                Resolve,
                ME.controls(Card::UniversalAutomaton, 1),
            ]),
        Scenario::new("Eye of Ugin leaves an opponent's Eldrazi spell cost intact")
            .interaction(&[Card::UniversalAutomaton])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[EYE])
            .battlefield(P1, &[Card::Plains])
            .hand(P1, &[Card::UniversalAutomaton])
            .actions(&[
                THEM.casts(Card::UniversalAutomaton),
                THEM.tapped(Card::Plains, 1),
                Resolve,
                THEM.controls(Card::UniversalAutomaton, 1),
            ]),
        Scenario::new("Eye of Ugin leaves a colored changeling's generic cost intact")
            .interaction(&[Card::WoodlandChangeling])
            .battlefield(P0, &[EYE, Card::Forest, Card::Forest])
            .hand(P0, &[Card::WoodlandChangeling])
            .actions(&[
                ME.casts(Card::WoodlandChangeling),
                ME.tapped(Card::Forest, 2),
                Resolve,
                ME.controls(Card::WoodlandChangeling, 1),
            ]),
        Scenario::new("Eye of Ugin leaves Chalice of the Void's cost intact")
            .interaction(&[Card::ChaliceOfTheVoid])
            .battlefield(P0, &[EYE, Card::Plains, Card::Plains])
            .hand(P0, &[Card::ChaliceOfTheVoid])
            .actions(&[
                ME.casts(Card::ChaliceOfTheVoid),
                ME.x(1),
                ME.tapped(Card::Plains, 2),
                Resolve,
                ME.counters(Card::ChaliceOfTheVoid, CounterKind::Charge, 1),
            ]),
        Scenario::new("Eye of Ugin supplies no mana")
            .battlefield(P0, &[EYE, Card::Island])
            .hand(P0, &[Prop::Vanilla, Card::Plains])
            .actions(&[
                // The main phase offers playing the Plains or passing.
                ME.deciding(DecisionKind::Priority, 2),
                ME.has(Zone::Hand, Prop::Vanilla, 1),
            ]),
        Scenario::new("Eye of Ugin searches for a colorless creature card")
            .interaction(&[Card::UniversalAutomaton])
            .battlefield(
                P0,
                &[
                    EYE,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                    Card::Plains,
                ],
            )
            .library(
                P0,
                &[
                    Prop::Vanilla,
                    Prop::Equipment,
                    Prop::ColorlessCreature,
                    Card::UniversalAutomaton,
                ],
            )
            .actions(&[
                ME.activates(EYE, 1),
                ME.tapped(EYE, 1),
                ME.tapped(Card::Plains, 7),
                Resolve,
                ME.deciding(DecisionKind::ChooseUpTo, 3),
                ME.picks_up_to(Prop::ColorlessCreature),
                ME.has(Zone::Hand, Prop::ColorlessCreature, 1),
                ME.has_cards(Zone::Library, 3),
            ]),
    ];
}

// Generated from the card store by `just card header`: notes go below the end marker.
//! Yawgmoth, Thran Physician {2}{B}{B}
//! Legendary Creature — Human Cleric, 2/4
//!
//! Protection from Humans
//! Pay 1 life, Sacrifice another creature: Put a -1/-1 counter on up to one target creature and
//! draw a card.
//! {B}{B}, Discard a card: Proliferate. (Choose any number of permanents and/or players, then give
//! each another counter of each kind already there.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::YawgmothThranPhysician
    .abilities(&[
        Ability::static_ability(&LayerSpec {
            affected: this(),
            condition: None,
            modifications: &[Modification::AddProtection(Protection::From(
                SourceClass::Subtype(Subtype::Human),
            ))],
        }),
        Ability::activated(Cost::of_parts(&[
            CostPart::Life(1),
            CostPart::sacrifice_another(creature()),
        ]))
        .target(&TargetSpec::up_to_one(TargetKind::Permanent, creature()))
        .effect(&sequence(&[
            add_counters(target(), CounterKind::MinusOne, 1),
            draw(you(), 1),
        ])),
        Ability::activated(Cost::of(mana("{B}{B}"), &[CostPart::discard(Filter::Any)]))
            .effect(&Effect::Proliferate),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const YAWGMOTH: &str = Card::YawgmothThranPhysician;

    pub const SCENARIOS: &[Scenario] = &[
        // The target is "up to one", so the ability can be activated with none and still draws.
        Scenario::new("Yawgmoth's first ability with no target draws a card")
            .battlefield(P0, &[YAWGMOTH, Prop::Vanilla])
            .library(P0, &[Card::Island, Card::Island])
            .actions(&[
                ME.activates(YAWGMOTH, 1),
                ME.target_count(0),
                stack(1),
                Resolve,
                ME.life(19),
                ME.has_cards(Zone::Hand, 1),
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
            ]),
        Scenario::new("Yawgmoth's first ability puts a -1/-1 counter on its target")
            .battlefield(P0, &[YAWGMOTH, Prop::Vanilla])
            .battlefield(P1, &[Prop::GreenWhiteCreature])
            .library(P0, &[Card::Island, Card::Island])
            .actions(&[
                ME.activates(YAWGMOTH, 1),
                ME.target_count(1),
                ME.targets(Prop::GreenWhiteCreature),
                stack(1),
                Resolve,
                ME.has_cards(Zone::Hand, 1),
                THEM.counters(Prop::GreenWhiteCreature, CounterKind::MinusOne, 1),
                THEM.pt(Prop::GreenWhiteCreature, 2, 2),
            ]),
        // CR 702.16f: a Human can't block Yawgmoth.
        Scenario::new("A Human can't block Yawgmoth")
            .battlefield(P0, &[YAWGMOTH])
            .battlefield(P1, &[Prop::FlashCreature])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(YAWGMOTH),
                THEM.life(18),
            ]),
        // Proliferate lets its controller choose each player and permanent: the poisoned opponent
        // and their creature with a -1/-1 counter, but not their own stunned permanent.
        Scenario::new("Yawgmoth proliferates an opponent's poison and -1/-1 counters")
            .permanents(
                P0,
                &[
                    Permanent::new(YAWGMOTH),
                    Permanent::new(Card::Swamp),
                    Permanent::new(Card::Swamp),
                    Permanent::new(Prop::Vanilla).counters(CounterKind::Stun, 1),
                ],
            )
            .permanents(
                P1,
                &[Permanent::new(Prop::GreenWhiteCreature).counters(CounterKind::MinusOne, 1)],
            )
            .player_counters(
                P1,
                &[Counters {
                    kind: CounterKind::Poison,
                    count: 1,
                }],
            )
            .hand(P0, &[Card::Island])
            .actions(&[
                ME.activates(YAWGMOTH, 2),
                stack(1),
                Resolve,
                ME.answers(DecisionKind::ChooseUpTo, Pick::Player { player: P1 }),
                ME.answers(
                    DecisionKind::ChooseUpTo,
                    Pick::Card {
                        card: Prop::GreenWhiteCreature,
                    },
                ),
                ME.answers(DecisionKind::ChooseUpTo, Pick::Done),
                THEM.player_counters(CounterKind::Poison, 2),
                THEM.counters(Prop::GreenWhiteCreature, CounterKind::MinusOne, 2),
                ME.counters(Prop::Vanilla, CounterKind::Stun, 1),
                ME.has(Zone::Graveyard, Card::Island, 1),
            ]),
        Scenario::new("Yawgmoth's proliferate can choose nothing")
            .permanents(
                P0,
                &[
                    Permanent::new(YAWGMOTH),
                    Permanent::new(Card::Swamp),
                    Permanent::new(Card::Swamp),
                ],
            )
            .permanents(
                P1,
                &[Permanent::new(Prop::GreenWhiteCreature).counters(CounterKind::MinusOne, 1)],
            )
            .hand(P0, &[Card::Island])
            .actions(&[
                ME.activates(YAWGMOTH, 2),
                stack(1),
                Resolve,
                ME.answers(DecisionKind::ChooseUpTo, Pick::Done),
                THEM.counters(Prop::GreenWhiteCreature, CounterKind::MinusOne, 1),
            ]),
        // CR 704.5q: the -1/-1 counter and the +1/+1 counter are removed as a pair.
        Scenario::new("A -1/-1 counter from Yawgmoth cancels a +1/+1 counter")
            .permanents(
                P0,
                &[Permanent::new(YAWGMOTH), Permanent::new(Prop::Vanilla)],
            )
            .permanents(
                P1,
                &[Permanent::new(Prop::GreenWhiteCreature).counters(CounterKind::PlusOne, 1)],
            )
            .library(P0, &[Card::Island, Card::Island])
            .actions(&[
                ME.activates(YAWGMOTH, 1),
                ME.target_count(1),
                ME.targets(Prop::GreenWhiteCreature),
                stack(1),
                Resolve,
                THEM.counters(Prop::GreenWhiteCreature, CounterKind::PlusOne, 0),
                THEM.counters(Prop::GreenWhiteCreature, CounterKind::MinusOne, 0),
                THEM.pt(Prop::GreenWhiteCreature, 3, 3),
            ]),
        // The ability doesn't resolve if its only chosen target is illegal, so no card is drawn.
        Scenario::new("Yawgmoth's ability with an illegal target draws nothing")
            .battlefield(P0, &[YAWGMOTH, Prop::Vanilla, Prop::GreenCreature])
            .battlefield(P1, &[Card::Island; 3])
            .hand(P1, &[Prop::Removal])
            .library(P0, &[Card::Island, Card::Island])
            .actions(&[
                ME.activates(YAWGMOTH, 1),
                ME.target_count(1),
                ME.targets(Prop::GreenCreature),
                ME.picks(Prop::Vanilla),
                stack(1),
                ME.passes(),
                THEM.casts(Prop::Removal),
                THEM.targets(Prop::GreenCreature),
                stack(2),
                Resolve,
                stack(1),
                Resolve,
                ME.has_cards(Zone::Hand, 1),
            ]),
    ];
}

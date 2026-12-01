// Generated from the card store by `just card header`: notes go below the end marker.
//! Fable of the Mirror-Breaker {2}{R}
//! Enchantment — Saga
//!
//! (As this Saga enters and after your draw step, add a lore counter.)
//! I — Create a 2/2 red Goblin Shaman creature token with "Whenever this token attacks, create a
//! Treasure token."
//! II — You may discard up to two cards. If you do, draw that many cards.
//! III — Exile this Saga, then return it to the battlefield transformed under your control.
//!
//! Reflection of Kiki-Jiki
//! Enchantment Creature — Goblin Shaman, 2/2
//!
//! {1}, {T}: Create a token that's a copy of another target nonlegendary creature you control,
//! except it has haste. Sacrifice it at the beginning of the next end step.
// End of the generated card header.

use crate::prelude::*;

use crate::tokens::TREASURE;

pub static GOBLIN: CardDef = Token::GoblinShamanToken
    .abilities(&[whenever_attacks(&create_tokens(you(), &TREASURE, 1))])
    .card()
    .creating(&[&TREASURE]);

pub static CARD: CardDef = card_with_shape(
    Card::FableOfTheMirrorBreaker,
    PrintedShape::FableOfTheMirrorBreaker,
    &[
        Printed::FableOfTheMirrorBreaker.abilities(&[
            Ability::chapter(1).effect(&create_tokens(you(), &GOBLIN, 1)),
            Ability::chapter(2).effect(&sequence(&[
                discard_up_to(you(), 2),
                if_then(
                    Condition::Did,
                    &Effect::Draw {
                        player: Players::You,
                        count: Amount::ThatMany,
                    },
                ),
            ])),
            Ability::chapter(3).effect(&sequence(&[
                exile(this()),
                return_transformed_under(those(), you()),
            ])),
        ]),
        Printed::ReflectionOfKikiJiki
            .abilities(&[
                Ability::activated(Cost::of(ManaCost::generic(1), &[CostPart::TAP]))
                    .target(
                        &TargetSpec::permanent(Filter::All(&[
                            creature(),
                            yours(),
                            Filter::Not(&Filter::Supertypes(Supertypes::LEGENDARY)),
                        ]))
                        .other(),
                    )
                    .effect(&sequence(&[
                        create_copy_except(you(), target(), ExceptIx::new(0)),
                        delay_with(1, those()),
                    ])),
                Ability::triggered(&Trigger::step(TurnStep::End, Players::EachPlayer).next())
                    .effect(&sacrifice(carried_objects_you_control())),
            ])
            .excepts(&[CopyException(&[CopyChange::AddKeywords(Keywords::HASTE)])]),
    ],
)
.creating(&[&GOBLIN]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use crate::tokens::TREASURE_TOKEN;

    const FABLE: &str = Card::FableOfTheMirrorBreaker;
    const GOBLIN: &str = "Goblin Shaman Token";
    const REFLECTION: &str = "Reflection of Kiki-Jiki";

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("The Saga creates an attacking Goblin and transforms")
            .battlefield(P0, &[Card::Mountain; 3])
            .hand(P0, &[FABLE, Card::Plains])
            .library(P0, &[Card::Island; 4])
            .library(P1, &[Card::Island; 4])
            .actions(&[
                ME.casts(FABLE),
                Resolve,
                Resolve,
                ME.controls(GOBLIN, 1),
                advance_to(3, TurnStep::PrecombatMain),
                Resolve,
                ME.done_picking(),
                advance_to(3, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(GOBLIN),
                advance_to(3, TurnStep::DeclareAttackers),
                Resolve,
                ME.controls(TREASURE_TOKEN, 1),
                THEM.controls(TREASURE_TOKEN, 0),
                advance_to(5, TurnStep::PrecombatMain),
                Resolve,
                ME.controls(REFLECTION, 1),
                ME.creature(REFLECTION, true),
            ]),
        Scenario::new("A stolen Fable returns under its chapter controller")
            .interaction(&[Card::ControlMagic, Card::Opalescence])
            .battlefield(
                P0,
                &[
                    Card::Opalescence,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .hand(P0, &[Card::ControlMagic])
            .permanents(P1, &[Permanent::new(FABLE).counters(CounterKind::Lore, 2)])
            .library(P0, &[Card::Plains; 2])
            .library(P1, &[Card::Island; 2])
            .actions(&[
                ME.casts(Card::ControlMagic),
                Resolve,
                ME.controls(FABLE, 1),
                advance_to(3, TurnStep::PrecombatMain),
                Resolve,
                ME.controls(REFLECTION, 1),
                THEM.controls(REFLECTION, 0),
            ]),
        Scenario::new("Chapter two discards one and draws one")
            .permanents(P0, &[Permanent::new(FABLE).counters(CounterKind::Lore, 1)])
            .hand(P0, &[Card::Mountain, Card::Plains])
            .library(P0, &[Card::Island; 4])
            .at(3, P0, TurnStep::Draw)
            .actions(&[
                advance_to(3, TurnStep::PrecombatMain),
                Resolve,
                ME.picks_up_to(Card::Mountain),
                ME.done_picking(),
                ME.has(Zone::Graveyard, Card::Mountain, 1),
                ME.has_cards(Zone::Hand, 2),
            ]),
        Scenario::new("Chapter two discards two and draws two")
            .permanents(P0, &[Permanent::new(FABLE).counters(CounterKind::Lore, 1)])
            .hand(P0, &[Card::Mountain, Card::Plains])
            .library(P0, &[Card::Island; 4])
            .at(3, P0, TurnStep::Draw)
            .actions(&[
                advance_to(3, TurnStep::PrecombatMain),
                Resolve,
                ME.picks_up_to(Card::Mountain),
                ME.picks_up_to(Card::Plains),
                ME.has(Zone::Graveyard, Card::Mountain, 1),
                ME.has(Zone::Graveyard, Card::Plains, 1),
                ME.has_cards(Zone::Hand, 2),
            ]),
        Scenario::new("Reflection creates a hasty copy and sacrifices it")
            .permanents(
                P0,
                &[
                    Permanent::new(FABLE).transformed(),
                    Permanent::new(Prop::Vanilla).tapped(),
                    Permanent::new(Card::Island),
                ],
            )
            .actions(&[
                ME.activates(REFLECTION, 0),
                Resolve,
                ME.controls(Prop::Vanilla, 2),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(Prop::Vanilla),
                advance_to(1, TurnStep::DeclareAttackers),
                ME.attacking(Prop::Vanilla, 1),
                advance_to(1, TurnStep::End),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
            ]),
        Scenario::new("Fable chapter III with Containment Priest exiles Reflection of Kiki-Jiki")
            .interaction(&[Card::ContainmentPriest])
            .permanents(P0, &[Permanent::new(FABLE).counters(CounterKind::Lore, 2)])
            .battlefield(P1, &[Card::ContainmentPriest])
            .at(3, P0, TurnStep::Draw)
            .actions(&[
                advance_to(3, TurnStep::PrecombatMain),
                Resolve,
                ME.has(Zone::Exile, FABLE, 1),
                ME.controls(REFLECTION, 0),
            ]),
        Scenario::new("Reflection copying a creature with Doubling Season sacrifices both copies")
            .interaction(&[Card::DoublingSeason])
            .at(1, P0, TurnStep::PostcombatMain)
            .permanents(
                P0,
                &[
                    Permanent::new(FABLE).transformed(),
                    Permanent::new(Card::DoublingSeason),
                    Permanent::new(Prop::Vanilla),
                    Permanent::new(Card::Island),
                ],
            )
            .actions(&[
                ME.activates(REFLECTION, 0),
                Resolve,
                ME.controls(Prop::Vanilla, 3),
                advance_to(1, TurnStep::End),
                Resolve,
                ME.controls(Prop::Vanilla, 1),
            ]),
    ];
}

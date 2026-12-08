// Generated from the card store by `just card header`: notes go below the end marker.
//! It That Heralds the End {1}{C}
//! Creature — Eldrazi Drone, 2/2
//!
//! Colorless spells you cast with mana value 7 or greater cost {1} less to cast.
//! Other colorless creatures you control get +1/+1.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ItThatHeraldsTheEnd
    .abilities(&[
        Ability::rule_change(&RuleChange::spell_costs(
            Players::You,
            Filter::All(&[Filter::Colorless, Filter::Not(&Filter::ManaValueAtMost(6))]),
            SpellCost::Less(1),
        )),
        Ability::static_ability(&LayerSpec {
            affected: Objects::Other(&permanents(Filter::All(&[
                Filter::Colorless,
                creature_you_control(),
            ]))),
            condition: None,
            modifications: &[Modification::ModifyPt(1, 1)],
        }),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const HERALD: &str = Card::ItThatHeraldsTheEnd;
    const TOMB: &str = Card::AncientTomb;
    const COMMAND: &str = Card::KozileksCommand;
    const DEVOURER: &str = Card::DevourerOfDestiny;

    const fn command_at_x_five(
        name: &'static str,
        battlefield: &'static [&'static str],
    ) -> Scenario {
        const ACTIONS: &[Action] = &[
            ME.casts(COMMAND),
            ME.answers(DecisionKind::Mode, Pick::Number { n: 0 }),
            ME.answers(DecisionKind::Mode, Pick::Number { n: 3 }),
            ME.x(5),
            ME.targets_player(ME),
            Resolve,
            ME.controls("Eldrazi Spawn Token", 5),
        ];
        Scenario::new(name)
            .interaction(&[COMMAND, TOMB])
            .battlefield(P0, battlefield)
            .hand(P0, &[COMMAND])
            .actions(ACTIONS)
    }

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Herald buffs other colorless creatures including creatures with devoid")
            .interaction(&[Card::EldraziLinebreaker])
            .battlefield(
                P0,
                &[
                    HERALD,
                    Card::EldraziLinebreaker,
                    Prop::ColorlessCreature,
                    Prop::Vanilla,
                ],
            )
            .battlefield(P1, &[Prop::ColorlessCreature])
            .hand(P0, &[Card::Island])
            .actions(&[
                ME.pt(HERALD, 2, 2),
                ME.pt(Card::EldraziLinebreaker, 4, 4),
                ME.pt(Prop::ColorlessCreature, 1, 3),
                ME.pt(Prop::Vanilla, 2, 1),
                THEM.pt(Prop::ColorlessCreature, 0, 2),
                ME.plays(Card::Island),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.pt(Prop::Vanilla, 4, 1),
            ]),
        Scenario::new("Herald lets a seven-mana colorless spell be cast for six")
            .interaction(&[DEVOURER, TOMB])
            .battlefield(P0, &[HERALD, TOMB, TOMB, Card::Island, Card::Island])
            .hand(P0, &[DEVOURER])
            .actions(&[
                ME.casts(DEVOURER),
                ME.tapped(TOMB, 2),
                ME.tapped(Card::Island, 2),
                Resolve,
                ME.pt(DEVOURER, 7, 7),
            ]),
        Scenario::new("Herald leaves a colorless spell below mana value seven at full cost")
            .interaction(&[Card::EndlessOne])
            .battlefield(P0, &[HERALD, Card::Island, Card::Island, Card::Island])
            .hand(P0, &[Card::EndlessOne])
            .actions(&[
                ME.casts(Card::EndlessOne),
                ME.x(3),
                ME.tapped(Card::Island, 3),
                Resolve,
                ME.pt(Card::EndlessOne, 4, 4),
            ]),
        command_at_x_five(
            "One Herald lets six mana cast Kozilek's Command for X equals five",
            &[HERALD, TOMB, TOMB, Card::Island, Card::Island],
        ),
        command_at_x_five(
            "Two Heralds let five mana cast Kozilek's Command for X equals five",
            &[HERALD, HERALD, TOMB, TOMB, Card::Island],
        ),
    ];
}

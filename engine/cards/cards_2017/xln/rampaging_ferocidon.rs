// Generated from the card store by `just card header`: notes go below the end marker.
//! Rampaging Ferocidon {2}{R}
//! Creature — Dinosaur, 3/3
//!
//! Menace
//! Players can't gain life.
//! Whenever another creature enters, this creature deals 1 damage to that creature's controller.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::RampagingFerocidon
    .keywords(Keywords::MENACE)
    .abilities(&[
        Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::Player(PlayerRules::CANT_GAIN_LIFE),
            when: When::AsUsual,
        }),
        Ability::triggered(&Trigger::of(
            TriggerEvent::Enters,
            vellum_card::Subject::Another(creature()),
        ))
        .effect(&deal_damage_to(controller_of(Objects::TriggeredOn), 1)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const FEROCIDON: &str = Card::RampagingFerocidon;
    const GRISELBRAND: &str = Card::Griselbrand;
    const DRAGON: &str = Card::WorldgorgerDragon;

    pub const SCENARIOS: &[Scenario] = &[
        // Lifelink damage is still dealt, and its controller gains no life. Below 7 life,
        // Griselbrand's ability is not offered, so no priority interrupts combat, and the
        // life totals are read at the opponent's next turn.
        Scenario::new("an opponent's lifelink attacker gains no life")
            .interaction(&[GRISELBRAND])
            .battlefield(P0, &[GRISELBRAND])
            .life(P0, 6)
            .permanents(P1, &[Permanent::new(FEROCIDON).tapped()])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(GRISELBRAND),
                THEM.life(13),
                ME.life(6),
            ]),
        Scenario::new("Ferocidon's controller can't gain life either")
            .interaction(&[GRISELBRAND])
            .battlefield(P0, &[FEROCIDON, GRISELBRAND])
            .life(P0, 6)
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(GRISELBRAND),
                ME.done_attacking(),
                THEM.life(13),
                ME.life(6),
            ]),
        // The sorcery puts Ferocidon into its owner's library before its controller gains
        // 3 life, so nothing stops the gain any more.
        Scenario::new("Ferocidon leaving lets its controller gain life again")
            .battlefield(P0, &[Card::Plains])
            .hand(P0, &[Prop::Sorcery])
            .battlefield(P1, &[FEROCIDON])
            .actions(&[
                ME.casts(Prop::Sorcery),
                Resolve,
                THEM.has(Zone::Library, FEROCIDON, 1),
                THEM.life(23),
            ]),
        Scenario::new("a creature entering under an opponent's control deals them 1 damage")
            .at(1, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[FEROCIDON])
            .battlefield(P1, &[Card::Island; 2])
            .hand(P1, &[Prop::Vanilla])
            .actions(&[
                THEM.casts(Prop::Vanilla),
                Resolve,
                stack(1),
                Resolve,
                THEM.life(19),
                ME.life(20),
            ]),
        // The damage goes to the player who controls the creature as it enters, not its owner:
        // Animate Dead returns the opponent's creature card under its caster's control.
        Scenario::new("a creature entering deals 1 damage to its controller, not its owner")
            .interaction(&[Card::AnimateDead])
            .battlefield(P0, &[FEROCIDON, Card::Swamp, Card::Plains])
            .hand(P0, &[Card::AnimateDead])
            .graveyard(P1, &[Prop::Vanilla])
            .actions(&[
                ME.casts(Card::AnimateDead),
                Resolve,
                Resolve,
                Resolve,
                ME.controls(Prop::Vanilla, 1),
                ME.life(19),
                THEM.life(20),
            ]),
        // The ruling: "Spells and abilities that cause players to gain life still resolve ...
        // any other effects of that spell or ability will happen."
        Scenario::new("a gain-life spell still resolves without the gain")
            .battlefield(P0, &[FEROCIDON, Prop::Vanilla, Card::Plains])
            .hand(P0, &[Prop::Sorcery])
            .actions(&[
                ME.casts(Prop::Sorcery),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.has(Zone::Library, Prop::Vanilla, 1),
                ME.life(20),
            ]),
        // The ruling: "If another creature enters the battlefield at the same time as Rampaging
        // Ferocidon, its last ability triggers." Worldgorger Dragon exiles Ferocidon and three
        // creatures; when the Dragon leaves, they all return together, and Ferocidon deals 1
        // damage to its controller for each of the other three (and 1 earlier, for the Dragon).
        Scenario::new("creatures entering with Ferocidon trigger it")
            .interaction(&[DRAGON, Card::GetLost])
            .hand(P0, &[DRAGON])
            .battlefield(
                P0,
                &[
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Card::Mountain,
                    Prop::Vanilla,
                    Prop::Flier,
                    Prop::Vanilla,
                    FEROCIDON,
                ],
            )
            .hand(P1, &[Card::GetLost, Card::GetLost])
            .battlefield(P1, &[Card::Plains; 4])
            .actions(&[
                ME.casts(DRAGON),
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, DRAGON),
                Resolve,
                Resolve,
                ME.life(19),
                ME.has(Zone::Exile, FEROCIDON, 1),
                ME.passes(),
                THEM.casts(Card::GetLost),
                Resolve,
                Resolve,
                ME.chooses(DecisionKind::TriggerOrder, FEROCIDON),
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.controls(FEROCIDON, 1),
                ME.controls(Prop::Vanilla, 2),
                ME.life(16),
            ]),
    ];
}

// Generated from the card store by `just card header`: notes go below the end marker.
//! Outland Liberator {1}{G}
//! Creature — Human Werewolf, 2/2
//!
//! {1}, Sacrifice this creature: Destroy target artifact or enchantment.
//! Daybound (If a player casts no spells during their own turn, it becomes night next turn.)
//!
//! Frenzied Trapbreaker
//! Creature — Werewolf, 3/3
//!
//! {1}, Sacrifice this creature: Destroy target artifact or enchantment.
//! Whenever this creature attacks, destroy target artifact or enchantment defending player
//! controls.
//! Nightbound (If a player casts at least two spells during their own turn, it becomes day next
//! turn.)
// End of the generated card header.

use crate::prelude::*;

/// "{1}, Sacrifice this creature: Destroy target artifact or enchantment." on both faces.
const SACRIFICE_TO_DESTROY: Ability =
    Ability::activated(Cost::of(ManaCost::generic(1), &[CostPart::SACRIFICE]))
        .target(&TargetSpec::permanent(ARTIFACT_OR_ENCHANTMENT))
        .effect(&destroy(target()));

const ARTIFACT_OR_ENCHANTMENT: Filter = Filter::Types(Types::ARTIFACT.union(Types::ENCHANTMENT));

pub static CARD: CardDef = card_with_shape(
    Card::OutlandLiberator,
    PrintedShape::OutlandLiberator,
    &[
        Printed::OutlandLiberator.abilities(&[SACRIFICE_TO_DESTROY, Ability::daybound()]),
        Printed::FrenziedTrapbreaker.abilities(&[
            SACRIFICE_TO_DESTROY,
            whenever_attacks(&destroy(target()))
                .target(&TargetSpec::permanent(ARTIFACT_OR_ENCHANTMENT).that_player_controls()),
            Ability::nightbound(),
        ]),
    ],
);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LIBERATOR: &str = Card::OutlandLiberator;
    const TRAPBREAKER: &str = "Frenzied Trapbreaker";
    const MOON: &str = Card::WaxingMoon;
    const BOLT: &str = Card::LightningBolt;

    /// The opponent's artifact creature, which they can give a regeneration shield.
    const fn shielded(name: &'static str) -> Scenario {
        Scenario::new(name)
            .battlefield(P1, &[Card::Ornithopter, Card::Plains])
            .hand(P1, &[Prop::Regeneration])
    }

    pub const SCENARIOS: &[Scenario] = &[
        shielded("its sacrifice ability lets the artifact regenerate")
            .day()
            .battlefield(P0, &[LIBERATOR, Card::Forest])
            .actions(&[
                ME.activates(LIBERATOR, 0),
                THEM.casts(Prop::Regeneration),
                Resolve,
                THEM.controls(Card::Ornithopter, 1),
                THEM.tapped(Card::Ornithopter, 1),
            ]),
        shielded("the back face's sacrifice ability lets the artifact regenerate")
            .night()
            .permanents(P0, &[Permanent::new(LIBERATOR).transformed()])
            .battlefield(P0, &[Card::Forest])
            .actions(&[
                ME.activates(TRAPBREAKER, 0),
                THEM.casts(Prop::Regeneration),
                Resolve,
                THEM.controls(Card::Ornithopter, 1),
                THEM.tapped(Card::Ornithopter, 1),
            ]),
        shielded("its attack trigger lets the artifact regenerate")
            .night()
            .permanents(P0, &[Permanent::new(LIBERATOR).transformed()])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                THEM.passes(),
                ME.attacks_with(TRAPBREAKER),
                THEM.casts(Prop::Regeneration),
                THEM.targets(Card::Ornithopter),
                Resolve,
                THEM.controls(Card::Ornithopter, 1),
                THEM.tapped(Card::Ornithopter, 1),
            ]),
        Scenario::new("it enters and it becomes day")
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .hand(P0, &[LIBERATOR])
            .actions(&[
                it_is(TimeOfDay::Neither),
                ME.casts(LIBERATOR),
                Resolve,
                it_is(TimeOfDay::Day),
                ME.controls(LIBERATOR, 1),
            ]),
        Scenario::new("a turn with no spells makes it night, and it transforms")
            .at(1, P0, TurnStep::End)
            .day()
            .battlefield(P0, &[LIBERATOR])
            .actions(&[
                advance_to(2, TurnStep::Upkeep),
                it_is(TimeOfDay::Night),
                ME.controls(TRAPBREAKER, 1),
                ME.pt(TRAPBREAKER, 3, 3),
            ]),
        Scenario::new("two spells by the active player make it day again")
            .at(2, P1, TurnStep::PrecombatMain)
            .night()
            .permanents(P0, &[Permanent::new(LIBERATOR).transformed()])
            .interaction(&[BOLT])
            .battlefield(P1, &[Card::Mountain, Card::Mountain])
            .hand(P1, &[BOLT, BOLT])
            .actions(&[
                THEM.casts(BOLT),
                THEM.targets_player(ME),
                Resolve,
                THEM.casts(BOLT),
                THEM.targets_player(ME),
                Resolve,
                ME.life(14),
                advance_to(3, TurnStep::Upkeep),
                it_is(TimeOfDay::Day),
                ME.controls(LIBERATOR, 1),
            ]),
        Scenario::new("its attack trigger names only the defending player's permanents")
            .night()
            .permanents(P0, &[Permanent::new(LIBERATOR).transformed()])
            .battlefield(P0, &[Prop::Equipment])
            .battlefield(P1, &[Prop::Artifact])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                // Its one legal target, the defending player's artifact, is chosen for it.
                ME.attacks_with(TRAPBREAKER),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
                ME.controls(Prop::Equipment, 1),
            ]),
        Scenario::new("an instruction to transform it does nothing")
            .interaction(&[MOON])
            .day()
            .battlefield(P0, &[LIBERATOR, Card::Forest, Card::Forest])
            .hand(P0, &[MOON])
            .actions(&[
                ME.casts(MOON),
                ME.target_count(1),
                Resolve,
                ME.controls(LIBERATOR, 1),
                it_is(TimeOfDay::Day),
            ]),
        Scenario::new("it enters transformed at night")
            .night()
            .battlefield(P0, &[Card::Forest, Card::Forest])
            .hand(P0, &[LIBERATOR])
            .actions(&[
                ME.casts(LIBERATOR),
                Resolve,
                ME.controls(TRAPBREAKER, 1),
                it_is(TimeOfDay::Night),
            ]),
    ];
}

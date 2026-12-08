// Generated from the card store by `just card header`: notes go below the end marker.
//! Carpet of Flowers {G}
//! Enchantment
//!
//! At the beginning of each of your main phases, if you haven't added mana with this ability this
//! turn, you may add X mana of any one color, where X is the number of Islands target opponent
//! controls.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::CarpetOfFlowers
    .abilities(&[Ability::triggered(&Trigger::main_phase(you()))
        .only_if(&Condition::AbilityNotUsedThisTurn)
        .target(&TargetSpec::opponent())
        .effect(&sequence(&[
            may(
                you(),
                &add_mana_of_one_color(
                    you(),
                    Amount::Count(&permanents_controlled_by(
                        &target_player(),
                        Filter::Subtype(Subtype::Island),
                    )),
                ),
            ),
            Effect::MarkAbilityUsed,
        ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CARPET: Scenario = Scenario::setup()
        .at(1, P0, TurnStep::Upkeep)
        .battlefield(P0, &[Card::CarpetOfFlowers, Card::Island])
        .battlefield(P1, &[Card::Island, Card::Island, Card::Mountain]);

    const fn choose_mana(color: Colors) -> Action {
        ME.answers(
            DecisionKind::ChooseUpTo,
            Pick::Number {
                n: color.0.trailing_zeros() as u64,
            },
        )
    }

    pub const SCENARIOS: &[Scenario] = &[
        CARPET
            .titled("Carpet of Flowers uses the stack and adds one color only once per turn")
            .actions(&[
                advance_to(1, TurnStep::PrecombatMain),
                stack(1),
                ME.mana(ManaColor::Red, 0),
                Resolve,
                choose_mana(Colors::RED),
                advance_to(1, TurnStep::PrecombatMain),
                ME.mana(ManaColor::Red, 2),
                ME.mana(ManaColor::Blue, 0),
                advance_to(1, TurnStep::PostcombatMain),
                stack(0),
                ME.mana(ManaColor::Red, 0),
                advance_to(3, TurnStep::PrecombatMain),
                stack(1),
                Resolve,
                choose_mana(Colors::GREEN),
                advance_to(3, TurnStep::PrecombatMain),
                ME.mana(ManaColor::Green, 2),
            ]),
        CARPET
            .titled("Carpet of Flowers triggers in the second main phase after being declined")
            .actions(&[
                advance_to(1, TurnStep::PrecombatMain),
                Resolve,
                ME.done_picking(),
                ME.mana(ManaColor::White, 0),
                advance_to(1, TurnStep::PostcombatMain),
                stack(1),
                Resolve,
                choose_mana(Colors::WHITE),
                advance_to(1, TurnStep::PostcombatMain),
                ME.mana(ManaColor::White, 2),
            ]),
    ];
}

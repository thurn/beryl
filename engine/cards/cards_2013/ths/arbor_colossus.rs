// Generated from the card store by `just card header`: notes go below the end marker.
//! Arbor Colossus {2}{G}{G}{G}
//! Creature — Giant, 6/6
//!
//! Reach
//! {3}{G}{G}{G}: Monstrosity 3. (If this creature isn't monstrous, put three +1/+1 counters on it
//! and it becomes monstrous.)
//! When this creature becomes monstrous, destroy target creature with flying an opponent controls.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ArborColossus
    .keywords(Keywords::REACH)
    .abilities(&[
        Ability::activated(Cost::mana(mana("{3}{G}{G}{G}"))).effect(&monstrosity(3)),
        Ability::triggered(&Trigger::BECOMES_MONSTROUS)
            .target(&TargetSpec::one(
                TargetKind::Permanent,
                Filter::All(&[
                    Filter::Types(Types::CREATURE),
                    Filter::Keywords(Keywords::FLYING),
                    Filter::Whose(&Players::EachOpponent),
                ]),
            ))
            .effect(&destroy(target())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const COLOSSUS: &str = Card::ArborColossus;

    /// The trigger's destroy lets a regeneration shield apply, so a flier with one survives.
    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("A regenerating flier survives Arbor Colossus becoming monstrous")
                .battlefield(
                    P0,
                    &[
                        COLOSSUS,
                        Card::Forest,
                        Card::Forest,
                        Card::Forest,
                        Card::Forest,
                        Card::Forest,
                        Card::Forest,
                    ],
                )
                .battlefield(P1, &[Card::Plains, Prop::Flier])
                .hand(P1, &[Prop::Regeneration])
                .actions(&[
                    ME.activates(COLOSSUS, 0),
                    THEM.casts(Prop::Regeneration),
                    THEM.targets(Prop::Flier),
                    Resolve,
                    Resolve,
                    ME.counters(COLOSSUS, CounterKind::PlusOne, 3),
                    THEM.controls(Prop::Flier, 1),
                    THEM.tapped(Prop::Flier, 1),
                ]),
        ];
}

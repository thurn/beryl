// Generated from the card store by `just card header`: notes go below the end marker.
//! Maze of Ith
//! Land
//!
//! {T}: Untap target attacking creature. Prevent all combat damage that would be dealt to and dealt
//! by that creature this turn.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::MazeOfIth
    .abilities(&[Ability::activated(Cost::TAP)
        .target(&TargetSpec::permanent(Filter::All(&[
            Filter::Types(Types::CREATURE),
            Filter::Attacking,
        ])))
        .effect(&sequence(&[
            Effect::Untap(target()),
            prevent_all_combat_damage(target(), PreventSide::ToAndBy),
        ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] =
        &[
            Scenario::new("Maze untaps an opposing creature without removing it from combat")
                .at(2, P1, TurnStep::BeginningOfCombat)
                .battlefield(P0, &[Card::MazeOfIth])
                .battlefield(
                    P1,
                    &[Prop::GreenCreature, Card::Swamp, Card::Swamp, Card::Swamp],
                )
                .hand(P1, &[Prop::FlashCreature])
                .actions(&[
                    THEM.passes(),
                    THEM.attacks_with(Prop::GreenCreature),
                    THEM.passes(),
                    ME.activates(Card::MazeOfIth, 0),
                    Resolve,
                    THEM.tapped(Prop::GreenCreature, 0),
                    THEM.attacking(Prop::GreenCreature, 1),
                    advance_to(2, TurnStep::EndOfCombat),
                    ME.life(20),
                ]),
        ];
}

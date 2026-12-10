// Generated from the card store by `just card header`: notes go below the end marker.
//! Monstrous Rage {R}
//! Instant
//!
//! Target creature gets +2/+0 until end of turn. Create a Monster Role token attached to it. (If
//! you control another Role on it, put that one into the graveyard. Enchanted creature gets +1/+1
//! and has trample.)
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::{MONSTER_ROLE, create_role};

pub static CARD: CardDef = Printed::MonstrousRage
    .abilities(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&sequence(&[
            modify(
                target(),
                &[Modification::ModifyPt(2, 0)],
                Duration::EndOfTurn,
            ),
            Effect::Keyword(&create_role(&MONSTER_ROLE, target())),
        ]))])
    .card()
    .creating(&[&MONSTER_ROLE]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // The +2/+0 lasts through the turn and is gone the next, while the Monster Role stays.
        Scenario::new("Monstrous Rage's bonus ends with the turn and its Role stays")
            .hand(P0, &[Card::MonstrousRage])
            .battlefield(P0, &[Card::Mountain, Prop::Vanilla])
            .actions(&[
                ME.casts(Card::MonstrousRage),
                Resolve,
                ME.pt(Prop::Vanilla, 5, 2),
                ME.passes(),
                ME.done_attacking(),
                advance_to(1, TurnStep::End),
                ME.pt(Prop::Vanilla, 5, 2),
                advance_to(2, TurnStep::PrecombatMain),
                ME.pt(Prop::Vanilla, 3, 2),
            ]),
    ];
}

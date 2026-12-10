// Generated from the card store by `just card header`: notes go below the end marker.
//! Slickshot Show-Off {1}{R}
//! Creature — Bird Wizard, 1/2
//!
//! Flying, haste
//! Whenever you cast a noncreature spell, this creature gets +2/+0 until end of turn.
//! Plot {1}{R} (You may pay {1}{R} and exile this card from your hand. Cast it as a sorcery on a
//! later turn without paying its mana cost. Plot only as a sorcery.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::SlickshotShowOff
    .keywords(Keywords::FLYING.union(Keywords::HASTE))
    .abilities(&[
        Ability::triggered(&Trigger::casts(Players::You, noncreature())).effect(&modify(
            this(),
            &[Modification::ModifyPt(2, 0)],
            Duration::EndOfTurn,
        )),
        Ability::plot(mana("{1}{R}")),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SHOW_OFF: &str = Card::SlickshotShowOff;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 702.170a-c: a plotted card is cast from exile for free as a sorcery on a later
        // turn. It has haste, so it attacks the turn it is cast.
        Scenario::new("Plotted Slickshot Show-Off is cast free on a later turn and attacks")
            .hand(P0, &[SHOW_OFF])
            .battlefield(P0, &[Card::Mountain, Card::Mountain])
            .library(P0, &[Card::Island; 10])
            .library(P1, &[Card::Island; 10])
            .actions(&[
                ME.activates(SHOW_OFF, 1),
                ME.has(Zone::Exile, SHOW_OFF, 1),
                advance_to(3, TurnStep::PrecombatMain),
                ME.casts(SHOW_OFF),
                Resolve,
                ME.passes(),
                ME.attacks_with(SHOW_OFF),
                ME.passes(),
                THEM.life(19),
            ]),
        // The plotted card cannot be cast in the turn it was plotted.
        Scenario::new("Slickshot Show-Off is not castable in the turn it was plotted")
            .hand(P0, &[SHOW_OFF, Card::Island])
            .battlefield(P0, &[Card::Mountain, Card::Mountain])
            .library(P0, &[Card::Island; 10])
            .library(P1, &[Card::Island; 10])
            .actions(&[
                ME.activates(SHOW_OFF, 1),
                ME.has(Zone::Exile, SHOW_OFF, 1),
                ME.deciding(DecisionKind::Priority, 2),
            ]),
        // The trigger counts a noncreature spell and not a creature spell.
        Scenario::new("Slickshot Show-Off gets +2/+0 only from noncreature spells")
            .battlefield(
                P0,
                &[
                    SHOW_OFF,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                    Card::Island,
                ],
            )
            .library(P0, &[Card::Island; 10])
            .library(P1, &[Card::Island; 10])
            .hand(P0, &[Prop::UntargetedSpell, Prop::Vanilla])
            .actions(&[
                ME.casts(Prop::Vanilla),
                Resolve,
                ME.pt(SHOW_OFF, 1, 2),
                ME.casts(Prop::UntargetedSpell),
                Resolve,
                Resolve,
                ME.pt(SHOW_OFF, 3, 2),
                ME.passes(),
                ME.done_attacking(),
                advance_to(2, TurnStep::Upkeep),
                ME.pt(SHOW_OFF, 1, 2),
            ]),
    ];
}

// Generated from the card store by `just card header`: notes go below the end marker.
//! Elvish Reclaimer {G}
//! Creature — Elf Warrior, 1/2
//!
//! This creature gets +2/+2 as long as there are three or more land cards in your graveyard.
//! {2}, {T}, Sacrifice a land: Search your library for a land card, put it onto the battlefield
//! tapped, then shuffle.
// End of the generated card header.

use crate::prelude::*;

const THREE_LANDS: Condition = Condition::Compare(
    Amount::Count(&cards_in(Zone::Graveyard, &you(), land())),
    Comparison::AtLeast,
    Amount::Fixed(3),
);

pub static CARD: CardDef = Printed::ElvishReclaimer
    .abilities(&[
        Ability::static_ability(&LayerSpec {
            affected: this(),
            condition: Some(THREE_LANDS),
            modifications: &[Modification::ModifyPt(2, 2)],
        }),
        Ability::activated(Cost::of(
            ManaCost::generic(2),
            &[CostPart::TAP, CostPart::sacrifice(land())],
        ))
        .effect(&search(you(), land(), Found::OntoBattlefieldTapped)),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const RECLAIMER: &str = Card::ElvishReclaimer;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Sacrificing the third land grows Reclaimer and fetches a tapped nonbasic")
            .interaction(&[Card::ThespiansStage])
            .battlefield(P0, &[RECLAIMER, Card::Forest, Card::Island])
            .hand(P0, &[Card::Plains])
            .graveyard(P0, &[Card::Forest, Card::Island, Prop::Vanilla])
            .battlefield(P1, &[Prop::GreenCreature])
            .graveyard(P1, &[Card::Plains; 3])
            .library(P0, &[Card::ThespiansStage, Prop::Vanilla])
            .actions(&[
                ME.pt(RECLAIMER, 1, 2),
                ME.activates(RECLAIMER, 1),
                ME.picks(Card::Forest),
                ME.tapped(RECLAIMER, 1),
                ME.tapped(Card::Island, 1),
                ME.has(Zone::Graveyard, Card::Forest, 2),
                ME.pt(RECLAIMER, 3, 4),
                THEM.pt(Prop::GreenCreature, 2, 2),
                Resolve,
                ME.picks_up_to(Card::ThespiansStage),
                ME.controls(Card::ThespiansStage, 1),
                ME.tapped(Card::ThespiansStage, 1),
            ]),
        Scenario::new("Reclaimer needs a land that survives its mana payment")
            .interaction(&[Card::SvyeluniteTemple])
            .battlefield(P0, &[RECLAIMER, Card::SvyeluniteTemple])
            .hand(P0, &[Card::Plains])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
        Scenario::new("Exiling the third land shrinks Reclaimer")
            .interaction(&[Card::TormodsCrypt])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[RECLAIMER])
            .battlefield(P1, &[Card::TormodsCrypt])
            .graveyard(P0, &[Card::Forest, Card::Island, Card::Plains])
            .actions(&[
                ME.pt(RECLAIMER, 3, 4),
                THEM.activates(Card::TormodsCrypt, 0),
                THEM.targets_player(ME),
                Resolve,
                ME.pt(RECLAIMER, 1, 2),
            ]),
    ];
}

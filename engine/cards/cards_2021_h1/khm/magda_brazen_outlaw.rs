// Generated from the card store by `just card header`: notes go below the end marker.
//! Magda, Brazen Outlaw {1}{R}
//! Legendary Creature — Dwarf Berserker, 2/1
//!
//! Other Dwarves you control get +1/+0.
//! Whenever a Dwarf you control becomes tapped, create a Treasure token.
//! Sacrifice five Treasures: Search your library for an artifact or Dragon card, put that card onto
//! the battlefield, then shuffle.
// End of the generated card header.

use crate::prelude::*;

use crate::tokens::TREASURE;

const DWARF_YOU_CONTROL: Filter = Filter::All(&[Filter::Subtype(Subtype::Dwarf), yours()]);
const TREASURES: Filter = Filter::Subtype(Subtype::Treasure);
const ARTIFACT_OR_DRAGON: Filter = Filter::AnyOf(&[
    Filter::Types(Types::ARTIFACT),
    Filter::Subtype(Subtype::Dragon),
]);

pub static CARD: CardDef = Printed::MagdaBrazenOutlaw
    .abilities(&[
        Ability::static_ability(&LayerSpec {
            affected: Objects::Other(&permanents(DWARF_YOU_CONTROL)),
            condition: None,
            modifications: &[Modification::ModifyPt(1, 0)],
        }),
        Ability::triggered(&Trigger::becomes_tapped(vellum_card::Subject::A(
            DWARF_YOU_CONTROL,
        )))
        .effect(&create_tokens(you(), &TREASURE, 1)),
        Ability::activated(Cost::of_parts(&[CostPart::sacrifice_n(TREASURES, 5)])).effect(
            &sequence(&[search(you(), ARTIFACT_OR_DRAGON, Found::OntoBattlefield)]),
        ),
    ])
    .card()
    .creating(&[&TREASURE]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    use crate::tokens::TREASURE_TOKEN;

    const MAGDA: &str = Card::MagdaBrazenOutlaw;
    // Dwarven Trader is a vanilla 1/1 Dwarf.
    const DWARF: &str = Card::DwarvenTrader;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Magda attacking is a Dwarf becoming tapped and makes a Treasure")
            .battlefield(P0, &[MAGDA])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(MAGDA),
                stack(1),
                Resolve,
                ME.controls(TREASURE_TOKEN, 1),
            ]),
        Scenario::new("every Dwarf you control that attacks makes a Treasure")
            .battlefield(P0, &[MAGDA, DWARF])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(MAGDA),
                ME.attacks_with(DWARF),
                ME.chooses(DecisionKind::TriggerOrder, MAGDA),
                stack(2),
                Resolve,
                Resolve,
                ME.controls(TREASURE_TOKEN, 2),
            ]),
        Scenario::new("Magda gives other Dwarves you control +1/+0 and not an opponent's")
            .battlefield(P0, &[MAGDA, DWARF])
            .battlefield(P1, &[DWARF])
            .actions(&[ME.pt(MAGDA, 2, 1), ME.pt(DWARF, 2, 1), THEM.pt(DWARF, 1, 1)]),
        Scenario::new("Magda sacrifices five Treasures to put an artifact onto the battlefield")
            .interaction(&[Card::ManaCrypt])
            .battlefield(P0, &[MAGDA])
            .permanents(P0, &[Permanent::token(TREASURE_TOKEN); 5])
            .library(P0, &[Card::ManaCrypt, Prop::Vanilla, Card::Plains])
            .actions(&[
                ME.activates(MAGDA, 2),
                Resolve,
                ME.picks_up_to(Card::ManaCrypt),
                ME.controls(Card::ManaCrypt, 1),
                ME.controls(TREASURE_TOKEN, 0),
                ME.has(Zone::Library, Prop::Vanilla, 1),
            ]),
        Scenario::new("Magda needs five Treasures to sacrifice")
            .battlefield(P0, &[MAGDA])
            .permanents(P0, &[Permanent::token(TREASURE_TOKEN); 4])
            .actions(&[
                advance_to(1, TurnStep::PrecombatMain),
                ME.can_activate(MAGDA, false),
            ]),
    ];
}

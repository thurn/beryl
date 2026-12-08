// Generated from the card store by `just card header`: notes go below the end marker.
//! Disruptor Flute {2}
//! Artifact
//!
//! Flash
//! As this artifact enters, choose a card name.
//! Spells with the chosen name cost {3} more to cast.
//! Activated abilities of sources with the chosen name can't be activated unless they're mana
//! abilities.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::DisruptorFlute
    .keywords(Keywords::FLASH)
    .abilities(&[
        Ability::replacing(&Replacement::choose_as_enters(ChosenKind::CardName)),
        Ability::rule_change(&RuleChange::spell_costs(
            Players::EachPlayer,
            Filter::HasChosenName,
            SpellCost::More(3),
        )),
        Ability::rule_change(&RuleChange {
            players: Players::EachPlayer,
            what: Governed::ActivateAbilities {
                sources: AbilitySources::Named(Named::Chosen),
                mana_abilities: false,
            },
            when: When::Never,
        }),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const FLUTE: &str = Card::DisruptorFlute;
    const HELM: &str = Card::HelmOfAwakening;
    const STRIP: &str = Card::StripMine;
    const GIANT: &str = Card::BonecrusherGiant;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Flute enters on the opponent's turn")
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Island; 2])
            .hand(P0, &[FLUTE])
            .hand(P1, &[Card::Plains])
            .actions(&[
                THEM.passes(),
                ME.casts(FLUTE),
                Resolve,
                ME.names(Card::Plains),
                ME.controls(FLUTE, 1),
            ]),
        Scenario::new("The named spell's tax combines with Helm's reduction for each player")
            .interaction(&[HELM])
            .battlefield(P0, &[HELM, Card::Island, Card::Island, Card::Island])
            .battlefield(P1, &[Card::Island; 2])
            .hand(P0, &[FLUTE, Prop::ColorlessCreature])
            .hand(P1, &[Prop::ColorlessCreature])
            .actions(&[
                ME.casts(FLUTE),
                Resolve,
                ME.names(Prop::ColorlessCreature),
                ME.casts(Prop::ColorlessCreature),
                ME.tapped(Card::Island, 3),
                Resolve,
                ME.controls(Prop::ColorlessCreature, 1),
                advance_to(2, TurnStep::PrecombatMain),
                THEM.casts(Prop::ColorlessCreature),
                THEM.tapped(Card::Island, 2),
                Resolve,
                THEM.controls(Prop::ColorlessCreature, 1),
            ]),
        Scenario::new("Naming Strip Mine leaves only its mana ability")
            .interaction(&[STRIP, Card::CityOfTraitors])
            .battlefield(P0, &[Card::CityOfTraitors, STRIP])
            .battlefield(P1, &[Card::Plains])
            .hand(P0, &[FLUTE, Prop::Equipment, Card::Island])
            .actions(&[
                ME.casts(FLUTE),
                Resolve,
                ME.names(STRIP),
                // Pass, play an Island or cast the Equipment. Strip Mine cannot target a land.
                ME.deciding(DecisionKind::Priority, 3),
                ME.casts(Prop::Equipment),
                ME.tapped(STRIP, 1),
                Resolve,
                ME.controls(Prop::Equipment, 1),
            ]),
        Scenario::new(
            "Naming Bonecrusher Giant taxes the creature spell and leaves Stomp at two mana",
        )
        .interaction(&[GIANT])
        .battlefield(P0, &[Card::Mountain; 4])
        .battlefield(P1, &[Card::Mountain; 6])
        .hand(P0, &[FLUTE, GIANT])
        .hand(P1, &[GIANT])
        .actions(&[
            ME.casts(FLUTE),
            Resolve,
            ME.names(GIANT),
            ME.casts_face(GIANT, FaceIx::BACK),
            ME.targets_player(THEM),
            ME.tapped(Card::Mountain, 4),
            Resolve,
            THEM.life(18),
            advance_to(2, TurnStep::PrecombatMain),
            THEM.casts(GIANT),
            THEM.tapped(Card::Mountain, 6),
            Resolve,
            THEM.controls(GIANT, 1),
        ]),
    ];
}

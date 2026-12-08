// Generated from the card store by `just card header`: notes go below the end marker.
//! Magus of the Moon {2}{R}
//! Creature — Human Wizard, 2/2
//!
//! Nonbasic lands are Mountains.
// End of the generated card header.

use crate::prelude::*;

/// Magus still makes nonbasic lands Mountains under Humility. Its effect applies in layer 4
/// ([CR 613.1d]): "Type-changing effects are applied." Humility removes its ability later
/// ([CR 613.1f]): "Layer 6: Ability-adding effects, keyword counters, ability-removing effects,
/// and effects that say an object can't have an ability are applied."
///
/// [CR 613.1d]: https://yawgatog.com/resources/magic-rules/#R6131d
/// [CR 613.1f]: https://yawgatog.com/resources/magic-rules/#R6131f
pub static CARD: CardDef = Printed::MagusOfTheMoon
    .abilities(&[Ability::static_ability(&LayerSpec {
        affected: permanents(nonbasic_land()),
        condition: None,
        modifications: &[Modification::SetLandTypes(BasicLandTypes::MOUNTAIN)],
    })])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MAGUS: &str = Card::MagusOfTheMoon;
    const VOLCANIC: &str = Card::VolcanicIsland;
    const STRAND: &str = Card::FloodedStrand;
    const KARAKAS: &str = Card::Karakas;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Magus gives nonbasic lands only Mountain abilities")
            .interaction(&[STRAND, VOLCANIC, Card::LightningBolt])
            .battlefield(P0, &[STRAND, VOLCANIC, Card::Plains])
            .battlefield(P1, &[MAGUS])
            .hand(
                P0,
                &[
                    Card::LightningBolt,
                    Card::LightningBolt,
                    Prop::Artifact,
                    Prop::Vanilla,
                ],
            )
            .actions(&[
                ME.has_subtype(STRAND, Subtype::Mountain, true),
                ME.has_subtype(VOLCANIC, Subtype::Mountain, true),
                ME.has_subtype(VOLCANIC, Subtype::Island, false),
                ME.has_subtype(Card::Plains, Subtype::Plains, true),
                ME.has_subtype(Card::Plains, Subtype::Mountain, false),
                ME.deciding(DecisionKind::Priority, 3),
                ME.casts(Prop::Artifact),
                ME.tapped(Card::Plains, 1),
                Resolve,
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                Resolve,
                ME.casts(Card::LightningBolt),
                ME.targets_player(THEM),
                Resolve,
                THEM.life(14),
                ME.tapped(STRAND, 1),
                ME.tapped(VOLCANIC, 1),
            ]),
        Scenario::new("Karakas keeps its name and legendary supertype under Magus")
            .interaction(&[KARAKAS, Card::RagavanNimblePilferer])
            .battlefield(P0, &[MAGUS, KARAKAS])
            .battlefield(P1, &[Card::RagavanNimblePilferer])
            .hand(P0, &[KARAKAS])
            .actions(&[
                ME.has_subtype(KARAKAS, Subtype::Mountain, true),
                ME.deciding(DecisionKind::Priority, 2),
                ME.plays(KARAKAS),
                ME.picks(KARAKAS),
                ME.controls(KARAKAS, 1),
                ME.has(Zone::Graveyard, KARAKAS, 1),
            ]),
        Scenario::new("Bojuka Bog enters untapped and exiles nothing under Magus")
            .interaction(&[Card::BojukaBog])
            .battlefield(P0, &[MAGUS])
            .hand(P0, &[Card::BojukaBog])
            .graveyard(P1, &[Prop::Flier])
            .actions(&[
                ME.plays(Card::BojukaBog),
                ME.tapped(Card::BojukaBog, 0),
                stack(0),
                THEM.has(Zone::Graveyard, Prop::Flier, 1),
            ]),
        Scenario::new("Magus still changes land types when it enters under Humility")
            .interaction(&[Card::Humility, VOLCANIC])
            .battlefield(
                P0,
                &[Card::Humility, VOLCANIC, Card::Mountain, Card::Mountain],
            )
            .hand(P0, &[MAGUS])
            .actions(&[
                ME.has_subtype(VOLCANIC, Subtype::Island, true),
                ME.casts(MAGUS),
                Resolve,
                ME.pt(MAGUS, 1, 1),
                ME.has_subtype(VOLCANIC, Subtype::Island, false),
            ]),
        Scenario::new("Magus still changes land types when Humility enters after it")
            .interaction(&[Card::Humility, VOLCANIC])
            .battlefield(
                P0,
                &[MAGUS, VOLCANIC, Card::Plains, Card::Plains, Card::Forest],
            )
            .hand(P0, &[Card::Humility])
            .actions(&[
                ME.pt(MAGUS, 2, 2),
                ME.casts(Card::Humility),
                Resolve,
                ME.pt(MAGUS, 1, 1),
                ME.has_subtype(VOLCANIC, Subtype::Island, false),
            ]),
        Scenario::new("The lands regain their abilities as soon as Magus leaves")
            .interaction(&[STRAND, VOLCANIC, Card::Unsummon])
            .battlefield(P0, &[STRAND, VOLCANIC, Card::Island])
            .battlefield(P1, &[MAGUS])
            .hand(P0, &[Card::Unsummon])
            .library(P0, &[Card::Plains, Card::Forest])
            .actions(&[
                ME.has_subtype(VOLCANIC, Subtype::Island, false),
                ME.casts(Card::Unsummon),
                Resolve,
                THEM.has(Zone::Hand, MAGUS, 1),
                ME.has_subtype(VOLCANIC, Subtype::Island, true),
                ME.has_subtype(STRAND, Subtype::Mountain, false),
                ME.activates(STRAND, 0),
                Resolve,
                ME.picks_up_to(Card::Plains),
                ME.controls(Card::Plains, 1),
            ]),
    ];
}

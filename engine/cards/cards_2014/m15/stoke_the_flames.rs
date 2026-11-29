// Generated from the card store by `just card header`: notes go below the end marker.
//! Stoke the Flames {2}{R}{R}
//! Instant
//!
//! Convoke (Your creatures can help cast this spell. Each creature you tap while casting this spell
//! pays for {1} or one mana of that creature's color.)
//! Stoke the Flames deals 4 damage to any target.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::StokeTheFlames
    .keywords(Keywords::CONVOKE)
    .abilities(&[Ability::spell()
        .target(&TargetSpec::any_target())
        .effect(&deal_damage_to_any_target(4))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    pub const SCENARIOS: &[Scenario] = &[
        // CR 702.51b says convoke is not an alternative cost. It can pay
        // the flashback cost Snapcaster Mage gives the spell.
        Scenario::new("creatures convoke Stoke cast for its flashback cost")
            .interaction(&[Card::SnapcasterMage, Card::MonasterySwiftspear])
            .battlefield(
                P0,
                &[
                    Card::Island,
                    Card::Island,
                    Card::Plains,
                    Card::MonasterySwiftspear,
                    Card::MonasterySwiftspear,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                ],
            )
            .hand(P0, &[Card::SnapcasterMage])
            .graveyard(P0, &[Card::StokeTheFlames])
            .actions(&[
                ME.casts(Card::SnapcasterMage),
                Resolve,
                Resolve,
                ME.casts(Card::StokeTheFlames),
                ME.targets_player(THEM),
                ME.chooses(DecisionKind::ManaPayment, Card::MonasterySwiftspear),
                ME.chooses(DecisionKind::ManaPayment, Card::MonasterySwiftspear),
                ME.chooses(DecisionKind::ManaPayment, Prop::ColorlessCreature),
                ME.chooses(DecisionKind::ManaPayment, Prop::ColorlessCreature),
                ME.tapped(Card::MonasterySwiftspear, 2),
                ME.tapped(Prop::ColorlessCreature, 2),
                Resolve,
                Resolve,
                Resolve,
                THEM.life(16),
                ME.has(Zone::Exile, Card::StokeTheFlames, 1),
            ]),
        // CR 707.10 says a copy of a spell is not cast. Fork's controller
        // does not tap a creature or pay any cost for the copied Stoke.
        Scenario::new("Fork copies Stoke without casting or convoking it")
            .interaction(&[Card::Fork])
            .battlefield(P0, &[Card::Mountain; 4])
            .hand(P0, &[Card::StokeTheFlames])
            .battlefield(P1, &[Card::Mountain, Card::Mountain, Prop::GreenCreature])
            .hand(P1, &[Card::Fork])
            .actions(&[
                ME.casts(Card::StokeTheFlames),
                ME.targets_player(THEM),
                THEM.casts(Card::Fork),
                Resolve,
                THEM.targets_player(ME),
                THEM.tapped(Prop::GreenCreature, 0),
                Resolve,
                ME.life(16),
                Resolve,
                THEM.life(16),
            ]),
        // CR 702.20b says vigilance only prevents tapping to attack. It does
        // not stop Adeline from tapping to pay for convoke under CR 702.51a.
        Scenario::new("a creature with vigilance taps to convoke")
            .interaction(&[Card::AdelineResplendentCathar, Card::MonasterySwiftspear])
            .battlefield(
                P0,
                &[
                    Card::AdelineResplendentCathar,
                    Card::MonasterySwiftspear,
                    Card::MonasterySwiftspear,
                    Prop::ColorlessCreature,
                ],
            )
            .hand(P0, &[Card::StokeTheFlames])
            .actions(&[
                ME.casts(Card::StokeTheFlames),
                ME.targets_player(THEM),
                ME.chooses(DecisionKind::ManaPayment, Card::MonasterySwiftspear),
                ME.chooses(DecisionKind::ManaPayment, Card::MonasterySwiftspear),
                ME.chooses(DecisionKind::ManaPayment, Card::AdelineResplendentCathar),
                ME.tapped(Card::AdelineResplendentCathar, 1),
                ME.tapped(Card::MonasterySwiftspear, 2),
                ME.tapped(Prop::ColorlessCreature, 1),
                Resolve,
                Resolve,
                Resolve,
                THEM.life(16),
            ]),
        // CR 702.51a allows a creature of the mana's color to pay it.
        // Painter's Servant makes the colorless creatures red before they convoke.
        Scenario::new("Painter makes colorless creatures able to convoke red mana")
            .interaction(&[Card::PaintersServant])
            .battlefield(
                P0,
                &[
                    Card::Plains,
                    Card::Plains,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                ],
            )
            .hand(P0, &[Card::PaintersServant, Card::StokeTheFlames])
            .actions(&[
                ME.casts(Card::PaintersServant),
                Resolve,
                ME.chooses_color(Colors::RED),
                ME.casts(Card::StokeTheFlames),
                ME.targets_player(THEM),
                ME.chooses(DecisionKind::ManaPayment, Card::PaintersServant),
                ME.tapped(Card::PaintersServant, 1),
                ME.tapped(Prop::ColorlessCreature, 3),
                Resolve,
                THEM.life(16),
            ]),
        // CR 601.2f applies the reduction before convoke pays {1}{R}{R}.
        Scenario::new("Helm reduces the cost before creatures convoke")
            .interaction(&[Card::HelmOfAwakening, Card::MonasterySwiftspear])
            .battlefield(
                P0,
                &[
                    Card::HelmOfAwakening,
                    Card::MonasterySwiftspear,
                    Card::MonasterySwiftspear,
                    Prop::ColorlessCreature,
                ],
            )
            .hand(P0, &[Card::StokeTheFlames])
            .actions(&[
                ME.casts(Card::StokeTheFlames),
                ME.targets_player(THEM),
                ME.chooses(DecisionKind::ManaPayment, Card::MonasterySwiftspear),
                ME.chooses(DecisionKind::ManaPayment, Card::MonasterySwiftspear),
                ME.tapped(Card::MonasterySwiftspear, 2),
                ME.tapped(Prop::ColorlessCreature, 1),
                Resolve,
                Resolve,
                Resolve,
                THEM.life(16),
            ]),
        // CR 601.2f applies Thalia's increase before convoke pays the resulting
        // {3}{R}{R} (CR 702.51b). The five creatures pay the entire cost.
        Scenario::new("Thalia increases the cost before creatures convoke")
            .interaction(&[Card::ThaliaGuardianOfThraben, Card::MonasterySwiftspear])
            .battlefield(
                P0,
                &[
                    Card::ThaliaGuardianOfThraben,
                    Card::MonasterySwiftspear,
                    Card::MonasterySwiftspear,
                    Prop::ColorlessCreature,
                    Prop::ColorlessCreature,
                ],
            )
            .hand(P0, &[Card::StokeTheFlames])
            .actions(&[
                ME.casts(Card::StokeTheFlames),
                ME.targets_player(THEM),
                ME.chooses(DecisionKind::ManaPayment, Card::MonasterySwiftspear),
                ME.chooses(DecisionKind::ManaPayment, Card::MonasterySwiftspear),
                ME.chooses(DecisionKind::ManaPayment, Card::ThaliaGuardianOfThraben),
                ME.tapped(Card::MonasterySwiftspear, 2),
                ME.tapped(Card::ThaliaGuardianOfThraben, 1),
                ME.tapped(Prop::ColorlessCreature, 2),
                Resolve,
                Resolve,
                Resolve,
                THEM.life(16),
            ]),
    ];
}

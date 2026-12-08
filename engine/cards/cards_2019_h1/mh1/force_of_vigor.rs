// Generated from the card store by `just card header`: notes go below the end marker.
//! Force of Vigor {2}{G}{G}
//! Instant
//!
//! If it's not your turn, you may exile a green card from your hand rather than pay this spell's
//! mana cost.
//! Destroy up to two target artifacts and/or enchantments.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ForceOfVigor
    .abilities(&[Ability::spell()
        .target(&TargetSpec::up_to(
            2,
            TargetKind::Permanent,
            Filter::Types(Types::ARTIFACT.union(Types::ENCHANTMENT)),
        ))
        .effect(&destroy(target()))])
    .casting(&[CastingOption::alternative_if(
        &Condition::Not(&Condition::TurnOf(Players::You)),
        ManaCost::NONE,
        &[CostPart::exile(
            1,
            Zone::Hand,
            Filter::Colors(Colors::GREEN),
        )],
    )])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const FORCE: &str = Card::ForceOfVigor;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Force of Vigor pitches a green card and destroys two permanents")
            .at(2, P1, TurnStep::PrecombatMain)
            .interaction(&[Card::SylvanLibrary])
            .hand(P0, &[FORCE, Prop::GreenCreature])
            .battlefield(P1, &[Prop::Artifact, Card::SylvanLibrary, Prop::Equipment])
            .actions(&[
                Action::Cast {
                    player: P0,
                    card: FORCE,
                    face: FaceIx::FRONT,
                    costs: Castings::only(0),
                },
                ME.target_count(2),
                ME.targets(Prop::Artifact),
                ME.targets(Card::SylvanLibrary),
                ME.has(Zone::Exile, Prop::GreenCreature, 1),
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
                THEM.has(Zone::Graveyard, Card::SylvanLibrary, 1),
                THEM.controls(Prop::Equipment, 1),
            ]),
        Scenario::new("On your turn Force of Vigor costs mana and can destroy one artifact")
            .hand(P0, &[FORCE, Prop::GreenCreature])
            .battlefield(P0, &[Card::Forest; 4])
            .battlefield(P1, &[Prop::Artifact, Prop::Equipment])
            .actions(&[
                ME.casts(FORCE),
                ME.target_count(1),
                ME.targets(Prop::Artifact),
                ME.tapped(Card::Forest, 4),
                ME.has(Zone::Hand, Prop::GreenCreature, 1),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Artifact, 1),
                THEM.controls(Prop::Equipment, 1),
            ]),
        Scenario::new("Force of Vigor can resolve with zero targets")
            .hand(P0, &[FORCE])
            .battlefield(P0, &[Card::Forest; 4])
            .battlefield(P1, &[Prop::Artifact])
            .actions(&[
                ME.casts(FORCE),
                ME.target_count(0),
                Resolve,
                ME.has(Zone::Graveyard, FORCE, 1),
                THEM.controls(Prop::Artifact, 1),
            ]),
        Scenario::new("Force of Vigor allows an artifact creature to regenerate")
            .hand(P0, &[FORCE, Card::Forest])
            .battlefield(P0, &[Card::Forest; 4])
            .hand(P1, &[Prop::Regeneration])
            .battlefield(P1, &[Card::Ornithopter, Card::Plains])
            .actions(&[
                ME.casts(FORCE),
                ME.target_count(1),
                THEM.casts(Prop::Regeneration),
                Resolve,
                Resolve,
                THEM.controls(Card::Ornithopter, 1),
                THEM.tapped(Card::Ornithopter, 1),
            ]),
        Scenario::new("Force of Vigor cannot pitch a green card on your turn")
            .hand(P0, &[FORCE, Prop::GreenCreature, Card::Forest])
            .battlefield(P1, &[Prop::Artifact])
            .actions(&[
                ME.deciding(DecisionKind::Priority, 2),
                ME.has(Zone::Hand, FORCE, 1),
            ]),
    ];
}

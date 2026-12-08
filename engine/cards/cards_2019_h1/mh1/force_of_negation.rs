// Generated from the card store by `just card header`: notes go below the end marker.
//! Force of Negation {1}{U}{U}
//! Instant
//!
//! If it's not your turn, you may exile a blue card from your hand rather than pay this spell's
//! mana cost.
//! Counter target noncreature spell. If that spell is countered this way, exile it instead of
//! putting it into its owner's graveyard.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::ForceOfNegation
    .abilities(&[Ability::spell()
        .target(&TargetSpec::one(
            TargetKind::Spell,
            Filter::Not(&Filter::Types(Types::CREATURE)),
        ))
        .effect(&counter_and_exile(target()))])
    .casting(&[CastingOption::alternative_if(
        &Condition::Not(&Condition::TurnOf(Players::You)),
        ManaCost::NONE,
        &[CostPart::exile(1, Zone::Hand, Filter::Colors(Colors::BLUE))],
    )])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const FORCE: &str = Card::ForceOfNegation;
    const ALTERNATIVE: Action = Action::Cast {
        player: P0,
        card: FORCE,
        face: FaceIx::FRONT,
        costs: Castings::only(0),
    };

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("Force of Negation pitches a blue card and exiles an opposing spell")
            .at(2, P1, TurnStep::PrecombatMain)
            .hand(P0, &[FORCE, Prop::Vanilla])
            .battlefield(P1, &[Card::Plains])
            .hand(P1, &[Prop::Artifact])
            .actions(&[
                THEM.casts(Prop::Artifact),
                ALTERNATIVE,
                ME.has(Zone::Exile, Prop::Vanilla, 1),
                THEM.has(Zone::Exile, Prop::Artifact, 1),
                THEM.has(Zone::Graveyard, Prop::Artifact, 0),
            ]),
        Scenario::new("Only the noncreature spell is a legal target for Force of Negation")
            .at(2, P1, TurnStep::PrecombatMain)
            .hand(P0, &[FORCE, Prop::Vanilla])
            .battlefield(P1, &[Card::Plains, Card::Swamp, Card::Swamp, Card::Swamp])
            .hand(P1, &[Prop::Artifact, Prop::FlashCreature])
            .actions(&[
                THEM.casts(Prop::Artifact),
                THEM.casts(Prop::FlashCreature),
                ALTERNATIVE,
                THEM.controls(Prop::FlashCreature, 1),
                THEM.has(Zone::Exile, Prop::Artifact, 1),
            ]),
        Scenario::new(
            "Force of Negation costs mana on your turn and cannot exile an uncounterable spell",
        )
        .interaction(&[Card::DovinsVeto])
        .battlefield(
            P0,
            &[Card::Island, Card::Island, Card::Island, Card::Plains],
        )
        .hand(P0, &[FORCE, Prop::Vanilla, Prop::Artifact])
        .battlefield(P1, &[Card::Plains, Card::Island])
        .hand(P1, &[Card::DovinsVeto])
        .actions(&[
            ME.casts(Prop::Artifact),
            ME.passes(),
            THEM.casts(Card::DovinsVeto),
            ME.deciding(DecisionKind::Priority, 2),
            ME.casts(FORCE),
            ME.targets(Card::DovinsVeto),
            ME.tapped(Card::Island, 3),
            ME.has(Zone::Hand, Prop::Vanilla, 1),
            THEM.has(Zone::Exile, Card::DovinsVeto, 0),
            THEM.has(Zone::Graveyard, Card::DovinsVeto, 1),
            ME.has(Zone::Graveyard, Prop::Artifact, 1),
        ]),
    ];
}

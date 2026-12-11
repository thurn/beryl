// Generated from the card store by `just card header`: notes go below the end marker.
//! Misdirection {3}{U}{U}
//! Instant
//!
//! You may exile a blue card from your hand rather than pay this spell's mana cost.
//! Change the target of target spell with a single target.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Misdirection
    .abilities(&[Ability::spell()
        .target(&TargetSpec::spell().with_a_single_target())
        .effect(&Effect::OnStack(StackEffect::ChangeTargets {
            of: target(),
            how: TargetChange::ChangeTheTarget,
        }))])
    .casting(&[CastingOption::Alternative {
        condition: None,
        cost: ManaCost::NONE,
        parts: &[CostPart::exile(1, Zone::Hand, Filter::Colors(Colors::BLUE))],
    }])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MISDIRECTION: &str = Card::Misdirection;
    const BOLT: &str = Card::LightningBolt;
    const KAPPA: &str = Card::KappaCannoneer;

    /// `player` casts Misdirection by exiling a blue card from their hand.
    const fn pitched(player: Player) -> Action {
        Action::Cast {
            player: player.seat(),
            card: MISDIRECTION,
            face: FaceIx::FRONT,
            costs: Castings::only(0),
        }
    }

    pub const SCENARIOS: &[Scenario] = &[
        // The rulings: a spell that targets a spell may be made to target any other spell,
        // Misdirection itself among them though it resolves first, and never itself. The
        // counterspell's only other legal target is Misdirection, so it changes to that, and
        // then has no target left when it resolves.
        Scenario::new("Misdirection makes a counterspell target Misdirection itself")
            .battlefield(P0, &[Card::Plains])
            .hand(P0, &[Prop::Artifact, MISDIRECTION, Prop::Instant])
            .battlefield(P1, &[Card::Island, Card::Island])
            .hand(P1, &[Prop::Instant])
            .actions(&[
                ME.casts(Prop::Artifact),
                THEM.casts(Prop::Instant),
                pitched(ME),
                Resolve,
                ME.has(Zone::Graveyard, MISDIRECTION, 1),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::Instant, 1),
                Resolve,
                ME.controls(Prop::Artifact, 1),
            ]),
        // The ruling: Misdirection asks only that the spell has a single target. Its caster's
        // own Lightning Bolt kills the creature the opponent's was aimed at, and Misdirection
        // still sends the opponent's at the opponent's creature.
        Scenario::new("Misdirection changes a target that is no longer legal")
            .interaction(&[BOLT])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Mountain, Prop::Vanilla])
            .hand(P0, &[MISDIRECTION, Prop::Instant, BOLT])
            .battlefield(P1, &[Card::Mountain, Prop::GreenCreature])
            .hand(P1, &[BOLT])
            .actions(&[
                THEM.casts(BOLT),
                THEM.targets(Prop::Vanilla),
                pitched(ME),
                ME.casts(BOLT),
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                Resolve,
                ME.targets(Prop::GreenCreature),
                Resolve,
                THEM.has(Zone::Graveyard, Prop::GreenCreature, 1),
            ]),
        // The ruling: the new target becomes a target. Ward triggers on Kappa Cannoneer, and
        // the Lightning Bolt's controller can't pay {4}, so it is countered.
        Scenario::new("A spell Misdirection sends at a ward creature triggers ward")
            .interaction(&[BOLT, KAPPA])
            .battlefield(P0, &[Card::Mountain])
            .hand(P0, &[BOLT])
            .battlefield(P1, &[KAPPA, Prop::GreenCreature])
            .hand(P1, &[MISDIRECTION, Prop::Instant])
            .actions(&[
                ME.casts(BOLT),
                ME.targets(Prop::GreenCreature),
                pitched(THEM),
                THEM.targets(KAPPA),
                Resolve,
                ME.has(Zone::Graveyard, BOLT, 1),
                THEM.controls(Prop::GreenCreature, 1),
                THEM.controls(KAPPA, 1),
            ]),
    ];
}

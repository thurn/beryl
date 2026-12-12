// Generated from the card store by `just card header`: notes go below the end marker.
//! Spellskite {2}
//! Artifact Creature — Phyrexian Horror, 0/4
//!
//! {U/P}: Change a target of target spell or ability to this creature. ({U/P} can be paid with
//! either {U} or 2 life.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Spellskite
    .abilities(&[Ability::activated(Cost::mana(mana("{U/P}")))
        .target(&TargetSpec::spell_or_ability())
        .effect(&Effect::OnStack(StackEffect::ChangeTargets {
            of: target(),
            how: TargetChange::ChangeOneTo(Objects::This),
        }))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const SKITE: &str = Card::Spellskite;
    const BOLT: &str = Card::LightningBolt;
    const TERROR: &str = Card::Terror;
    const FROST: &str = Card::FrostBreath;

    /// The Phyrexian question of the activation: how many symbols are paid with life, asked
    /// because an Island could pay instead.
    const fn paying_life_for(symbols: u8) -> Action {
        ME.answers(DecisionKind::Mode, Pick::Number { n: symbols as u64 })
    }

    pub const SCENARIOS: &[Scenario] = &[
        // The opponent's removal is moved onto Spellskite, which survives the 3 damage, and
        // the {U/P} is paid with 2 life.
        Scenario::new("Spellskite takes a spell's target and is paid with 2 life")
            .interaction(&[BOLT])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[SKITE, Card::Island, Prop::Vanilla])
            .battlefield(P1, &[Card::Mountain])
            .hand(P1, &[BOLT])
            .actions(&[
                THEM.casts(BOLT),
                THEM.targets(Prop::Vanilla),
                ME.activates(SKITE, 0),
                paying_life_for(1),
                Resolve,
                Resolve,
                ME.life(18),
                ME.controls(Prop::Vanilla, 1),
                ME.controls(SKITE, 1),
            ]),
        // The ruling: the target is changed only if the new target would be legal. Terror
        // can't target an artifact creature, so it still kills the Elk.
        Scenario::new("Spellskite can't take the target of a spell that can't target it")
            .interaction(&[TERROR])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[SKITE, Card::Island, Prop::Vanilla])
            .battlefield(P1, &[Card::Swamp, Card::Swamp])
            .hand(P1, &[TERROR])
            .actions(&[
                THEM.casts(TERROR),
                ME.activates(SKITE, 0),
                paying_life_for(1),
                Resolve,
                Resolve,
                ME.has(Zone::Graveyard, Prop::Vanilla, 1),
                ME.controls(SKITE, 1),
            ]),
        // The ruling: only one target is changed. Frost Breath names two creatures, and
        // Spellskite takes the place of the Elk, which stays untapped.
        Scenario::new("Spellskite changes only one target of a spell with two")
            .interaction(&[FROST])
            .at(2, P1, TurnStep::PrecombatMain)
            .battlefield(
                P0,
                &[SKITE, Card::Island, Prop::Vanilla, Prop::GreenCreature],
            )
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island])
            .hand(P1, &[FROST])
            .actions(&[
                THEM.casts(FROST),
                THEM.target_count(2),
                THEM.targets(Prop::Vanilla),
                THEM.targets(Prop::GreenCreature),
                ME.activates(SKITE, 0),
                paying_life_for(1),
                Resolve,
                ME.targets(Prop::Vanilla),
                Resolve,
                ME.tapped(SKITE, 1),
                ME.tapped(Prop::Vanilla, 0),
                ME.tapped(Prop::GreenCreature, 1),
            ]),
    ];
}

// Generated from the card store by `just card header`: notes go below the end marker.
//! Screaming Nemesis {2}{R}
//! Creature — Spirit, 3/3
//!
//! Haste
//! Whenever this creature is dealt damage, it deals that much damage to any other target. If a
//! player is dealt damage this way, they can't gain life for the rest of the game.
// End of the generated card header.

use crate::prelude::*;

use vellum_card::SpecIx;

pub static CARD: CardDef = Printed::ScreamingNemesis
    .keywords(Keywords::HASTE)
    .abilities(&[Ability::triggered(&Trigger::IS_DEALT_DAMAGE)
        .target(&TargetSpec::any_target().other())
        .effect(&sequence(&[
            Effect::DealDamage {
                to: Recipients::target(SpecIx::new(0)),
                amount: Amount::Carried,
            },
            if_then(
                Condition::Did,
                &cant_gain_life(Players::Target(SpecIx::new(0)), Duration::Indefinite),
            ),
        ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const NEMESIS: &str = Card::ScreamingNemesis;

    /// P1 casts Lightning Bolt at Nemesis, so it is dealt lethal damage and its trigger still
    /// resolves, and then casts a sorcery that gains its controller 3 life.
    const fn bolted(name: &'static str, p1: &'static [&'static str]) -> Scenario {
        Scenario::new(name)
            .interaction(&[Card::LightningBolt])
            .at(1, P1, TurnStep::PrecombatMain)
            .battlefield(P0, &[NEMESIS])
            .battlefield(P1, p1)
            .hand(P1, &[Card::LightningBolt, Prop::Sorcery])
    }

    pub const SCENARIOS: &[Scenario] = &[
        bolted(
            "Screaming Nemesis dealt damage hits the opponent and stops their life gain",
            &[Card::Mountain, Card::Plains, Prop::Vanilla],
        )
        .actions(&[
            THEM.casts(Card::LightningBolt),
            THEM.targets(NEMESIS),
            Resolve,
            ME.targets_player(THEM),
            Resolve,
            ME.has(Zone::Graveyard, NEMESIS, 1),
            THEM.life(17),
            THEM.casts(Prop::Sorcery),
            Resolve,
            THEM.life(17),
        ]),
        bolted(
            "Screaming Nemesis damaging a creature leaves life gain alone",
            &[Card::Mountain, Card::Plains, Prop::Vanilla, Prop::Vanilla],
        )
        .actions(&[
            THEM.casts(Card::LightningBolt),
            THEM.targets(NEMESIS),
            Resolve,
            ME.targets(Prop::Vanilla),
            Resolve,
            THEM.has(Zone::Graveyard, Prop::Vanilla, 1),
            THEM.casts(Prop::Sorcery),
            Resolve,
            THEM.life(23),
        ]),
    ];
}

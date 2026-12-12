// Generated from the card store by `just card header`: notes go below the end marker.
//! Glorybringer {3}{R}{R}
//! Creature — Dragon, 4/4
//!
//! Flying, haste
//! You may exert this creature as it attacks. When you do, it deals 4 damage to target non-Dragon
//! creature an opponent controls. (An exerted creature won't untap during your next untap step.)
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Glorybringer
    .keywords(Keywords::FLYING.union(Keywords::HASTE))
    .abilities(&[
        Ability::exert(Some(AbilityIx::new(1))),
        Ability::triggered(&Trigger::REFLEXIVE)
            .target(&TargetSpec::one(
                TargetKind::Permanent,
                Filter::All(&[
                    Filter::Types(Types::CREATURE),
                    Filter::Not(&Filter::Subtype(Subtype::Dragon)),
                    Filter::Whose(&Players::EachOpponent),
                ]),
            ))
            .effect(&Effect::DealDamage {
                to: Recipients::Permanents(target()),
                amount: Amount::Fixed(4),
            }),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const GLORY: &str = Card::Glorybringer;
    const MASTODON: &str = Card::SiegeMastodon;
    const OBLIGATOR: &str = Card::EldraziObligator;

    pub const SCENARIOS: &[Scenario] = &[
        // Siege Mastodon is a 3/5: 4 damage marks it without killing it.
        Scenario::new("Exerting Glorybringer deals 4 damage, which a 3/5 survives")
            .interaction(&[MASTODON])
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[GLORY])
            .battlefield(P1, &[MASTODON])
            .actions(&[
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(GLORY),
                ME.tapped(GLORY, 1),
                ME.yes(),
                THEM.controls(MASTODON, 1),
                ME.tapped(GLORY, 1),
            ]),
        // Ruling: a creature exerted by a player who controls it until end of turn untaps in
        // its owner's untap step. Eldrazi Obligator steals the opponent's Glorybringer, which
        // is exerted with no legal target for its linked ability (another ruling), and it
        // untaps as its owner's turn begins.
        Scenario::new("Glorybringer stolen and exerted untaps in its owner's untap step")
            .interaction(&[OBLIGATOR, Card::StripMine])
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(
                P0,
                &[
                    Card::Mountain,
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                    Card::StripMine,
                ],
            )
            .hand(P0, &[OBLIGATOR])
            .battlefield(P1, &[GLORY])
            .library(P0, &[Card::Mountain; 3])
            .library(P1, &[Card::Mountain; 3])
            .actions(&[
                ME.casts(OBLIGATOR),
                Resolve,
                ME.yes(),
                ME.controls(GLORY, 1),
                Resolve,
                advance_to(1, TurnStep::BeginningOfCombat),
                ME.passes(),
                ME.attacks_with(GLORY),
                ME.done_attacking(),
                ME.tapped(GLORY, 1),
                ME.yes(),
                advance_to(2, TurnStep::Upkeep),
                THEM.controls(GLORY, 1),
                THEM.tapped(GLORY, 0),
            ]),
    ];
}

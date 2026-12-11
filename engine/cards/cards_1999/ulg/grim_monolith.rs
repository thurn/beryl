// Generated from the card store by `just card header`: notes go below the end marker.
//! Grim Monolith {2}
//! Artifact
//!
//! This artifact doesn't untap during your untap step.
//! {T}: Add {C}{C}{C}.
//! {4}: Untap this artifact.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::GrimMonolith
    .abilities(&[
        Ability::rule_change(&RuleChange {
            players: Players::You,
            what: Governed::UntapInUntapStep(Objects::This),
            when: When::Never,
        }),
        Ability::mana(Cost::TAP, ManaSet::of(ManaColor::Colorless, 3)),
        Ability::activated(Cost::mana(mana("{4}"))).effect(&Effect::Untap(this())),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MONOLITH: &str = Card::GrimMonolith;

    pub const SCENARIOS: &[Scenario] = &[Scenario::new("Four mana untaps a tapped Grim Monolith")
        .permanents(P0, &[Permanent::new(MONOLITH).tapped()])
        .battlefield(P0, &[Card::Island; 4])
        .actions(&[
            ME.activates(MONOLITH, 2),
            Resolve,
            ME.tapped(MONOLITH, 0),
            ME.tapped(Card::Island, 4),
        ])];
}

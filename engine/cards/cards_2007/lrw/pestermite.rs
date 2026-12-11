// Generated from the card store by `just card header`: notes go below the end marker.
//! Pestermite {2}{U}
//! Creature — Faerie Rogue, 2/1
//!
//! Flash
//! Flying
//! When this creature enters, you may tap or untap target permanent.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = Printed::Pestermite
    .keywords(Keywords::FLASH.union(Keywords::FLYING))
    .abilities(&[when_enters(&may(
        you(),
        &if_else(
            Condition::Is(target(), Filter::Tapped),
            &Effect::Untap(target()),
            &Effect::Tap(target()),
        ),
    ))
    .target(&TargetSpec::permanent(Filter::Any))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const MITE: &str = Card::Pestermite;

    const fn setup(name: &'static str) -> Scenario {
        Scenario::new(name)
            .battlefield(P0, &[Card::Island; 4])
            // The land drop holds priority after the trigger, so the game does not move on to
            // the opponent's untap step before the scenario looks at the permanent.
            .hand(P0, &[MITE, Card::Island])
    }

    pub const SCENARIOS: &[Scenario] = &[
        setup("Pestermite taps an untapped permanent")
            .permanents(P1, &[Permanent::new(Prop::GreenCreature)])
            .actions(&[
                ME.casts(MITE),
                Resolve,
                ME.targets(Prop::GreenCreature),
                Resolve,
                ME.yes(),
                stack(0),
                THEM.tapped(Prop::GreenCreature, 1),
            ]),
        setup("Pestermite taps a land")
            .battlefield(P1, &[Card::Plains])
            .actions(&[
                ME.casts(MITE),
                Resolve,
                ME.targets(Card::Plains),
                Resolve,
                ME.yes(),
                THEM.tapped(Card::Plains, 1),
            ]),
        setup("Pestermite taps a flier")
            .battlefield(P1, &[Prop::Flier])
            .actions(&[
                ME.casts(MITE),
                Resolve,
                ME.targets(Prop::Flier),
                Resolve,
                ME.yes(),
                THEM.tapped(Prop::Flier, 1),
            ]),
        setup("Pestermite untaps a tapped permanent")
            .permanents(P1, &[Permanent::new(Prop::GreenCreature).tapped()])
            .actions(&[
                THEM.tapped(Prop::GreenCreature, 1),
                ME.casts(MITE),
                Resolve,
                ME.targets(Prop::GreenCreature),
                Resolve,
                ME.yes(),
                THEM.tapped(Prop::GreenCreature, 0),
            ]),
        setup("Pestermite can leave the permanent alone")
            .battlefield(P1, &[Prop::GreenCreature])
            .actions(&[
                ME.casts(MITE),
                Resolve,
                ME.targets(Prop::GreenCreature),
                Resolve,
                ME.no(),
                THEM.tapped(Prop::GreenCreature, 0),
            ]),
    ];
}

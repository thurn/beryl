// Generated from the card store by `just card header`: notes go below the end marker.
//! Ulvenwald Captive {1}{G}
//! Creature — Werewolf Horror, 1/2
//!
//! Defender
//! {T}: Add {G}.
//! {5}{G}{G}: Transform this creature.
//!
//! Ulvenwald Abomination
//! Creature — Eldrazi Werewolf, 4/6
//!
//! {T}: Add {C}{C}.
// End of the generated card header.

use crate::prelude::*;

pub static CARD: CardDef = card_with_shape(
    Card::UlvenwaldCaptive,
    PrintedShape::UlvenwaldCaptive,
    &[
        Printed::UlvenwaldCaptive
            .keywords(Keywords::DEFENDER)
            .abilities(&[
                Ability::tap_for_mana(ManaSet::one(ManaColor::Green)),
                Ability::activated(Cost::mana(ManaCost::new(5, [0, 0, 0, 0, 2, 0])))
                    .effect(&transform(this())),
            ]),
        Printed::UlvenwaldAbomination
            .abilities(&[Ability::tap_for_mana(ManaSet::of(ManaColor::Colorless, 2))]),
    ],
);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const CAPTIVE: &str = Card::UlvenwaldCaptive;
    const ABOMINATION: &str = "Ulvenwald Abomination";
    const F: &str = Card::Forest;

    pub const SCENARIOS: &[Scenario] = &[
        Scenario::new("its green pays for a green spell")
            .battlefield(P0, &[CAPTIVE, Card::Plains])
            .hand(P0, &[Prop::GreenCreature])
            .actions(&[
                ME.casts(Prop::GreenCreature),
                Resolve,
                ME.controls(Prop::GreenCreature, 1),
            ]),
        Scenario::new("it and five lands can't pay to transform it")
            .battlefield(P0, &[CAPTIVE, F, F, F, F, F])
            .hand(P0, &[F])
            .actions(&[ME.can_activate(CAPTIVE, false)]),
        Scenario::new("it and six lands transform it into a 4/6")
            .battlefield(P0, &[CAPTIVE, F, F, F, F, F, F])
            .actions(&[
                ME.activates(CAPTIVE, 1),
                Resolve,
                ME.controls(ABOMINATION, 1),
                ME.pt(ABOMINATION, 4, 6),
            ]),
        Scenario::new("the back face taps for two colorless")
            .permanents(P0, &[Permanent::new(CAPTIVE).transformed()])
            .actions(&[
                ME.activates(ABOMINATION, 0),
                ME.mana(ManaColor::Colorless, 2),
            ]),
    ];
}

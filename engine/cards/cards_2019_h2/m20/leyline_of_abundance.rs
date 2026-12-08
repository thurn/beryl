// Generated from the card store by `just card header`: notes go below the end marker.
//! Leyline of Abundance {2}{G}{G}
//! Enchantment
//!
//! If this card is in your opening hand, you may begin the game with it on the battlefield.
//! Whenever you tap a creature for mana, add an additional {G}.
//! {6}{G}{G}: Put a +1/+1 counter on each creature you control.
// End of the generated card header.

use crate::prelude::*;

static BEGIN_ON_BATTLEFIELD: PutOnto = PutOnto {
    objects: Objects::This,
    under: None,
    tapped: false,
    linked: false,
    attacking: None,
    counters: None,
};

static EXTRA_GREEN: ManaChange = ManaChange::Adds {
    tapped: Tapped::Your(Filter::Types(Types::CREATURE)),
    added: Added::Of(ManaSet::one(ManaColor::Green)),
};

pub static CARD: CardDef = Printed::LeylineOfAbundance
    .abilities(&[
        Ability::opening_hand(&OpeningHand {
            only_if: None,
            action: &put_onto_battlefield(&BEGIN_ON_BATTLEFIELD),
        }),
        Ability::mana_change(&EXTRA_GREEN),
        Ability::activated(Cost::mana(mana("{6}{G}{G}"))).effect(&add_counters(
            permanents(creature_you_control()),
            CounterKind::PlusOne,
            1,
        )),
    ])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const LEYLINE: &str = Card::LeylineOfAbundance;
    const FOREST: &str = Card::Forest;
    const MYR: &str = Card::GoldMyr;

    pub const SCENARIOS: &[Scenario] = &[
        // On the draw, the Leyline has to enter untapped to be untapped on the first turn.
        Scenario::new(
            "a Leyline of Abundance in the opening hand begins on the battlefield untapped",
        )
        .pregame(P1)
        .library(
            P0,
            &[
                LEYLINE, FOREST, FOREST, FOREST, FOREST, FOREST, FOREST, FOREST,
            ],
        )
        .library(P1, &[FOREST; 8])
        .actions(&[
            Action::answer(P1, DecisionKind::KeepOrMulligan, Pick::Keep),
            Action::answer(P0, DecisionKind::KeepOrMulligan, Pick::Keep),
            ME.picks_up_to(LEYLINE),
            ME.controls(LEYLINE, 1),
            ME.tapped(LEYLINE, 0),
            ME.has(Zone::Hand, LEYLINE, 0),
        ]),
        // Six Forests and Gold Myr make seven mana; the Myr, a creature tapped for mana, makes
        // the eighth that pays {6}{G}{G}.
        Scenario::new("a creature tapped for mana adds the {G} that pays for Leyline of Abundance")
            .interaction(&[MYR])
            .battlefield(
                P0,
                &[LEYLINE, MYR, FOREST, FOREST, FOREST, FOREST, FOREST, FOREST],
            )
            .actions(&[
                ME.activates(LEYLINE, 2),
                ME.tapped(MYR, 1),
                ME.tapped(FOREST, 6),
                Resolve,
                Action::assert(Assertion::Counters {
                    player: P0,
                    card: MYR,
                    kind: CounterKind::PlusOne,
                    count: 1,
                }),
            ]),
        // With a land to play, the player has priority to pass or play it, and nothing else:
        // seven mana is one short of {6}{G}{G}.
        Scenario::new("seven Forests do not pay for Leyline of Abundance's ability")
            .battlefield(
                P0,
                &[
                    LEYLINE, FOREST, FOREST, FOREST, FOREST, FOREST, FOREST, FOREST,
                ],
            )
            .hand(P0, &[FOREST])
            .actions(&[ME.deciding(DecisionKind::Priority, 2)]),
    ];
}

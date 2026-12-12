// Generated from the card store by `just card header`: notes go below the end marker.
//! Shark Typhoon {5}{U}
//! Enchantment
//!
//! Whenever you cast a noncreature spell, create an X/X blue Shark creature token with flying,
//! where X is that spell's mana value.
//! Cycling {X}{1}{U} ({X}{1}{U}, Discard this card: Draw a card.)
//! When you cycle this card, create an X/X blue Shark creature token with flying.
// End of the generated card header.

use crate::prelude::*;
use crate::tokens::SHARK;

/// "Create an X/X blue Shark creature token with flying, where X is that spell's mana value":
/// the spell's mana value counts the X it was cast with.
static CAST_SHARK: SizedTokens = SizedTokens {
    player: Players::You,
    token: &SHARK,
    count: Amount::Fixed(1),
    size: Amount::ManaValue(Objects::TriggeredOn),
};

/// "Create an X/X blue Shark creature token with flying": X is the X paid to cycle it.
static CYCLED_SHARK: SizedTokens = SizedTokens {
    size: Amount::X,
    ..CAST_SHARK
};

pub static CARD: CardDef = Printed::SharkTyphoon
    .abilities(&[
        Ability::triggered(&Trigger::casts(Players::You, noncreature()))
            .effect(&Effect::CreateSizedTokens(&CAST_SHARK)),
        Ability::cycling(mana("{X}{1}{U}")),
        Ability::when_cycled(&Effect::CreateSizedTokens(&CYCLED_SHARK)),
    ])
    .card()
    .creating(&[&SHARK]);

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;
    use crate::tokens::SHARK_TOKEN;

    const TYPHOON: &str = Card::SharkTyphoon;
    const SANDBAR: &str = Card::LonelySandbar;
    const SPELL: &str = Prop::UntargetedSpell;
    /// Shark Typhoon's cycling ability.
    const CYCLING: u8 = 1;

    pub const SCENARIOS: &[Scenario] = &[
        // The "when you cycle" ability triggers as the cycling ability is activated, so it goes
        // on the stack above it and resolves first: the Shark is there before the draw.
        Scenario::new("Shark Typhoon cycled for 2 makes a 2/2 flying Shark before the draw")
            .battlefield(P0, &[Card::Island; 4])
            .hand(P0, &[TYPHOON])
            .library(P0, &[Card::Island; 3])
            .actions(&[
                ME.activates(TYPHOON, CYCLING),
                ME.x(2),
                ME.has(Zone::Graveyard, TYPHOON, 1),
                Resolve,
                ME.controls(SHARK_TOKEN, 1),
                ME.token_pt(SHARK_TOKEN, 2, 2),
                ME.has_cards(Zone::Hand, 0),
                Resolve,
                ME.has_cards(Zone::Hand, 1),
            ]),
        // X may be 0: the trigger still makes a Shark, a 0/0 that dies at once.
        Scenario::new("Shark Typhoon cycled for 0 makes a 0/0 Shark that dies")
            .battlefield(P0, &[Card::Island; 3])
            .hand(P0, &[TYPHOON])
            .library(P0, &[Card::Island; 3])
            .actions(&[
                ME.activates(TYPHOON, CYCLING),
                ME.x(0),
                Resolve,
                ME.controls(SHARK_TOKEN, 0),
                Resolve,
                ME.has_cards(Zone::Hand, 1),
            ]),
        // "When you cycle this card" is about this card only: cycling another card with
        // Shark Typhoon already in the graveyard makes no Shark.
        Scenario::new("cycling another card makes no Shark")
            .interaction(&[SANDBAR])
            .battlefield(P0, &[Card::Island])
            .hand(P0, &[SANDBAR])
            .graveyard(P0, &[TYPHOON])
            .library(P0, &[Card::Island; 3])
            .actions(&[
                ME.activates(SANDBAR, 2),
                Resolve,
                ME.controls(SHARK_TOKEN, 0),
                ME.has(Zone::Hand, Card::Island, 1),
            ]),
        // The cast trigger's X is the noncreature spell's mana value, 3.
        Scenario::new("a three-mana noncreature spell makes a 3/3 Shark")
            .battlefield(P0, &[TYPHOON, Card::Island, Card::Island, Card::Island])
            .hand(P0, &[SPELL])
            .actions(&[
                ME.casts(SPELL),
                Resolve,
                ME.controls(SHARK_TOKEN, 1),
                ME.token_pt(SHARK_TOKEN, 3, 3),
            ]),
    ];
}

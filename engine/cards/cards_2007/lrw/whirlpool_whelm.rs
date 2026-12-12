// Generated from the card store by `just card header`: notes go below the end marker.
//! Whirlpool Whelm {1}{U}
//! Instant
//!
//! Clash with an opponent, then return target creature to its owner's hand. If you win, you may put
//! that creature on top of its owner's library instead. (Each clashing player reveals the top card
//! of their library, then puts that card on their choice of the top or bottom. A player wins if
//! their card had a greater mana value.)
// End of the generated card header.

use crate::prelude::*;

static PUT_ON_TOP: Effect = put_into_library(target(), LibraryPosition::Top);
static RETURN: Effect = return_to_hand(target());

pub static CARD: CardDef = Printed::WhirlpoolWhelm
    .abilities(&[Ability::spell()
        .target(&TargetSpec::creature())
        .effect(&sequence(&[
            clash_with_an_opponent(),
            if_then(Condition::WonClash, &may(Players::You, &PUT_ON_TOP)),
            if_then(Condition::Not(&Condition::Did), &RETURN),
        ]))])
    .card();

#[cfg(feature = "scenarios")]
pub mod scenarios {
    use crate::prelude::*;

    const WHELM: &str = Card::WhirlpoolWhelm;
    const BASE: Scenario = Scenario::setup()
        .battlefield(P0, &[Card::Island, Card::Island])
        .hand(P0, &[WHELM, Card::Plains])
        .battlefield(P1, &[Prop::Vanilla]);

    pub const SCENARIOS: &[Scenario] = &[
        // The caster's card is a three-drop against a land: the caster wins the clash, and
        // the opponent chooses where their card goes before the caster chooses for the
        // creature.
        BASE.titled("Whirlpool Whelm: a won clash puts the creature on top of its library")
            .library(P0, &[Prop::Flier, Card::Island])
            .library(P1, &[Card::Island, Card::Island])
            .actions(&[
                ME.casts(WHELM),
                Resolve,
                ME.yes(),
                THEM.yes(),
                ME.yes(),
                THEM.controls(Prop::Vanilla, 0),
                THEM.has(Zone::Hand, Prop::Vanilla, 0),
                THEM.library_top(&[Prop::Vanilla, Card::Island]),
            ]),
        BASE.titled("Whirlpool Whelm: declining after a won clash returns the creature to hand")
            .library(P0, &[Prop::Flier, Card::Island])
            .library(P1, &[Card::Island, Card::Island])
            .actions(&[
                ME.casts(WHELM),
                Resolve,
                ME.yes(),
                THEM.yes(),
                ME.no(),
                THEM.controls(Prop::Vanilla, 0),
                THEM.has(Zone::Hand, Prop::Vanilla, 1),
                THEM.library_top(&[Card::Island, Card::Island]),
            ]),
        BASE.titled("Whirlpool Whelm: a lost clash returns the creature to hand")
            .library(P0, &[Card::Island, Card::Island])
            .library(P1, &[Prop::Flier, Card::Island])
            .actions(&[
                ME.casts(WHELM),
                Resolve,
                ME.yes(),
                THEM.yes(),
                THEM.controls(Prop::Vanilla, 0),
                THEM.has(Zone::Hand, Prop::Vanilla, 1),
                THEM.library_top(&[Prop::Flier, Card::Island]),
            ]),
        // The target is gone when Whirlpool Whelm resolves, so none of it happens: nobody
        // reveals a card, and the libraries keep their tops.
        Scenario::new("Whirlpool Whelm: an illegal target means no clash")
            .at(1, P0, TurnStep::PrecombatMain)
            .battlefield(P0, &[Card::Island, Card::Island, Prop::Vanilla])
            .hand(P0, &[WHELM, Card::Plains])
            .battlefield(P1, &[Card::Island, Card::Island, Card::Island])
            .hand(P1, &[Prop::Removal])
            .library(P0, &[Prop::Flier, Card::Island])
            .library(P1, &[Prop::Flier, Card::Island])
            .actions(&[
                ME.casts(WHELM),
                THEM.casts(Prop::Removal),
                THEM.targets(Prop::Vanilla),
                Resolve,
                ME.has(Zone::Hand, Prop::Vanilla, 1),
                stack(0),
                ME.has(Zone::Graveyard, WHELM, 1),
                ME.library_top(&[Prop::Flier, Card::Island]),
                THEM.library_top(&[Prop::Flier, Card::Island]),
            ]),
    ];
}

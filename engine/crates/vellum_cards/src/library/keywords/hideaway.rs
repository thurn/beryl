//! Hideaway ([CR 702.75a](https://yawgatog.com/resources/magic-rules/#R70275a)), on Shelldock
//! Isle: "When this permanent enters, look at the top N cards of your library. Exile one of
//! them face down and put the rest on the bottom of your library in a random order."

use vellum_engine::{TurnStep, Zone};
use vellum_scenario::{P0, P1, Scenario};
use vellum_scenario_types::{ME, Resolve, advance_to, stack};

use crate::{names, props};

/// The hidden spell: a vanilla creature, cast for nothing.
const SPELL: &str = props::VANILLA.card;

/// A land with hideaway 4 that enters tapped and whose "{U}, {T}" ability plays the hidden
/// card for free once a library has twenty or fewer cards.
pub const SHELLDOCK: &str = names::SHELLDOCK_ISLE;

/// Shelldock Isle's player looks at the top four cards of their library and hides a vanilla
/// creature card face down. Two turns later the opponent's library holds twenty cards, so "{U}, {T}:
/// You may play the exiled card without paying its mana cost if a library has twenty or fewer
/// cards in it" casts the creature for nothing. The hidden card is a spell, cast during the
/// ability's resolution (see CR 608.2g).
pub const SCENARIOS: &[Scenario] = &[Scenario::new(
    "Shelldock Isle hides a spell and casts it free once a library has twenty cards",
)
.hand(P0, &[SHELLDOCK])
.battlefield(P0, &[names::ISLAND])
.library(
    P0,
    &[
        SPELL,
        names::ISLAND,
        names::ISLAND,
        names::ISLAND,
        names::ISLAND,
        names::ISLAND,
    ],
)
.library(P1, &[names::PLAINS; 21])
.actions(&[
    ME.plays(SHELLDOCK),
    stack(1),
    Resolve,
    ME.picks(SPELL),
    ME.has(Zone::Exile, SPELL, 1),
    ME.tapped(SHELLDOCK, 1),
    advance_to(3, TurnStep::PrecombatMain),
    ME.activates(SHELLDOCK, 3),
    Resolve,
    ME.chooses(vellum_engine::DecisionKind::CastOffer, SPELL),
    Resolve,
    ME.controls(SPELL, 1),
    ME.has(Zone::Exile, SPELL, 0),
])];

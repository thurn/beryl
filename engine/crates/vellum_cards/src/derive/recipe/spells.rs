//! Openings that play spells at the other player: crimes, and a spell copied.

use vellum_card::{CardDef, Seat};
use vellum_engine::DecisionKind;
use vellum_scenario::{Action, P0, P1, Pick};

use super::opening::Opening;
use crate::derive::play::Stimulus;
use crate::derive::position::Place;
use crate::names;

/// The other player of a two-player game.
fn other(player: Seat) -> Seat {
    if player == P0 { P1 } else { P0 }
}

/// Aims the spell `player` is casting at the other player.
fn at_other(out: &mut Opening, player: Seat) {
    out.stimuli.push(Stimulus::Aim(Action::answer(
        player,
        DecisionKind::Target,
        Pick::Player {
            player: other(player),
        },
    )));
}

/// `player` commits two crimes in one turn: Lightning Bolt at the other player, twice. The
/// second shows an ability that triggers only once each turn apart from one that triggers on
/// each crime.
pub(super) fn crimes(def: &'static CardDef, place: Place, player: Seat) -> Opening {
    let mut out = Opening::new(def, place, "commit two crimes");
    out.own_turn(player);
    out.permanent(player, names::MOUNTAIN);
    out.permanent(player, names::MOUNTAIN);
    for _ in 0..2 {
        out.cast(def, player, names::LIGHTNING_BOLT);
        at_other(&mut out, player);
    }
    // The second Bolt is a second card in the hand.
    let setup = &mut out.start.setup.players[player.index()];
    setup.hand = Vec::leak([setup.hand, &[names::LIGHTNING_BOLT]].concat());
    out
}

/// `player` casts Enraged Huorn, whose ability makes the Ring tempt them as it enters.
pub(super) fn ring_tempts(def: &'static CardDef, place: Place, player: Seat) -> Opening {
    let mut out = Opening::new(def, place, "the Ring tempts a player");
    out.own_turn(player);
    for _ in 0..5 {
        out.permanent(player, names::FOREST);
    }
    out.cast(def, player, names::ENRAGED_HUORN);
    out
}

/// `player` casts Lightning Bolt at the other player and copies it with Fork: a spell cast,
/// then a spell cast and a copy put on the stack.
pub(super) fn copy_spell(def: &'static CardDef, place: Place, player: Seat) -> Opening {
    let mut out = Opening::new(def, place, "cast a spell and copy it");
    out.own_turn(player);
    for _ in 0..3 {
        out.permanent(player, names::MOUNTAIN);
    }
    out.cast(def, player, names::LIGHTNING_BOLT);
    at_other(&mut out, player);
    // Fork answers with Lightning Bolt still on the stack.
    out.cast(def, player, names::FORK);
    out.stimuli.pop();
    out.stimuli.push(Stimulus::TryRespond(
        player,
        Action::cast(player, names::FORK),
    ));
    out.aim(player, names::LIGHTNING_BOLT);
    out
}

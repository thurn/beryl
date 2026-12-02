//! Picks from a graveyard: a target from either player's graveyard, and a look at the
//! player's own graveyard that may return a card the filter describes.

use beryl_cards::names::{
    ELITE_SPELLBINDER, OVERLORD_OF_THE_BALEMURK, REANIMATE, SNAPCASTER_MAGE, SWAMP,
};
use beryl_engine::TurnStep;
use beryl_scenario::{P0, P1, Scenario};
use beryl_session::prompt::{ButtonId, Lies, PromptView, Purpose, ShapeBody};
use beryl_session::protocol::{Candidate, Side, ZoneName};

use crate::play::Play;

const BOTH: Scenario = Scenario::new("two graveyards")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[REANIMATE])
    .battlefield(P0, &[SWAMP])
    .graveyard(P0, &[ELITE_SPELLBINDER])
    .graveyard(P1, &[SNAPCASTER_MAGE, SWAMP])
    .library(P0, &[SWAMP; 6])
    .library(P1, &[SWAMP; 6]);

fn shown(prompt: &PromptView) -> Side {
    let Some(Lies {
        player,
        zone: ZoneName::Graveyard,
    }) = prompt.from
    else {
        panic!("expected a graveyard chooser");
    };
    player
}

#[test]
fn either_graveyard_can_supply_a_target() {
    let mut play = Play::scenario(&BOTH);
    let reanimate = play.named(REANIMATE, ZoneName::Hand, Side::You)[0];
    let your_creature = play.named(ELITE_SPELLBINDER, ZoneName::Graveyard, Side::You)[0];
    let their_creature = play.named(SNAPCASTER_MAGE, ZoneName::Graveyard, Side::Opponent)[0];
    let their_land = play.named(SWAMP, ZoneName::Graveyard, Side::Opponent)[0];
    assert_eq!(play.on(reanimate), None);
    let decision = play.decision();
    assert!(decision.prompt.is(Purpose::Target));
    assert_eq!(shown(&decision.prompt), Side::Opponent);
    assert_eq!(decision.prompt.subtitle, "Target a creature card.");
    let ShapeBody::Pick { tray, blocked, .. } = &decision.prompt.body else {
        panic!("expected a pick from the graveyard");
    };
    assert_eq!(tray, &play.view.players.opponent.graveyard);
    assert!(tray.contains(&their_creature));
    assert_eq!(blocked, &[their_land]);
    assert_eq!(
        decision
            .prompt
            .buttons
            .iter()
            .filter_map(|button| {
                match button.id {
                    ButtonId::ShowGraveyard { player } => Some(player),
                    _ => None,
                }
            })
            .collect::<Vec<_>>(),
        [Side::You, Side::Opponent],
    );
    let opening = play.prompt();
    assert_eq!(play.on(their_land).as_deref(), Some(opening.as_str()));
    assert_eq!(play.on(your_creature).as_deref(), Some(opening.as_str()));

    play.press(ButtonId::ShowGraveyard { player: Side::You });
    let prompt = &play.decision().prompt;
    assert_eq!(shown(prompt), Side::You);
    assert!(matches!(
        &prompt.body,
        ShapeBody::Pick { tray, blocked, .. } if tray == &[your_creature] && blocked.is_empty()
    ));
    play.press(ButtonId::ShowGraveyard {
        player: Side::Opponent,
    });
    assert_eq!(play.prompt(), opening);

    let mut direct = Play::scenario(&BOTH);
    direct.choose(|candidate| matches!(candidate, Candidate::Cast { .. }));
    direct.choose(|candidate| {
        *candidate
            == Candidate::Object {
                slot: your_creature,
            }
    });
    play.press(ButtonId::ShowGraveyard { player: Side::You });
    assert_eq!(play.on(your_creature), None);
    assert_eq!(play.game.state(), direct.game.state());
}

/// Overlord of the Balemurk in hand with the mana to cast it, over a library whose top four
/// cards, milled when it enters, hold one creature.
const BALEMURK: Scenario = Scenario::new("balemurk")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[OVERLORD_OF_THE_BALEMURK])
    .battlefield(P0, &[SWAMP; 5])
    .library(P0, &[SNAPCASTER_MAGE, SWAMP, SWAMP, SWAMP, SWAMP, SWAMP])
    .library(P1, &[SWAMP; 6]);

/// A look at the player's graveyard that may return one card is worded from the filter of
/// the card that asks, as Arena words Overlord of the Balemurk's: "Choose One" over "Return a
/// non-Avatar creature card or a planeswalker card to your hand?" (`6aai5sMxV1o 4:29.6`).
#[test]
fn a_graveyard_return_is_worded_from_its_filter() {
    let mut play = Play::scenario(&BALEMURK);
    play.choose(|candidate| matches!(candidate, Candidate::Cast { .. }));
    while !play.decision().prompt.is(Purpose::Look) {
        play.choose(|candidate| *candidate == Candidate::Pass);
    }
    let snapcaster = play.named(SNAPCASTER_MAGE, ZoneName::Graveyard, Side::You)[0];
    let prompt = &play.decision().prompt;
    assert_eq!(shown(prompt), Side::You);
    assert_eq!(prompt.title, "Choose One");
    assert_eq!(
        prompt.subtitle,
        "Return a non-Avatar creature card or a planeswalker card to your hand?"
    );
    assert_eq!(prompt.words.decline, "Decline");
    // The one card it can take opens picked, as any look's lone card does.
    assert!(
        (play.prompt()).contains(&format!("picked 1 of 0..1: #{snapcaster}\n")),
        "{}",
        play.prompt()
    );
    assert_eq!(play.press(ButtonId::Confirm), None);
    // The card returned is a new object in the hand (CR 400.7).
    assert_eq!(
        play.named(SNAPCASTER_MAGE, ZoneName::Hand, Side::You).len(),
        1
    );
}

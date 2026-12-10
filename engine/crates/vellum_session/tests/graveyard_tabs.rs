//! Picks from a graveyard: a target from either player's graveyard, a look at the player's
//! own graveyard that may return a card the filter describes, and a search of a library and a
//! graveyard together, one zone shown at a time, and a search of a graveyard, a hand and a
//! library that exiles what it finds, all in one tray.

use crate::common::english;
use vellum_cards::names::{
    COUNTERSPELL, DOOMSDAY, ELITE_SPELLBINDER, ISLAND, OVERLORD_OF_THE_BALEMURK, PLAINS, REANIMATE,
    SNAPCASTER_MAGE, SURGICAL_EXTRACTION, SWAMP, TUNDRA,
};
use vellum_engine::TurnStep;
use vellum_scenario::{P0, P1, Scenario};
use vellum_session::prompt::{ButtonId, Lies, PromptView, Purpose, ShapeBody};
use vellum_session::protocol::{Candidate, Side, ZoneName};
use vellum_session::script::{Mark, Subject};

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
    let reanimate = play.named(REANIMATE, ZoneName::Hand, Side::YOU)[0];
    let your_creature = play.named(ELITE_SPELLBINDER, ZoneName::Graveyard, Side::YOU)[0];
    let their_creature = play.named(SNAPCASTER_MAGE, ZoneName::Graveyard, Side::OPPONENT)[0];
    let their_land = play.named(SWAMP, ZoneName::Graveyard, Side::OPPONENT)[0];
    assert_eq!(play.on(reanimate), None);
    let decision = play.decision();
    assert!(decision.prompt.is(Purpose::Target));
    assert_eq!(shown(&decision.prompt), Side::OPPONENT);
    assert_eq!(
        crate::common::english(&decision.prompt.subtitle),
        "Target a creature card."
    );
    let ShapeBody::Pick { tray, blocked, .. } = &decision.prompt.body else {
        panic!("expected a pick from the graveyard");
    };
    assert_eq!(tray, &play.view.players.at(Side::OPPONENT).graveyard);
    assert!(tray.contains(&their_creature));
    assert_eq!(blocked, &[their_land]);
    // The land is marked blocked as well, so a click on it is refused, as one on a card an
    // earlier pick rules out is.
    assert!(decision.prompt.marks.iter().any(|marked| {
        marked.mark == Mark::Blocked && marked.on == Subject::Object { slot: their_land }
    }));
    assert_eq!(
        decision
            .prompt
            .buttons
            .iter()
            .filter_map(|button| {
                match button.id {
                    ButtonId::ShowZone { player, zone } => {
                        assert_eq!(zone, ZoneName::Graveyard);
                        Some(player)
                    }
                    _ => None,
                }
            })
            .collect::<Vec<_>>(),
        [Side::YOU, Side::OPPONENT],
    );
    let opening = play.prompt();
    assert_eq!(play.on(their_land).as_deref(), Some(opening.as_str()));
    assert_eq!(play.on(your_creature).as_deref(), Some(opening.as_str()));

    play.press(ButtonId::ShowZone {
        player: Side::YOU,
        zone: ZoneName::Graveyard,
    });
    let prompt = &play.decision().prompt;
    assert_eq!(shown(prompt), Side::YOU);
    assert!(matches!(
        &prompt.body,
        ShapeBody::Pick { tray, blocked, .. } if tray == &[your_creature] && blocked.is_empty()
    ));
    play.press(ButtonId::ShowZone {
        player: Side::OPPONENT,
        zone: ZoneName::Graveyard,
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
    play.press(ButtonId::ShowZone {
        player: Side::YOU,
        zone: ZoneName::Graveyard,
    });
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
    let snapcaster = play.named(SNAPCASTER_MAGE, ZoneName::Graveyard, Side::YOU)[0];
    let prompt = &play.decision().prompt;
    assert_eq!(shown(prompt), Side::YOU);
    assert_eq!(crate::common::english(&prompt.title), "Choose One");
    assert_eq!(
        crate::common::english(&prompt.subtitle),
        "Return a non-Avatar creature card or a planeswalker card to your hand?"
    );
    assert_eq!(crate::common::english(&prompt.words.decline), "Decline");
    // The one card it can take opens picked, as any look's lone card does.
    assert!(
        (play.prompt()).contains(&format!("picked 1 of 0..1: #{snapcaster}\n")),
        "{}",
        play.prompt()
    );
    assert_eq!(play.press(ButtonId::Confirm), None);
    // The card returned is a new object in the hand (CR 400.7).
    assert_eq!(
        play.named(SNAPCASTER_MAGE, ZoneName::Hand, Side::YOU).len(),
        1
    );
}

/// Doomsday with three cards in its caster's graveyard and six in the library.
const DOOMSDAY_BOARD: Scenario = Scenario::new("doomsday")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[DOOMSDAY])
    .battlefield(P0, &[SWAMP; 3])
    .graveyard(P0, &[COUNTERSPELL, PLAINS, ELITE_SPELLBINDER])
    .library(
        P0,
        &[TUNDRA, ISLAND, ISLAND, ISLAND, ISLAND, SNAPCASTER_MAGE],
    )
    .library(P1, &[SWAMP; 6]);

/// The zone tabs a prompt offers, in their order, with their words.
fn zone_tabs(prompt: &PromptView) -> Vec<(Lies, String)> {
    (prompt.buttons.iter())
        .filter_map(|button| match button.id {
            ButtonId::ShowZone { player, zone } => {
                Some((Lies { player, zone }, english(&button.label)))
            }
            _ => None,
        })
        .collect()
}

/// A search of a library and a graveyard together is Arena's "Choose Cards" browser
/// (`XQi0k3X_Zu0 4:39.0`): "Your Library" and "Your Graveyard" tabs, the library shown first,
/// the cards picked kept across tabs, and "Done" with no count, which answers once five are
/// picked.
#[test]
fn a_search_of_library_and_graveyard_shows_one_zone_at_a_time() {
    let mut play = Play::scenario(&DOOMSDAY_BOARD);
    play.choose(|candidate| matches!(candidate, Candidate::Cast { .. }));
    while !play.decision().prompt.is(Purpose::Search) {
        play.choose(|candidate| *candidate == Candidate::Pass);
    }
    let library = Lies {
        player: Side::YOU,
        zone: ZoneName::Library,
    };
    let graveyard = Lies {
        player: Side::YOU,
        zone: ZoneName::Graveyard,
    };
    let prompt = &play.decision().prompt;
    assert_eq!(crate::common::english(&prompt.title), "Choose Cards");
    assert_eq!(
        crate::common::english(&prompt.subtitle),
        "Click a zone name on the left to view that zone. Choose a card by clicking it."
    );
    assert_eq!(
        zone_tabs(prompt),
        [
            (library, "Your Library".to_owned()),
            (graveyard, "Your Graveyard".to_owned())
        ]
    );
    assert_eq!(prompt.from, Some(library));
    let tray = |play: &Play| match &play.decision().prompt.body {
        ShapeBody::Pick { tray, .. } => tray.clone(),
        _ => panic!("expected a pick"),
    };
    let snapcaster = play.named(SNAPCASTER_MAGE, ZoneName::Library, Side::YOU)[0];
    let tundra = play.named(TUNDRA, ZoneName::Library, Side::YOU)[0];
    let island = play.named(ISLAND, ZoneName::Library, Side::YOU)[0];
    assert_eq!(tray(&play).len(), 6);
    assert!(tray(&play).contains(&snapcaster));
    play.on(snapcaster);
    play.on(tundra);
    play.on(island);

    play.press(ButtonId::ShowZone {
        player: Side::YOU,
        zone: ZoneName::Graveyard,
    });
    assert_eq!(play.decision().prompt.from, Some(graveyard));
    // The graveyard's cards, sorted by name as a search's are.
    let (mut shown, mut lying) = (tray(&play), play.view.players.you().graveyard.clone());
    shown.sort();
    lying.sort();
    assert_eq!(shown, lying);
    let counterspell = play.named(COUNTERSPELL, ZoneName::Graveyard, Side::YOU)[0];
    let plains = play.named(PLAINS, ZoneName::Graveyard, Side::YOU)[0];
    play.on(counterspell);
    let done = |play: &Play| {
        let prompt = &play.decision().prompt;
        let button = (prompt.buttons.iter())
            .find(|button| button.id == ButtonId::Confirm)
            .expect("a Done button");
        assert_eq!(crate::common::english(&button.label), "Done");
        button.enabled
    };
    assert!(!done(&play), "four picked of five");
    play.on(plains);
    assert!(done(&play), "five picked");
    assert!(
        play.prompt().contains("picked 5 of 5:"),
        "the library's picks are kept across tabs: {}",
        play.prompt()
    );
    play.press(ButtonId::Confirm);
    assert!(!play.decision().prompt.is(Purpose::Search));
}

/// Surgical Extraction on the opponent's Snapcaster Mage in their graveyard, with another in
/// each of their hand and library.
const EXTRACTION: Scenario = Scenario::new("surgical extraction")
    .at(3, P0, TurnStep::PrecombatMain)
    .hand(P0, &[SURGICAL_EXTRACTION])
    .battlefield(P0, &[SWAMP])
    .graveyard(P1, &[SNAPCASTER_MAGE])
    .hand(P1, &[SNAPCASTER_MAGE])
    .library(P1, &[SNAPCASTER_MAGE, ISLAND, ISLAND]);

/// A search of three zones that exiles what it finds is Arena's one "Exile" browser
/// (`tovCPHl-gOM 40:24.0`): the copies in the graveyard, the hand and the library all lie in
/// its tray, with no tabs, and "Done" answers with any number picked, none included.
#[test]
fn a_search_that_exiles_lays_out_every_zone_in_one_tray() {
    let mut play = Play::scenario(&EXTRACTION);
    play.choose(|candidate| matches!(candidate, Candidate::Cast { .. }));
    while !play.decision().prompt.is(Purpose::Search) {
        play.choose(|candidate| {
            matches!(
                candidate,
                Candidate::Number { n: 0 } | Candidate::Pass | Candidate::Object { .. }
            )
        });
    }
    let prompt = &play.decision().prompt;
    assert_eq!(english(&prompt.title), "Exile");
    assert!(zone_tabs(prompt).is_empty());
    let ShapeBody::Pick { tray, .. } = &prompt.body else {
        panic!("expected a pick");
    };
    let mut copies = [ZoneName::Graveyard, ZoneName::Hand, ZoneName::Library]
        .into_iter()
        .flat_map(|zone| play.named(SNAPCASTER_MAGE, zone, Side::OPPONENT))
        .collect::<Vec<_>>();
    let mut tray = tray.clone();
    copies.sort();
    tray.sort();
    assert_eq!(tray, copies);
    let labels: Vec<String> = (prompt.buttons.iter())
        .filter(|button| matches!(button.id, ButtonId::Confirm | ButtonId::Decline))
        .map(|button| english(&button.label))
        .collect();
    assert!(labels.iter().all(|label| label == "Done"), "{labels:?}");
    for slot in copies {
        play.on(slot);
    }
    play.press(ButtonId::Confirm);
    assert_eq!(
        play.named(SNAPCASTER_MAGE, ZoneName::Exile, Side::OPPONENT)
            .len(),
        3
    );
}

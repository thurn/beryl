//! The actions of an opening hand, asked after the mulligans and before the first turn: Arena's
//! "Opening Hand Actions", which opens with every card that can act picked and takes the
//! actions still picked by its one button.

use crate::play;

use play::{Play, cards};
use vellum_cards::names::{GEMSTONE_CAVERNS, ISLAND, LEYLINE_OF_THE_VOID};
use vellum_engine::card::Purpose;
use vellum_scenario::{P0, P1, Scenario};
use vellum_session::prompt::ButtonId;
use vellum_session::protocol::{Candidate, Side, ZoneName};

/// The second player keeps a hand that holds Gemstone Caverns and Leyline of the Void, both of
/// which can act from it on the draw.
const ON_THE_DRAW: Scenario = Scenario::new("two opening hand actions on the draw")
    .pregame(P1)
    .library(
        P0,
        &[
            GEMSTONE_CAVERNS,
            LEYLINE_OF_THE_VOID,
            ISLAND,
            ISLAND,
            ISLAND,
            ISLAND,
            ISLAND,
            ISLAND,
        ],
    )
    .library(P1, &[ISLAND; 8]);

/// The human's game kept, to the opening hand's actions.
fn to_the_actions() -> Play {
    let mut play = Play::scenario(&ON_THE_DRAW);
    while !play.decision().prompt.is(Purpose::OpeningHand) {
        assert!(play.decision().prompt.is(Purpose::Mulligan));
        play.choose(|c| *c == Candidate::Keep);
    }
    play
}

/// Both cards open picked. A click on one takes it away, and the button takes the action of
/// the card still picked, as picking that card and then the end does.
#[test]
fn opening_hand_actions_open_picked_and_a_click_takes_one_away() {
    let mut play = to_the_actions();
    let caverns = play.named(GEMSTONE_CAVERNS, ZoneName::Hand, Side::YOU)[0];
    let leyline = play.named(LEYLINE_OF_THE_VOID, ZoneName::Hand, Side::YOU)[0];
    assert_eq!(
        play.prompt(),
        format!(
            "pick opening-hand: Opening Hand Actions\n\
             picked 2 of 0..2: #{leyline} #{caverns}\n\
             selected {}\n\
             confirm[Submit]*\n",
            cards(&[leyline, caverns]),
        )
    );
    play.on(leyline).unwrap();
    assert_eq!(play.press(ButtonId::Confirm), None);
    let mut picked = to_the_actions();
    picked.choose(|c| *c == Candidate::Object { slot: caverns });
    picked.choose(|c| *c == Candidate::Done);
    assert_eq!(play.game.state(), picked.game.state());
    assert!(play.decision().prompt.is(Purpose::Choose));
    assert_eq!(
        play.named(GEMSTONE_CAVERNS, ZoneName::Battlefield, Side::YOU),
        [caverns]
    );
    assert_eq!(
        play.named(LEYLINE_OF_THE_VOID, ZoneName::Hand, Side::YOU),
        [leyline]
    );
}

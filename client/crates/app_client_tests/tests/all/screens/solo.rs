//! The menu and its session commands. A frame check cannot observe a second
//! request, the contents of a restored draft or the session being conceded.

use super::{OPPONENT_DECK, OWN_DECK, START, agents, page, pick, replies, request};
use app_client::Input;
use app_client::command::Reply;
use app_client::driver::{OPEN, Page};
use app_screens::screens::Screen;
use app_screens::screens::start::Message;
use kit_frame::frame::StateBits;
use kit_ui::element::Action;
use kit_ui::input::{Insets, KeyCode, Nav, Size, Window};
use vellum_messages::Msg;
use vellum_protocol::ipc::{CONCEDE, ConcedeRequest, FixtureMessage, LIST_AGENTS, START_GAME};
use vellum_protocol::protocol::Status;
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder};
use vellum_protocol::{SessionError, SessionId, StartRequest};

const ADVANCED: &str = "button \"Advanced\"";
const SEED: &str = "field \"seed\"";

pub(super) fn home(answers: Vec<FixtureMessage>) -> Page {
    let mut messages = vec![
        FixtureMessage::response(LIST_AGENTS, &agents()),
        FixtureMessage::Event {
            event: OPEN.to_owned(),
            payload: "amethyst".into(),
        },
    ];
    messages.extend(answers);
    page(messages)
}

fn setup(answers: Vec<FixtureMessage>) -> Page {
    let mut page = home(answers);
    page.press("button \"Single Player\"");
    page.still();
    page
}

fn fair() -> StartRequest {
    StartRequest {
        fair: true,
        ..request("random")
    }
}

#[test]
fn single_player_starts_once_with_calibrated_effort_and_waits_for_the_deal() {
    let expected = StartRequest {
        work: Some(6_000_000),
        ..fair()
    };
    let mut page = setup(vec![FixtureMessage::asked(START_GAME, &expected, &())]);
    page.give_input(Input::Calibrated {
        level: 15,
        brand: "Test CPU".into(),
        cores: 8,
    });
    page.still();
    page.find("text \"6M\"");
    assert!(page.try_find(SEED).is_err());
    page.press(START);
    page.still();
    page.nav(Nav::Cancel);
    page.key(KeyCode::Enter);
    page.still();
    assert!(
        page.find("button \"Dealing…\"")
            .states()
            .has(StateBits::DISABLED)
    );
    assert_eq!(replies(&page), 1);
}

#[test]
fn only_commander_decks_and_one_to_five_opponents_are_offered() {
    for count in 1..=5 {
        let expected = StartRequest {
            format: Some("commander".to_owned()),
            deck: "commander-urza".to_owned(),
            opponent_deck: None,
            opponents: Some(count),
            ..fair()
        };
        let mut page = setup(vec![FixtureMessage::asked(START_GAME, &expected, &())]);
        page.press("button \"Commander\"");
        page.still();
        assert!(page.try_find(OPPONENT_DECK).is_err());
        page.press(OWN_DECK);
        page.still();
        for name in ["Random", "Dandân", "Dimir Hogaak"] {
            assert!(page.try_find(&format!("menuitem \"{name}\"")).is_err());
        }
        page.press("menuitem \"Urza\"");
        page.still();
        page.press(&format!("button \"{count}\""));
        page.press(START);
        page.still();
        assert_eq!(replies(&page), 1);
    }
}

#[test]
fn shared_deck_and_seed_survive_a_refusal_with_or_without_fair_dealing() {
    for fair_deal in [true, false] {
        let expected = StartRequest {
            deck: "forgetful-fish".to_owned(),
            opponent_deck: None,
            seed: Some(1234),
            fair: fair_deal,
            ..fair()
        };
        let mut page = setup(vec![FixtureMessage::asked(START_GAME, &expected, &())]);
        page.press(OPPONENT_DECK);
        page.still();
        for name in ["Dandân", "Urza"] {
            assert!(page.try_find(&format!("menuitem \"{name}\"")).is_err());
        }
        page.nav(Nav::Cancel);
        page.still();
        pick(&mut page, OWN_DECK, "Dandân");
        assert!(page.try_find(OPPONENT_DECK).is_err());
        page.press(ADVANCED);
        page.still();
        page.type_text(SEED, "1234");
        if !fair_deal {
            page.press("toggle \"Fair deal\"");
        }
        page.still();
        page.press(START);
        page.still();
        assert_eq!(replies(&page), 1);
        page.give_input(Input::Reply(Reply::Started(Err(SessionError::Deck {
            reason: Msg::error_cause("a deck does not fit".to_owned()),
        }))));
        page.still();
        assert!(page.tree().contains("The game could not start."));
        assert!(!page.find(START).states().has(StateBits::DISABLED));
        assert_eq!(page.field("seed").text, "1234");
        assert!(page.try_find(OPPONENT_DECK).is_err());
        assert_eq!(
            page.find("toggle \"Fair deal\"")
                .states()
                .has(StateBits::SELECTED),
            fair_deal
        );
    }
}

#[test]
fn a_restored_invalid_seed_stays_exposed_until_repaired() {
    let mut page = home(Vec::new());
    page.client_mut()
        .apply_handoff(&serde_json::json!({"start":{
            "seed":"4294967296", "deck":"commander-urza", "opponentDeck":"forgetful-fish"
        }}));
    page.press("button \"Single Player\"");
    page.still();
    page.find(SEED);
    assert!(page.find(ADVANCED).states().has(StateBits::SELECTED));
    assert!(page.find(START).states().has(StateBits::DISABLED));
    assert_eq!(page.client_mut().handoff()["start"]["deck"], "random");
    assert_eq!(
        page.client_mut().handoff()["start"]["opponentDeck"],
        "random"
    );
    assert_eq!(replies(&page), 0);
    page.press(SEED);
    page.key(KeyCode::End);
    page.key(KeyCode::Backspace);
    page.still();
    page.find(SEED);
    assert!(!page.find(START).states().has(StateBits::DISABLED));
}

#[test]
fn cancelling_replacement_requires_a_new_confirmation_before_conceding() {
    let mut page = setup(vec![
        FixtureMessage::asked(START_GAME, &fair(), &()),
        FixtureMessage::asked(
            CONCEDE,
            &ConcedeRequest {
                session: SessionId(1),
            },
            &(),
        ),
        FixtureMessage::asked(START_GAME, &fair(), &()),
    ]);
    page.press(START);
    let mut view = ViewBuilder::sample();
    view.script(ScriptBuilder::reset().build());
    let mut update = view.update();
    update.view.status = Status::Thinking;
    page.give_input(Input::Update(Box::new(update)));
    page.still();
    for back in [Some(Nav::Cancel), None] {
        assert_eq!(page.client_mut().screen(), Screen::Game);
        page.client_mut()
            .dispatch(&Action::new(Message::Open(Screen::Start)));
        page.still();
        page.press("button \"New Game\"");
        page.still();
        page.find("button \"Concede & Start\"");
        assert_eq!(page.client_mut().handoff()["focus"], "Return to Game");
        if let Some(nav) = back {
            page.nav(nav);
        } else {
            page.press("button \"Return to Game\"");
        }
        page.still();
        assert_eq!(replies(&page), 1);
    }
    page.client_mut()
        .dispatch(&Action::new(Message::Open(Screen::Start)));
    page.still();
    page.press("button \"New Game\"");
    page.still();
    page.press("button \"Concede & Start\"");
    page.still();
    assert_eq!(replies(&page), 3);
}

#[test]
fn large_text_in_a_short_window_leaves_start_within_reach_after_the_commander_count() {
    use app_client::settings::FontScale;
    let mut page = home(Vec::new()).with_font_scale(FontScale::Percent150);
    page.resize(Window {
        size: Size {
            width: 780.0,
            height: 360.0,
        },
        safe_area: Insets {
            left: 44.0,
            bottom: 21.0,
            ..Insets::default()
        },
        scale: 1.0,
        size_class: None,
    });
    page.still();
    page.nav(Nav::Confirm);
    page.still();
    page.nav(Nav::Right);
    page.nav(Nav::Confirm);
    page.still();
    assert_eq!(page.client_mut().handoff()["start"]["commanderGame"], true);
    for _ in 0..8 {
        page.nav(Nav::Down);
        page.still();
    }
    let start = page.find(START).rect();
    let area = page.find("region \"menu body\"").rect();
    assert!(start.y >= area.y && start.y + start.height <= area.y + area.height);
    assert_eq!(page.client_mut().handoff()["focus"], "Start");
    assert!(!page.find(START).states().has(StateBits::DISABLED));
}

//! The start screen's AI effort: the level calibration measured is the default, the level the
//! player sets with the slider is saved and kept, and a later calibration does not change it.

use vellum_messages::Msg;

use app_client::Input;
use app_client::command::Request;
use app_client::driver::{Page, Recording};
use app_client::settings::Settings;
use kit_ui::input::Size;
use vellum_protocol::ipc::{FixtureMessage, LIST_AGENTS, START_GAME};
use vellum_protocol::protocol::Side;
use vellum_protocol::{AgentView, StartRequest};

const SLIDER: &str = "slider \"AI effort\"";

fn agents() -> Vec<AgentView> {
    vec![AgentView {
        name: "champion".to_owned(),
        title: Msg::literal("CHAMPION"),
        description: Msg::literal("The champion"),
    }]
}

/// The start screen of a fresh install with no game, whose start answers only `work`.
fn start_screen(work: u64) -> Page {
    let request = StartRequest {
        format: None,
        opponents: None,
        agent: "champion".to_owned(),
        seed: None,
        fair: false,
        deck: vellum_protocol::RANDOM_DECK.to_owned(),
        opponent_deck: Some(vellum_protocol::RANDOM_DECK.to_owned()),
        work: Some(work),
    };
    let mut page = Page::new(
        crate::test_data::data(),
        Recording(vec![
            FixtureMessage::response(LIST_AGENTS, &agents()),
            FixtureMessage::asked(START_GAME, &request, &()),
        ])
        .into(),
        Side::YOU,
        Size {
            width: 1440.0,
            height: 900.0,
        },
    )
    .unwrap();
    page.still();
    page.press("button \"Single Player\"");
    page.still();
    page.press("button \"Advanced\"");
    page.still();
    page
}

fn calibrated(page: &mut Page, level: u8) {
    page.give_input(Input::Calibrated {
        level,
        brand: "Test CPU".to_owned(),
        cores: 8,
    });
    page.still();
}

/// The settings the client last asked to save, if it asked since the last call.
fn saved(page: &mut Page) -> Option<Settings> {
    std::iter::from_fn(|| page.next_request())
        .filter_map(|request| match request {
            Request::SaveSettings(settings) => Some(settings),
            _ => None,
        })
        .last()
}

#[test]
fn a_fresh_install_shows_the_calibrated_level_once_calibration_arrives() {
    let mut page = start_screen(6_000_000);
    page.find("text \"30M\"");
    calibrated(&mut page, 15);
    page.find("text \"6M\"");
    let settings = saved(&mut page).expect("the calibration is saved");
    assert_eq!(
        (
            settings.effort,
            settings.calibrated_effort,
            settings.calibrated_brand.as_deref(),
            settings.calibrated_cores
        ),
        (None, Some(15), Some("Test CPU"), Some(8))
    );
    // A game started at the calibrated level searches 15 x 400k steps a decision: a start
    // with any other work would not match the recorded request and fail the page.
    page.press("toggle \"Fair deal\"");
    page.press("button \"Start\"");
    page.still();
    assert!(
        page.try_find("button \"Start\"").is_err(),
        "the game started"
    );
}

#[test]
fn the_players_own_level_is_saved_kept_after_a_restart_and_not_overwritten() {
    let mut page = start_screen(20_000_000);
    calibrated(&mut page, 15);
    let _ = saved(&mut page);
    // A press in the slider's middle sets its level to 50, which is 20M.
    page.press(SLIDER);
    page.still();
    page.find("text \"20M\"");
    let settings = saved(&mut page).expect("the player's level is saved");
    assert_eq!(
        (settings.effort, settings.calibrated_effort),
        (Some(50), Some(15))
    );
    calibrated(&mut page, 30);
    page.find("text \"20M\"");
    let after = saved(&mut page).expect("the new calibration is saved");
    assert_eq!(
        (after.effort, after.calibrated_effort),
        (Some(50), Some(30))
    );

    // The next launch reads the saved settings: the player's level is shown.
    let mut restarted = start_screen(20_000_000);
    restarted.give_input(Input::Settings(after));
    restarted.still();
    restarted.find("text \"20M\"");
    calibrated(&mut restarted, 15);
    restarted.find("text \"20M\"");
    restarted.press("toggle \"Fair deal\"");
    restarted.press("button \"Start\"");
    restarted.still();
    assert!(
        restarted.try_find("button \"Start\"").is_err(),
        "the game started at the player's 20M"
    );
}

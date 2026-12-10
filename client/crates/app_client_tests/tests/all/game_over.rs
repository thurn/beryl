//! The game over screen: the web interface's `GameOver` (`ui/src/screens/GameOver.tsx`) drawn
//! flat over a finished game.

use app_client::driver::{Duration, Page, Recording};
use kit_base::data::effect::Vfx;
use kit_ui::input::{Size, Tier};
use vellum_card_records::{TokenMakers, fixture_message};
use vellum_protocol::ipc::FixtureMessage;
use vellum_protocol::protocol::{Culprit, LossReason, OutcomeView, Side, Stall, Status, ZoneName};
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder};

const WINDOW: Size = Size {
    width: 1600.0,
    height: 900.0,
};

/// A page showing a game that ended with `outcome`, whose table holds one card, "Jace".
fn over(outcome: OutcomeView) -> Page {
    over_in(outcome, Tier::Baseline)
}

/// The same, drawn in `tier`.
fn over_in(outcome: OutcomeView, tier: Tier) -> Page {
    let mut builder = ViewBuilder::new();
    builder.card(ZoneName::Battlefield, Side::YOU, "Jace, the Mind Sculptor");
    builder.script(ScriptBuilder::reset().build());
    let mut update = builder.update();
    update.view.status = Status::Over { outcome };
    let mut messages = vec![FixtureMessage::game_update(&update)];
    messages.insert(0, fixture_message(&messages, TokenMakers::NONE));
    let mut page = Page::new(
        crate::test_data::data(),
        Recording(messages).into(),
        Side::YOU,
        WINDOW,
    )
    .expect("the view can be read")
    .with_tier(tier);
    page.still();
    page
}

fn win(winner: Side, reason: LossReason, by: Option<Culprit>) -> OutcomeView {
    OutcomeView::Win { winner, reason, by }
}

fn texts(page: &mut Page) -> String {
    page.tree()
}

#[test]
fn the_title_is_the_webs_for_each_outcome() {
    for (outcome, title, why) in [
        (win(Side::YOU, LossReason::Life, None), "Victory", None),
        (win(Side::OPPONENT, LossReason::Life, None), "Defeat", None),
        (
            win(Side::OPPONENT, LossReason::Library, None),
            "Defeat",
            Some("Library"),
        ),
        (
            win(Side::YOU, LossReason::Concede, None),
            "Victory",
            Some("Conceded"),
        ),
        (OutcomeView::Draw, "Draw", None),
        (
            OutcomeView::Stalled {
                reason: Stall::Turns,
            },
            "Stalled",
            Some("too many turns"),
        ),
    ] {
        let mut page = over(outcome);
        let tree = texts(&mut page);
        assert!(tree.contains(&format!("\"{title}\"")), "{title}:\n{tree}");
        if let Some(why) = why {
            assert!(tree.contains(&format!("\"{why}\"")), "{why}:\n{tree}");
        }
    }
}

#[test]
fn the_button_opens_the_start_screen() {
    let mut page = over(win(Side::YOU, LossReason::Life, None));
    assert!(page.try_find("region \"game over\"").is_ok());
    page.press("button \"New Game\"");
    assert!(page.try_find("region \"game over\"").is_err());
    assert!(page.try_find("region \"start\"").is_ok(), "{}", page.tree());
}

#[test]
fn the_card_that_ended_the_game_is_shown_as_a_face() {
    let culprit = Culprit {
        name: "Jace, the Mind Sculptor".to_owned(),
        ability: None,
        text: None,
    };
    let mut page = over(win(Side::YOU, LossReason::Effect, Some(culprit)));
    let tree = page.tree();
    assert!(
        tree.contains("region \"Jace, the Mind Sculptor\""),
        "{tree}"
    );
    // Damage ends a game with no reason line, so a card there is not shown.
    let mut page = over(win(Side::YOU, LossReason::Life, None));
    assert!(!page.tree().contains("region \"Jace"));
}

#[test]
fn view_battlefield_puts_the_result_aside_and_back_brings_it_back() {
    let mut page = over(win(Side::OPPONENT, LossReason::Life, None));
    page.press("button \"View Battlefield\"");
    page.still();
    assert!(
        page.try_find("region \"game over\"").is_err(),
        "{}",
        page.tree()
    );
    assert!(
        page.frame().backdrop.is_none(),
        "the table is no longer blurred"
    );
    page.press("button \"Back to Defeat\"");
    page.still();
    assert!(
        page.try_find("region \"game over\"").is_ok(),
        "{}",
        page.tree()
    );
    assert!(page.frame().backdrop.is_some());
}

#[test]
fn the_result_blurs_and_darkens_what_is_drawn_under_it() {
    let mut page = over(win(Side::OPPONENT, LossReason::Life, None));
    let frame = page.frame();
    let backdrop = frame.backdrop.expect("the end screen filters the table");
    // The web's `.table-dimmed`: `blur(2.5px) brightness(0.68) saturate(0.85)`, at scale 1.
    assert!((backdrop.blur - 2.5).abs() < 1e-6, "{backdrop:?}");
    assert!((backdrop.color[0][0] - 0.68 * (0.213 + 0.787 * 0.85)).abs() < 1e-4);
    // The table and the flat layer's furniture lie under the filter, and the result over it.
    assert!(
        backdrop.at > frame.layer,
        "{backdrop:?} with the layer at {}",
        frame.layer
    );
    assert!((backdrop.at as usize) < frame.draws.len());
}

/// The kinds of the result banner's procedural effects in `page`'s present frame.
fn vfx_kinds(page: &mut Page) -> Vec<u16> {
    let frame = page.frame();
    frame
        .draws
        .iter()
        .filter(|draw| draw.is_vfx() && draw.uv[0] == Vfx::ResultBanner as u16)
        .map(|draw| draw.uv[0])
        .collect()
}

#[test]
fn the_result_banner_plays_for_two_seconds_in_the_winners_color() {
    // Arena's end-of-game display, `UrGalw_f35w` at 51:13.0 (victory) and 38:07.0 (defeat).
    for (winner, tint) in [
        (Side::YOU, [255, 196, 92, 255]),
        (Side::OPPONENT, [186, 92, 255, 255]),
    ] {
        let mut page = over_in(win(winner, LossReason::Life, None), Tier::Enhanced);
        let banner: Vec<_> = page
            .frame()
            .draws
            .iter()
            .filter(|draw| draw.is_vfx() && draw.uv[0] == Vfx::ResultBanner as u16)
            .map(|draw| draw.tint)
            .collect();
        assert_eq!(banner, [tint], "one banner for {winner:?}");
        page.step(Duration(1_000_000_000));
        assert_eq!(vfx_kinds(&mut page), [Vfx::ResultBanner as u16]);
        page.step(Duration(1_100_000_000));
        assert!(vfx_kinds(&mut page).is_empty(), "the banner ends");
    }
}

#[test]
fn only_a_win_or_a_loss_has_a_banner_and_putting_the_result_aside_hides_it() {
    for outcome in [
        OutcomeView::Draw,
        OutcomeView::Stalled {
            reason: Stall::Turns,
        },
    ] {
        let mut page = over_in(outcome, Tier::Enhanced);
        assert!(vfx_kinds(&mut page).is_empty());
    }
    let mut page = over_in(win(Side::YOU, LossReason::Life, None), Tier::Enhanced);
    page.press("button \"View Battlefield\"");
    assert!(vfx_kinds(&mut page).is_empty());
}

#[test]
fn the_baseline_tier_draws_the_banner_without_a_procedural_effect() {
    let mut page = over_in(win(Side::YOU, LossReason::Life, None), Tier::Baseline);
    assert!(vfx_kinds(&mut page).is_empty());
}

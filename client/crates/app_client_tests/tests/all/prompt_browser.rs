//! A browser toggle must keep the session's pick and suppress answers while it is hidden.

use app_client::driver::{Page, Recording};
use game_probe::story::{Body, Story};
use kit_base::data::profiles::SizeClass;
use kit_frame::frame::StateBits;
use kit_ui::input::{KeyCode, Size, Tier, Window};
use vellum_protocol::protocol::Side;

#[test]
fn battlefield_view_keeps_the_pick_and_blocks_prompt_answers() {
    let story = Story::parse(include_str!(
        "../../../game_hud/stories/prompts/view-battlefield.story"
    ))
    .expect("the library search story");
    let Body::Table(table) = story.body else {
        panic!("expected a table story");
    };

    for (layout, width, height) in [
        (SizeClass::Regular, 1600.0, 900.0),
        (SizeClass::Compact, 393.0, 759.0),
    ] {
        for tier in [Tier::Baseline, Tier::Enhanced] {
            // This story has no recorded answers. Any leaked click or submit fails the replay.
            let mut page = Page::in_window(
                crate::test_data::data(),
                Recording(table.messages()).into(),
                Side::You,
                Window {
                    size: Size { width, height },
                    size_class: Some(layout),
                    ..Window::default()
                },
            )
            .expect("the story opens")
            .with_tier(tier);
            page.story_actions(&table.actions)
                .expect("put the browser aside");
            assert!(page.try_find("button \"Submit 1\"").is_err());
            page.press("card \"Snapcaster Mage\"");
            page.key(KeyCode::Space);

            page.press("button \"View Browser\"");
            page.still();
            assert!(page.find("button \"Submit 1\"").interactive);
            assert!(
                page.find("card \"Island\" #1")
                    .state
                    .has(StateBits::SELECTED)
            );
        }
    }
}

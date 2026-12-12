//! Gallery playback and the return to Developer Tools.

use super::{
    FixtureMessage, Insets, OPEN, Page, Recording, Request, Side, Size, TreeOptions, agent,
    no_game, open_tools,
};
use app_client::driver::Duration;
use kit_base::data::Data;
use kit_ui::input::Window;
use std::sync::Arc;

fn gallery(data: Arc<Data>, size: Size) -> Page {
    Page::in_window(
        data,
        Recording(vec![FixtureMessage::Event {
            event: OPEN.to_owned(),
            payload: "gallery".into(),
        }])
        .into(),
        Side::YOU,
        Window {
            size,
            ..Window::default()
        },
    )
    .unwrap()
}

// The generic checks cannot assert the empty-state text or that Back actually works.
#[test]
fn empty_gallery_shows_the_message_and_back_works() {
    for size in [
        Size {
            width: 1440.0,
            height: 900.0,
        },
        Size {
            width: 393.0,
            height: 759.0,
        },
    ] {
        let mut page = gallery(crate::test_data::data(), size).with_stories(Arc::from([]));
        if size.width < 500.0 {
            page = page.with_safe_area(Insets {
                top: 44.0,
                bottom: 34.0,
                ..Insets::default()
            });
        }
        page.still();
        page.find("text \"No stories available\"");
        page.check();
        page.press("button \"Back\"");
        page.still();
        page.find("button \"Gallery\"");
    }
}

#[test]
fn both_compact_profiles_keep_the_gallery_list_and_preview_inside_the_card() {
    use app_client::stories::Source;
    let size = Size {
        width: 759.0,
        height: 393.0,
    };
    let data = crate::test_data::data();
    for name in ["phone", game_table::profiles::landscape::SOURCE.0] {
        let mut profile = (*data).clone();
        profile.profiles = data.profiles.selecting(name).unwrap();
        let mut page = gallery(Arc::new(profile), size).with_stories(
            [Source::new("story/kit_ui/example", "story element 200x200 desktop\nbutton \"Sample\" #1 25,25 120x50 | widget=button\n")].into(),
        );
        page.still();
        page.find("field \"story search\"");
        assert!(page.try_find("region \"Story preview\"").is_err());
        page.press("button \"story/kit_ui/example\"");
        page.still();
        let preview = page.find("region \"Story preview\"").rect();
        let card = page.find("region \"gallery\"").rect();
        assert!(preview.width > 0.0 && preview.height > 0.0);
        assert!(preview.x >= card.x && preview.x + preview.width <= card.x + card.width);
        assert!(preview.y >= card.y && preview.y + preview.height <= card.y + card.height);
    }
}

#[test]
fn the_gallery_plays_stories_in_their_authored_window() {
    use app_client::stories::Source;

    let size = Size {
        width: 1440.0,
        height: 900.0,
    };
    let mut page = gallery(crate::test_data::data(), size).with_stories(
        [
            Source::new("story/kit_ui/example", "story element 200x200 desktop\nbutton \"Sample\" #1 25,25 120x50 | widget=button\n"),
            Source::new("story/kit_fx/sample", "story effect 393x759 phone\neffect glow 48,90 110x140\n"),
        ]
        .into(),
    );
    page.still();
    page.find("field \"story search\"");
    page.press("button \"story/kit_ui/example\"");
    page.still();
    page.find("region \"Story preview\"");
    let inset = page.frame().inset.as_ref().expect("the selected story");
    assert_eq!(
        inset.size,
        Size {
            width: 200.0,
            height: 200.0
        }
    );
    assert!(
        agent::tree(&inset.frame, &TreeOptions::default())
            .unwrap()
            .contains("button \"Sample\"")
    );
    page.find("text \"desktop · 200 × 200\"");

    page.press("button \"Back\"");
    page.still();
    page.press("button \"story/kit_fx/sample\"");
    let start = page.frame().inset.as_ref().unwrap().frame.draws.clone();
    page.step(Duration(180_000_000));
    let later = &page.frame().inset.as_ref().unwrap().frame.draws;
    assert_ne!(&start, later);
    page.find("text \"phone · 393 × 759\"");
    page.find("button \"Replay\"");

    page.press("button \"Back\"");
    page.still();
    assert!(page.try_find("region \"Story preview\"").is_err());
    assert!(
        page.frame()
            .inset
            .as_ref()
            .is_none_or(|inset| inset.viewport.width <= 0.0)
    );
}

#[test]
fn opening_the_gallery_from_start_turns_off_music() {
    let mut page = no_game("random");
    assert!(
        std::iter::from_fn(|| page.next_request())
            .any(|r| r == Request::Music(Some(app_screens::screens::Music::Menu)))
    );

    open_tools(&mut page);
    page.chord("G");
    page.still();

    page.find("region \"gallery\"");
    assert!(std::iter::from_fn(|| page.next_request()).any(|r| r == Request::Music(None)));
}

/// Runs `body` on a thread with the 1 MB stack an iPhone gives its main thread, where the iOS
/// host builds the client and draws every frame. The desktop's 8 MB main thread and the
/// simulator's hide a client that overflows it.
fn on_one_megabyte_stack(body: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(body)
        .unwrap()
        .join()
        .expect("the client fits an iPhone main thread's stack");
}

/// On an iPhone the app crashed as it started: listing the stories made the hidden gallery build
/// its first story, and with the client built on the same stack that overflowed it. The story
/// waits for selection, and both fit in 1 MB.
#[test]
fn the_gallery_builds_its_story_only_when_shown_within_a_small_stack() {
    on_one_megabyte_stack(|| {
        let size = Size {
            width: 393.0,
            height: 852.0,
        };
        let mut start = Page::in_window(
            crate::test_data::data(),
            Recording(Vec::new()).into(),
            Side::YOU,
            Window {
                size,
                ..Window::default()
            },
        )
        .unwrap()
        .with_stories(app_client::stories::embedded());
        start.still();
        assert!(start.frame().inset.is_none());

        let mut page =
            gallery(crate::test_data::data(), size).with_stories(app_client::stories::embedded());
        page.still();
        page.type_text("field \"story search\"", "zones-and-card-states");
        page.still();
        page.press("button \"story/game_table/zones-and-card-states\"");
        page.still();
        page.find("region \"Story preview\"");
        assert!(page.frame().inset.is_some());
    });
}

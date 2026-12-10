//! The prompt shapes, played from their recordings: what the flat layer shows for each, the
//! marks the client begins and ends itself while the player answers, and the clicks it sends.

use std::sync::Arc;

use vellum_inspect::pages::{self, Recorded};
use vellum_protocol::ipc::FixtureMessage;
use vellum_protocol::protocol::{Side, Status};

use app_client::driver::{Duration, Moment, Page, Recording};
use game_play::light::{MarkSpan, Span};
use kit_base::data::profiles::SizeClass;
use kit_ui::input::Size;
use vellum_protocol::script::{Mark, Subject};

/// Long enough for the marks a prompt begins to have come up, or those it ends to have gone.
const SETTLE_MS: u64 = 500;

/// The recording `name` from the viewer's seat, as `hold` leaves it.
fn at(name: &str, view: usize, after: u64) -> Page {
    let mut page = Page::fixture(name, Side::YOU, SizeClass::Regular);
    hold(&mut page, view, after);
    page
}

/// `page` `after` milliseconds past `prompt:<view>`, with the recorded answer to that prompt
/// held back, so that the test answers it.
fn hold(page: &mut Page, view: usize, after: u64) {
    page.set_reply_delay(view, Duration::from_millis(60_000));
    let moment = format!("prompt:{view}");
    page.seek(&moment.parse::<Moment>().unwrap()).unwrap();
    page.step(Duration::from_millis(after));
}

/// The slots of the cards that wear `mark` and are not going.
fn marked(page: &Page, mark: Mark) -> Vec<u16> {
    let mut slots: Vec<u16> = (page.lit().open().iter())
        .filter(|open| open.ends.is_none())
        .filter_map(|open| match open.span {
            Span::Mark(MarkSpan {
                mark: worn,
                on: Subject::Object { slot },
            }) if worn == mark => Some(slot.0),
            _ => None,
        })
        .collect();
    slots.sort_unstable();
    slots
}

#[test]
fn payments_show_remaining_cost_when_it_adds_to_the_instruction() {
    // The title of a mana payment names the whole cost, so nothing more is said before a pick.
    at("pay-default", 2, SETTLE_MS).find("text \"Pay {1}{W}.\"");
    // A waterbend cost keeps its amount beside the title, as mana symbols.
    at("shape-pay", 10, SETTLE_MS).find("text \"Tap permanents to Waterbend ({3})\"");
    // Crew also names its required power before the first pick.
    at("shape-pay", 8, SETTLE_MS)
        .find("text \"Tap any number of other creatures you control with total power 5 or more.\"");
}

#[test]
fn hovering_auto_pay_marks_what_it_would_tap_and_moving_off_takes_the_marks_back() {
    let mut page = at("pay-default", 2, SETTLE_MS);
    // Before the pointer is on Auto Pay, what it would tap is outlined as anything else that
    // may be picked.
    assert_eq!(marked(&page, Mark::Eligible), [2, 3, 4]);
    assert_eq!(marked(&page, Mark::Suggested), [] as [u16; 0]);
    page.hover("button \"Auto Pay\"");
    page.step(Duration::from_millis(SETTLE_MS));
    assert_eq!(marked(&page, Mark::Suggested), [2, 4]);
    assert_eq!(marked(&page, Mark::Eligible), [] as [u16; 0]);
    page.move_to(glam::Vec2::new(800.0, 450.0));
    page.step(Duration::from_millis(SETTLE_MS));
    assert_eq!(marked(&page, Mark::Eligible), [2, 3, 4]);
    assert_eq!(marked(&page, Mark::Suggested), [] as [u16; 0]);
    assert!(
        page.lit().open().iter().all(|open| open.ends.is_none()),
        "the marks taken back are gone: {:?}",
        page.lit().open()
    );
}

/// `shape-pay` at its waterbend payment (`prompt:10`), with only that payment's clicks among
/// the recorded answers: the test makes those clicks, and none of the earlier prompts'.
fn waterbend() -> Page {
    const VIEW: usize = 10;
    let Recording(messages) = pages::recording("shape-pay", Side::YOU).unwrap();
    let views = Recording(messages.clone()).views().unwrap();
    let Status::Deciding { decision } = &views[VIEW - 1].view.status else {
        panic!("view {VIEW} asks for a decision");
    };
    let decision = serde_json::to_value(decision.id).unwrap();
    let messages = messages
        .into_iter()
        .filter(|message| match message {
            FixtureMessage::Response {
                command,
                request: Some(request),
                ..
            } if command == "click" => request["decision"] == decision,
            _ => true,
        })
        .collect();
    let mut page = Page::new(
        crate::test_data::data(),
        Arc::new(Recording(messages)),
        Side::YOU,
        Size {
            width: 1600.0,
            height: 900.0,
        },
    )
    .unwrap();
    hold(&mut page, VIEW, SETTLE_MS);
    page
}

#[test]
fn clicking_an_eligible_permanent_picks_it_to_pay() {
    let mut page = waterbend();
    assert!(marked(&page, Mark::Eligible).contains(&11));
    // The recording answers only the click it holds, on Trinket Mage: any other click fails
    // the test.
    page.press("card \"Trinket Mage\" #11");
    page.step(Duration::from_millis(SETTLE_MS));
    assert_eq!(marked(&page, Mark::Paying), [11]);
    assert!(!marked(&page, Mark::Eligible).contains(&11));
    page.find("text \"Tap permanents to Waterbend ({2})\"");
}

#[test]
fn a_payment_answered_ends_its_marks() {
    // Auto Pay answers the mana payment, and the next prompt marks none of its lands.
    let page = at("pay-default", 3, SETTLE_MS);
    assert!(
        (page.lit().open().iter()).all(|open| !matches!(open.span, Span::Mark(_))),
        "{:?}",
        page.lit().open()
    );
}

/// The interface checks cover the chooser's controls and positions. Inspect the faces it
/// actually draws to catch a regression that puts the alternative-cost text on both copies.
#[test]
fn alternate_cast_choices_draw_distinct_rules_and_keep_the_stack_in_view() {
    use kit_frame::frame::{Material, Role};
    use kit_scene::hit::{bounds, intersection};

    for (fixture, name) in [
        ("ways-daze", "Daze"),
        ("ways-force-of-will", "Force of Will"),
    ] {
        for layout in [SizeClass::Regular, SizeClass::Compact] {
            let mut page = Page::fixture(fixture, Side::YOU, layout);
            page.seek(&"end".parse().unwrap()).unwrap();
            page.still();

            let faces = page.faces().clone();
            let frame = page.frame();
            let rules: Vec<_> = frame.draws[frame.layer as usize..]
                .iter()
                .filter(|draw| draw.material == Material::Card as u8)
                .filter_map(|draw| faces.faces().get(usize::from(draw.layer)))
                .filter(|face| {
                    face.names
                        .first()
                        .is_some_and(|face_name| face_name == name)
                })
                .filter_map(|face| face.text.rules.as_deref())
                .collect();
            let [ordinary, alternative] = rules.as_slice() else {
                panic!("{fixture} must draw two choices, got {rules:?}");
            };
            assert!(ordinary.starts_with("Counter target spell"));
            assert!(alternative.starts_with("You may "));
            assert!(alternative.ends_with(*ordinary));

            let spell = page.find("card \"Brainstorm\"");
            assert!(!spell.interactive);
            let frame = page.frame();
            for face in frame.resolved.iter().filter(|element| {
                element.role == Role::Region && frame.name(element.name) == "face"
            }) {
                let face = bounds(face);
                assert!(
                    intersection(face, spell.rect).is_none(),
                    "{fixture} {layout:?}"
                );
            }
            page.press("button \"View Battlefield\"");
            page.still();
            assert!(page.find("card \"Brainstorm\"").interactive);
            assert!(page.try_find("button \"Cancel\"").is_err());
            page.press("button \"View Browser\"");
            page.still();
            assert!(page.find("button \"Cancel\"").interactive);
        }
    }
}

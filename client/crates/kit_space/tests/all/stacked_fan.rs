//! A fan that scrolls sideways, as Arena's search browser holds up cards: the cards
//! scrolled past an end stack at that end instead of being cut off by the viewport's edge, and
//! every card a press may reach shows a press square.

use kit_base::geometry::Rect;
use kit_space::arrange::screen::{FanShape, ScreenFit, ScreenView};

/// The desktop tray's space and card sizes, in stage pixels of a stage 900 tall.
fn browser(count: usize) -> (ScreenView, Rect, f32) {
    let fit = ScreenFit {
        aspect: 1.4,
        most: 200.0,
        least: 104.0,
        gap: 14.0,
        press: 44.0,
    };
    let region = Rect {
        x: 332.0,
        y: 152.0,
        width: 936.0,
        height: 420.0,
    };
    let shape = FanShape {
        step: 0.42,
        drop: 0.08,
        turn: 8.0,
        peek: 0.08,
        stacked: 3,
    };
    let view = fit.scrolling_fan(count, region, shape).view(1.0);
    (view, region, fit.press)
}

/// At the start, middle and end of the scroll, every card lies inside the viewport, full size
/// and uncut, and each card a press reaches shows a press square beside the card over it.
#[test]
fn a_long_search_stacks_its_ends_inside_the_viewport() {
    for count in [17, 40] {
        let (mut view, region, press) = browser(count);
        assert!(view.limit() > 0.0, "{count} cards scroll");
        assert_eq!(view.cut(), None, "the fan cuts no card off");
        for offset in [0.0, view.limit() / 2.0, view.limit()] {
            view.scroll_to(offset);
            let shown: Vec<_> = (0..count).map(|i| view.shown(i).expect("shown")).collect();
            for (index, item) in shown.iter().enumerate() {
                let right = item.rect.x + item.rect.width;
                assert!(
                    item.rect.x >= region.x && right <= region.x + region.width,
                    "{count} cards at {offset}: card {index} spans {}..{right}, outside the view",
                    item.rect.x
                );
                // A card lies under the next unless that one is tucked under the right stack's top.
                if index + 1 < count && !view.tucked(index) && !view.tucked(index + 1) {
                    let showing = shown[index + 1].rect.x - item.rect.x;
                    assert!(
                        showing >= press - 0.01,
                        "{count} cards at {offset}: card {index} shows {showing} but is pressed"
                    );
                }
            }
        }
        view.scroll_to(0.0);
        assert!(
            !view.tucked(0) && view.tucked(count - 1),
            "the right end stacks"
        );
        view.scroll_to(view.limit());
        assert!(
            view.tucked(0) && !view.tucked(count - 1),
            "the left end stacks"
        );
    }
}

/// A search with few cards fits without scrolling: one centred fan with no stack.
#[test]
fn a_short_search_is_one_fan() {
    let (view, region, _) = browser(3);
    assert!(view.limit() <= 0.0, "a short search does not scroll");
    let first = view.shown(0).expect("shown");
    let last = view.shown(2).expect("shown");
    let middle = (first.rect.x + last.rect.x + last.rect.width) / 2.0;
    assert!(
        (middle - (region.x + region.width / 2.0)).abs() < 1.0,
        "centred"
    );
    assert!(!(0..3).any(|index| view.tucked(index)));
}

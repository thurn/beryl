//! The slider under a tray fan that scrolls, as Arena draws one under its search browser when
//! the library holds more cards than the fan shows (`0VsYGs88NXA 26:50`, `46:20`,
//! `3yHFc9e6JEM 14:59`): a thin line centred under the fan, and on it a pill with two arrows
//! pointing apart, which stands as far along the line as the fan is scrolled. Dragging the pill,
//! or pressing the line, scrolls the fan (`Client::set_slider`), and scrolling the fan any other
//! way moves the pill.

use game_table::table::TrayScroll;
use glam::Vec2;
use kit_base::geometry::Rect;
use kit_base::pose::Curve;
use kit_base::tokens::{color, shadow};
use kit_frame::frame::Role;
use kit_ui::element::{Anchor, Border, Element, Position, Shown, Timing, row};
use kit_ui::widgets::icons::{SCROLL_ARROWS, atlas_size};

use vellum_protocol::protocol::Side;

use super::bar::stops_top;
use crate::hud::HudIn;

/// What the slider under tray grid `grid` sends when it is pressed or dragged: the grid, how far
/// it may scroll, and the width of the pill, which the share of the line under the pointer is
/// measured without.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollTray {
    pub grid: usize,
    pub limit: f32,
    pub thumb: f32,
}

impl ScrollTray {
    /// The offset to scroll the grid to when the pointer is at `x` on a slider whose box is
    /// `rect`: the pill's middle follows the pointer, and stops at either end of the line.
    #[must_use]
    pub fn offset_at(self, x: f32, rect: Rect) -> f32 {
        let room = (rect.width - self.thumb).max(1.0);
        let share = ((x - rect.x - self.thumb / 2.0) / room).clamp(0.0, 1.0);
        share * self.limit
    }
}

/// The slider under `scroll`, placed on the window, or None where the fan's region is too
/// narrow to hold a line longer than the pill, or on a layout that draws none.
#[must_use]
pub fn slider(hud: &HudIn<'_>, scroll: TrayScroll) -> Option<Element> {
    let tuning = hud.profile.tray().tuning.slider?;
    let height = hud.window.size.height;
    let region = scroll.region;
    let thumb = tuning.thumb * height;
    let track = tuning.track * region.width;
    if track <= thumb.x {
        return None;
    }
    let line = (tuning.line * height).max(1.0);
    let share = if scroll.limit > 0.0 {
        (scroll.offset / scroll.limit).clamp(0.0, 1.0)
    } else {
        0.0
    };
    // The pill stands under the cards, but never down over the player's own phase stops, which a
    // fan on a short window reaches.
    let top = (scroll.bottom + tuning.below * height).min(stops_top(Side::YOU, hud) - thumb.y);
    let middle = Vec2::new(region.x + region.width / 2.0, top + thumb.y / 2.0);
    let mut pill = row()
        .name("thumb")
        .position(Position::Absolute)
        .inset([Some(0.0), None, None, Some((track - thumb.x) * share)])
        .width(thumb.x)
        .height(thumb.y)
        .background(color::ICON_BUTTON)
        .radius(thumb.y / 2.0);
    // The pill has an icon button's face and rim (`widgets::icon_button`).
    pill.style.border = Some(Border::uniform([0; 4], 0.0));
    pill.style.box_shadow = shadow::ICON_BUTTON.to_vec();
    pill.shows = Some(Shown::Icon(SCROLL_ARROWS, atlas_size(SCROLL_ARROWS)));
    // The pill keeps up with the pointer and the fan at once, never sliding after them as the
    // screen's controls slide to a new place.
    pill.style.layout_slide = Some(Timing::new(0.0, 0.0, Curve::LINEAR));
    let mut element = Element::new(Role::Slider)
        .name("fan slider")
        .width(track)
        .height(thumb.y)
        .on_press(ScrollTray {
            grid: scroll.grid,
            limit: scroll.limit,
            thumb: thumb.x,
        })
        .child(
            row()
                .name("track")
                .position(Position::Absolute)
                .inset([Some((thumb.y - line) / 2.0), None, None, Some(0.0)])
                .width(track)
                .height(line)
                .background(color::SLIDER_TRACK)
                .radius(line / 2.0)
                .passes(true),
        )
        .child(pill);
    element.anchor = Some(Anchor::Point(middle, Vec2::splat(0.5)));
    Some(element)
}

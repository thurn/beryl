//! The pill opens the Revealed Cards viewer and its cross dismisses the pile.
//! The client prepares it once and shows it while a face is visible, as the web's
//! `RevealedCards` (`ui/src/stage/Revealed.tsx`) does.

use super::Message;
use crate::inspect::Viewed;
use glam::Vec2;
use vellum_protocol::protocol::ObjectId;

use game_table::profiles::Profile;
use kit_base::data::{presentation::Revealed, profiles::SlotName};
use kit_base::geometry::Rect;
use kit_base::tokens::{color, size, space, type_style};
use kit_frame::frame::Role;
use kit_ui::element::{Align, Element, Shown, row};
use kit_ui::input::FaceId;
use kit_ui::widgets::{button, icons};

use game_table::words::Words;
use vellum_messages::Msg;

/// What the pile and its viewer are called: Arena's words, as the web's `REVEALED`.
pub const REVEALED: &str = "Revealed Cards";

/// A face in the Revealed Cards pile, the first revealed first, as the viewer of the pile lists
/// it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RevealedFace {
    /// The slot of the card it is the face of.
    pub slot: ObjectId,
    /// The card's name.
    pub name: String,
    /// Its face, once the match's card records have arrived.
    pub face: Option<FaceId>,
}

/// The pill and its cross: a small secondary button that opens the pile's viewer, and an icon
/// that dismisses the pile.
#[must_use]
pub fn revealed(words: &Words) -> Element {
    let mut pill = button(&words.format(&Msg::hud_viewer_revealed()))
        .on_press(Message::Open(Viewed::Revealed))
        .height(size::PILL_HEIGHT)
        .min_width(0.0)
        .style(type_style::PILL);
    pill.style.padding = [0.0, size::PILL_PADDING, 0.0, size::PILL_PADDING];
    let mut cross = Element::new(Role::Button)
        .name("Dismiss")
        .on_press(Message::DismissRevealed)
        .width(size::PILL_CROSS)
        .height(size::PILL_CROSS)
        .background(color::ICON_BUTTON)
        .radius(size::PILL_CROSS / 2.0);
    cross.shows = Some(Shown::Icon(icons::CLOSE, cross_icon()));
    row()
        .name(REVEALED)
        .gap(size::PILL_GAP)
        .align_items(Align::Center)
        .child(pill)
        .child(cross)
}

/// The pile's button on the phone, which shows no pill (docs/ui-conventions.md, "The phone"):
/// a clear button as large as a finger over the opponent's strip beside their graveyard, where
/// the pile's faces lie at a pile's size, which opens the pile's viewer as a press on a pile
/// does (`.phone-pile-button` in `ui/src/mobile/phone.css`).
#[must_use]
pub fn pile_button(area: Rect) -> Element {
    Element::new(Role::Button)
        .name(REVEALED)
        .on_press(Message::Open(Viewed::Revealed))
        .width(area.width)
        .height(area.height)
        .background([0; 4])
        .border(([0; 4], 0.0))
}

/// The pill sits above the first face and below the log toggle and FPS monitor.
#[must_use]
pub fn pill_corner(profile: Profile, tuning: Revealed, monitor: Option<Rect>) -> Vec2 {
    let (window, card) = (profile.window().size, profile.card());
    // The first face's centre, from normalized device coordinates, and its half size.
    let centre = Vec2::new(
        f32::midpoint(tuning.at[0], 1.0) * window.width,
        (1.0 - tuning.at[1]) / 2.0 * window.height,
    );
    let height = tuning.height * window.height;
    let half = Vec2::new(height * card.width / card.height, height) / 2.0;
    let corner = centre - half + Vec2::new(tuning.pill_x, tuning.pill_y);
    let log_bottom = profile
        .slot(SlotName::LogToggle)
        .map_or(0.0, |slot| slot.rect.y + size::ICON_BUTTON + space::S);
    let monitor_bottom = monitor.map_or(0.0, |rect| rect.y + rect.height + space::S);
    Vec2::new(corner.x, corner.y.max(log_bottom).max(monitor_bottom))
}

/// The side of the cross's glyph, in whole points: the size the icon atlas holds the cross at,
/// an icon button's.
fn cross_icon() -> u16 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few points"
    )]
    let side = size::ICON as u16;
    side
}

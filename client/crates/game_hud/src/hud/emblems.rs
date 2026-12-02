//! Each player's emblems (CR 114), drawn small at the left edge of the table on that player's
//! side, and a dialog that shows them at full size with their text.
//!
//! In Arena an emblem appears as a small shield with its source's art at the left edge of the
//! table, just above its owner's lands, as the ability that made it resolves (`0VsYGs88NXA`
//! 57:07.2 for Kaito, Bane of Nightmares, `UrGalw_f35w` 29:50.5 for Gideon, Ally of Zendikar).
//! Beryl draws the emblem's own face there instead of the shield, in its own card frame. A
//! player's emblems are one press target, so that the phone's 40-point target holds however
//! many there are.

use beryl_protocol::protocol::{PlayerView, Side};
use glam::Vec2;
use kit_base::tokens::{size, space};
use kit_frame::frame::Role;
use kit_ui::element::{Align, Anchor, Element, LayerDepth, Shown, holder, row};
use kit_ui::input::{FaceId, FaceSize};
use kit_ui::widgets::screen::backdrop;
use kit_ui::widgets::{icon_button, icons};

use super::HudIn;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Inspect(Side),
    Close,
}

const SIDES: [Side; 2] = [Side::You, Side::Opponent];

/// The view whose emblems are drawn: the one the table has finished playing, so that an emblem
/// appears once the ability that made it has resolved, and never from a view still to be
/// played.
const fn displayed<'a>(input: &HudIn<'a>) -> Option<&'a PlayerView> {
    input.played
}

/// The faces of `side`'s emblems, in the order they were made, leaving out any the card
/// records lack.
fn emblem_faces<'a>(input: &'a HudIn<'a>, side: Side) -> impl Iterator<Item = FaceId> + 'a {
    displayed(input)
        .into_iter()
        .flat_map(move |view| view.players.at(side).emblems.iter())
        .filter_map(|name| input.faces?.find(name))
}

/// The full-size faces the open dialog shows.
pub fn faces<'a>(
    input: &'a HudIn<'a>,
    inspected: Option<Side>,
) -> impl Iterator<Item = FaceId> + 'a {
    inspected
        .into_iter()
        .flat_map(move |side| emblem_faces(input, side))
}

/// One button for each player who has an emblem.
#[must_use]
pub fn furniture(input: &HudIn<'_>) -> Option<Element> {
    let view = displayed(input)?;
    if SIDES
        .iter()
        .all(|&side| view.players.at(side).emblems.is_empty())
    {
        return None;
    }
    Some(
        holder()
            .name("emblems")
            .children(SIDES.into_iter().filter_map(|side| group(input, side))),
    )
}

fn group(input: &HudIn<'_>, side: Side) -> Option<Element> {
    let area = input.profile.emblems(side)?;
    let card = input.profile.card();
    let height = area.height;
    let width = height * card.width / card.height;
    let faces: Vec<Element> = emblem_faces(input, side)
        .map(|face| {
            let mut element = Element::new(Role::Region)
                .width(width)
                .height(height)
                .passes(true);
            element.shows = Some(Shown::Face(face, FaceSize::Board));
            element
        })
        .collect();
    if faces.is_empty() {
        return None;
    }
    let mut group = row()
        .name(match side {
            Side::You => "Your emblems",
            Side::Opponent => "Opponent's emblems",
        })
        .min_height(height)
        .gap(space::S)
        .align_items(Align::Center)
        .on_press(Message::Inspect(side))
        .children(faces);
    group.role = Role::Button;
    group.anchor = Some(Anchor::Point(Vec2::new(area.x, area.y), Vec2::ZERO));
    Some(group)
}

/// A press opens the player's emblems at full size in a dialog over the table, with a close
/// button, as the companion's dialog shows its card.
#[must_use]
pub fn dialog(input: &HudIn<'_>, side: Option<Side>) -> Option<Element> {
    let side = side?;
    let window = input.window.size;
    let card = input.profile.card();
    let count = displayed(input)?.players.at(side).emblems.len().max(1);
    let available = window.width - 2.0 * space::M;
    #[expect(
        clippy::cast_precision_loss,
        reason = "a player has far fewer emblems than f32 counts exactly"
    )]
    let count = count as f32;
    let width = (size::VIEWER_MIN_WIDTH / 2.0)
        .min((available - space::S * (count - 1.0)) / count)
        .max(space::M);
    let faces: Vec<Element> = emblem_faces(input, side)
        .map(|face| {
            let mut element = Element::new(Role::Region)
                .width(width)
                .height(width * card.height / card.width)
                .passes(true);
            element.shows = Some(Shown::Face(face, FaceSize::Full));
            element
        })
        .collect();
    if faces.is_empty() {
        return None;
    }
    let mut panel = kit_ui::element::column()
        .name("Emblem information")
        .gap(space::S)
        .align_items(Align::Center)
        .child(row().gap(space::S).children(faces))
        .child(
            icon_button(icons::CLOSE, "close")
                .min_width(size::ICON_BUTTON)
                .on_press(Message::Close),
        );
    panel.layer_depth = LayerDepth::Foreground;
    panel.anchor = Some(Anchor::Point(
        Vec2::new(window.width, window.height) * 0.5,
        Vec2::splat(0.5),
    ));
    let mut overlay = holder()
        .name("Emblem inspector")
        .modal()
        .holds_focus()
        .child(backdrop(window).passes(false))
        .child(panel);
    overlay.anchor = Some(Anchor::Point(Vec2::ZERO, Vec2::ZERO));
    Some(overlay)
}

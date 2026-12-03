//! The badge of a player designation that carries rules of its own, such as the monarch
//! (CR 726): a plate in its holder's half of the table that names the designation when the
//! pointer, or a resting finger, is on it.
//!
//! Arena puts the monarch's badge at the left edge of the table, above the holder's avatar
//! (`5UHzpVvUkfI` 36:20, `gIhJjyoJ0_M` 38:20). When the monarch changes hands the badge
//! glides down or up the edge to the new holder's half in about 0.27 s, without fading
//! (`gIhJjyoJ0_M` 38:23.95 to 38:24.22). Beryl draws one badge for each designation, so the
//! layer keeps it as the same element while its holder changes and slides it from the slot
//! of the old holder's badge to the new holder's (`flat.json`'s `badge`).

use beryl_protocol::protocol::{PlayerDesignation, Side};
use glam::Vec2;
use kit_base::pose::Curve;
use kit_base::tokens::{color, size, space, type_style};
use kit_frame::frame::Role;
use kit_ui::element::{
    Align, Anchor, Element, Justify, LayerDepth, Position, Presence, Shown, Timing, TipPlacement,
    TipSide, column, holder, text,
};
use kit_ui::input::{FaceId, FaceSize};
use kit_ui::widgets::{hover_tip, tip_label};

use super::HudIn;

/// The designations that have a badge. Protection from everything is drawn on the life orb
/// instead (`avatar_glow::protection`). The initiative's place has not been studied in Arena.
const SHOWN: [PlayerDesignation; 1] = [PlayerDesignation::Monarch];

/// The player who holds `designation` in `badges` (`HudIn::badges`), if one does.
fn holder_of(badges: [u8; 2], designation: PlayerDesignation) -> Option<Side> {
    [Side::You, Side::Opponent]
        .into_iter()
        .find(|&side| badges[side as usize] & (1 << designation as u8) != 0)
}

/// Which badged designations each player holds, one bit for each, from the designations
/// `held_by` gives each player as the table shows them: the client hands these to the HUD
/// (`HudIn::badges`), and builds the screen again when they change. A badge moves as the
/// script step that moves its designation begins, which is while the ability that moves it
/// resolves, as Arena moves the monarch's (`gIhJjyoJ0_M` 38:23.95). Before the table has shown
/// a view no player holds any, and there is no badge.
#[must_use]
pub fn held<'a>(held_by: impl Fn(Side) -> Option<&'a [PlayerDesignation]>) -> [u8; 2] {
    [Side::You, Side::Opponent].map(|side| {
        (held_by(side).unwrap_or_default().iter())
            .filter(|designation| SHOWN.contains(designation))
            .fold(0, |bits, &designation| bits | (1 << designation as u8))
    })
}

/// The cards the badges' tips show at full size.
pub fn faces(input: &HudIn<'_>) -> impl Iterator<Item = FaceId> {
    let (faces, badges) = (input.faces, input.badges);
    (SHOWN.into_iter())
        .filter(move |&designation| holder_of(badges, designation).is_some())
        .filter_map(move |designation| faces?.find(designation.title()))
}

/// The badges of the designations held as the table shows them.
#[must_use]
pub fn furniture(input: &HudIn<'_>) -> Option<Element> {
    let badges: Vec<Element> = SHOWN
        .into_iter()
        .filter_map(|designation| badge(input, designation, holder_of(input.badges, designation)?))
        .flatten()
        .collect();
    if badges.is_empty() {
        return None;
    }
    // Each badge is placed in the window by layout rather than anchored, so that the layer
    // slides it when its holder changes (`Style::layout_slide`).
    let window = input.window.size;
    let mut stage = holder()
        .name("designations")
        .width(window.width)
        .height(window.height)
        .passes(true)
        .children(badges);
    stage.anchor = Some(Anchor::Point(Vec2::ZERO, Vec2::ZERO));
    Some(stage)
}

/// The badge of `designation`, which `side` holds, and the tip that shows its card.
fn badge(input: &HudIn<'_>, designation: PlayerDesignation, side: Side) -> Option<[Element; 2]> {
    let area = input.profile.designation(side)?;
    let tuning = input.data.flat.badge;
    let title = designation.title();
    let mut plate = Element::new(Role::Region)
        .name(title)
        .width(area.width)
        .height(area.height)
        .radius(size::TIP_RADIUS)
        .background(color::TIP)
        .border((color::METAL, size::MENU_BORDER))
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .enter(Presence {
            opacity: Some(0.0),
            scale: Some(tuning.appear_scale),
            ..Presence::new(Timing::new(tuning.appear_ms, 0.0, Curve::EASE_OUT))
        })
        .position(Position::Absolute)
        .inset([Some(area.y), None, None, Some(area.x)])
        .passes(false)
        .child(crate::art::crown::crown(area.height * tuning.crown));
    plate.layer_depth = LayerDepth::AboveCards;
    slides(
        &mut plate,
        Timing::new(tuning.glide_ms, 0.0, Curve::EASE_IN_OUT),
    );
    let tip = hover_tip(
        String::new(),
        title,
        input.data.flat.tooltip,
        TipPlacement {
            target: Role::Region,
            side: match side {
                Side::You => TipSide::Above,
                Side::Opponent => TipSide::Below,
            },
        },
    );
    let face = input.faces.and_then(|faces| faces.find(title));
    let mut preview = inspection(input, title, face).passes(true);
    preview.name = tip.name;
    preview.anchor = tip.anchor;
    Some([plate, preview])
}

/// Gives `element` and everything in it the same slide, since the layer slides each node that
/// layout moves on its own.
fn slides(element: &mut Element, timing: Timing) {
    element.style.layout_slide = Some(timing);
    for child in &mut element.children {
        slides(child, timing);
    }
}

/// The designation's card, as Arena opens "The Monarch" over its badge, under its title.
fn inspection(input: &HudIn<'_>, title: &str, face: Option<FaceId>) -> Element {
    let available = input.profile.window().size.width - 2.0 * space::M;
    let width = available.min(size::VIEWER_MIN_WIDTH / 2.0);
    let card = input.profile.card();
    let face = face.map(|face| {
        let mut element = Element::new(Role::Region)
            .width(width)
            .height(width * card.height / card.width)
            .passes(true);
        element.shows = Some(Shown::Face(face, FaceSize::Full));
        element
    });
    let mut panel = tip_label(String::new());
    panel.role = Role::Region;
    panel.text = None;
    panel.style.direction = kit_ui::element::Direction::Column;
    panel.layer_depth = LayerDepth::Foreground;
    panel.child(
        column()
            .gap(space::S)
            .child(text(title).style(type_style::TIP).color(color::TEXT))
            .children(face),
    )
}

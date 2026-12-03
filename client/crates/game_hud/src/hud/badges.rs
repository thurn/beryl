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
//!
//! An emblem (CR 114) gets a plate of the same kind after its owner's designation badges, one
//! for each emblem name, showing the emblem's card, with a count when the player has more than
//! one of that name. Its tip shows the card at full size, which prints the emblem's text. The
//! recordings never show an emblem anywhere on Arena's table: the abilities that make one
//! (`0VsYGs88NXA` 57:06.5, `UrGalw_f35w` 29:49.5, `SN9QFe2kM4Y` 1:06:00.5) resolve and leave
//! nothing beside the avatar or along the edge, so this is the designation badge reused, as
//! "Not seen in Arena" in `data/ui-conventions.json` lists. Emblems are read from the view at
//! rest after the last script to end (`HudIn::played`).

use beryl_protocol::protocol::{PlayerDesignation, PlayerView, Side};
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

/// How many emblems each player has in `played`, the view at rest after the last script to
/// end, so that the client builds the screen again when one is added.
#[must_use]
pub fn emblems_held(played: Option<&PlayerView>) -> [usize; 2] {
    [Side::You, Side::Opponent]
        .map(|side| played.map_or(0, |view| view.players.at(side).emblems.len()))
}

/// Each name among `side`'s emblems in `view`, in the order they first got one, with how many
/// of that name they have.
fn emblems(view: &PlayerView, side: Side) -> Vec<(&str, usize)> {
    let mut named: Vec<(&str, usize)> = Vec::new();
    for name in &view.players.at(side).emblems {
        match named.iter_mut().find(|(other, _)| other == name) {
            Some((_, count)) => *count += 1,
            None => named.push((name, 1)),
        }
    }
    named
}

/// The cards the badges' tips show at full size: the designations' and the emblems'.
pub fn faces(input: &HudIn<'_>) -> impl Iterator<Item = FaceId> {
    let (faces, badges) = (input.faces, input.badges);
    let designations = (SHOWN.into_iter())
        .filter(move |&designation| holder_of(badges, designation).is_some())
        .filter_map(move |designation| faces?.find(designation.title()));
    let emblems = (input.played.into_iter())
        .flat_map(|view| [Side::You, Side::Opponent].map(|side| &view.players.at(side).emblems))
        .flatten()
        .filter_map(move |name| faces?.find(name));
    designations.chain(emblems)
}

/// The badges of the designations held as the table shows them, and of each player's emblems
/// after them.
#[must_use]
pub fn furniture(input: &HudIn<'_>) -> Option<Element> {
    let mut badges: Vec<Element> = Vec::new();
    for side in [Side::You, Side::Opponent] {
        let held = SHOWN
            .into_iter()
            .filter(|&designation| holder_of(input.badges, designation) == Some(side));
        let mut along = 0;
        for designation in held {
            badges.extend(badge(input, Shows::Designation(designation), side, along)?);
            along += 1;
        }
        for (name, count) in input
            .played
            .map(|view| emblems(view, side))
            .unwrap_or_default()
        {
            badges.extend(badge(input, Shows::Emblem(name, count), side, along)?);
            along += 1;
        }
    }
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

/// What a badge shows: a designation, or the emblems of one name and how many there are.
#[derive(Clone, Copy)]
enum Shows<'a> {
    Designation(PlayerDesignation),
    Emblem(&'a str, usize),
}

/// The badge of what `shows`, which `side` holds, `along` badges along from the designation
/// slot toward the middle of the table, and the tip that shows its card.
fn badge(input: &HudIn<'_>, shows: Shows<'_>, side: Side, along: usize) -> Option<[Element; 2]> {
    let mut area = input.profile.designation(side)?;
    // From a slot at the window's left the badges run right, and from one at its right, left.
    let step = (area.width + space::S) * along as f32;
    if area.x + area.width / 2.0 < input.window.size.width / 2.0 {
        area.x += step;
    } else {
        area.x -= step;
    }
    let tuning = input.data.flat.badge;
    let (title, name) = match shows {
        Shows::Designation(designation) => (designation.title(), designation.title().to_owned()),
        Shows::Emblem(title, _) => (
            title,
            match side {
                Side::You => format!("Your {title}"),
                Side::Opponent => format!("Opponent's {title}"),
            },
        ),
    };
    let face = input.faces.and_then(|faces| faces.find(title));
    let mut plate = Element::new(Role::Region)
        .name(&name)
        .width(area.width)
        .height(area.height)
        .radius(size::TIP_RADIUS)
        .background(color::TIP)
        .border((color::METAL, size::MENU_BORDER))
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .gap(space::S)
        .enter(Presence {
            opacity: Some(0.0),
            scale: Some(tuning.appear_scale),
            ..Presence::new(Timing::new(tuning.appear_ms, 0.0, Curve::EASE_OUT))
        })
        .position(Position::Absolute)
        .inset([Some(area.y), None, None, Some(area.x)])
        .passes(false);
    plate = match shows {
        Shows::Designation(_) => plate.child(crate::art::crown::crown(area.height * tuning.crown)),
        Shows::Emblem(_, count) => plate.children(emblem(input, face, area.height, count)),
    };
    plate.layer_depth = LayerDepth::AboveCards;
    slides(
        &mut plate,
        Timing::new(tuning.glide_ms, 0.0, Curve::EASE_IN_OUT),
    );
    let tip = hover_tip(
        String::new(),
        &name,
        input.data.flat.tooltip,
        TipPlacement {
            target: Role::Region,
            side: match side {
                Side::You => TipSide::Above,
                Side::Opponent => TipSide::Below,
            },
        },
    );
    let mut preview = inspection(input, title, face).passes(true);
    preview.name = tip.name;
    preview.anchor = tip.anchor;
    Some([plate, preview])
}

/// What an emblem's plate holds: the emblem's card, as tall as the plate less its border, or
/// the word "Emblem" while the card has no face, and "x2" after it for two of the same name, as
/// a pile of lands counts its cards.
fn emblem(input: &HudIn<'_>, face: Option<FaceId>, height: f32, count: usize) -> Vec<Element> {
    let card = input.profile.card();
    let tall = height - 2.0 * (size::MENU_BORDER + space::S);
    let picture = face.map_or_else(
        || {
            text("Emblem")
                .style(type_style::TIP)
                .color(color::TEXT)
                .passes(true)
        },
        |face| {
            let mut element = Element::new(Role::Region)
                .width(tall * card.width / card.height)
                .height(tall)
                .passes(true);
            element.shows = Some(Shown::Face(face, FaceSize::Board));
            element
        },
    );
    let count = (count > 1).then(|| {
        text(&format!("x{count}"))
            .style(type_style::TIP)
            .color(color::TEXT)
            .passes(true)
    });
    std::iter::once(picture).chain(count).collect()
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

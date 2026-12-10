//! The badge of a player designation that carries rules of its own, such as the monarch
//! (CR 726): a plate in its holder's half of the table that names the designation when the
//! pointer, or a resting finger, is on it.
//!
//! Arena puts the monarch's badge at the left edge of the table, above the holder's avatar
//! (`5UHzpVvUkfI` 36:20, `gIhJjyoJ0_M` 38:20). When the monarch changes hands the badge
//! glides down or up the edge to the new holder's half in about 0.27 s, without fading
//! (`gIhJjyoJ0_M` 38:23.95 to 38:24.22). Vellum draws one badge for each designation, so the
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
//!
//! The initiative (CR 725) gets a badge of the monarch's kind with a banner on it. A dungeon in
//! its owner's command zone (CR 309.2b) gets a plate after their emblems, showing the dungeon's
//! card and, beside it, the number of the room their venture marker is on in the gold plate a
//! Saga's current chapter wears. Its tip shows the room's name over the card at full size. No
//! recording shows either, so both are built from these pieces ("The initiative" and "A
//! dungeon" under "Not seen in Arena"). The plate fades out when a completed dungeon leaves.
//!
//! The city's blessing gets a badge of the monarch's kind with a city on it, after the
//! monarch's and the initiative's. Arena shows a shield-shaped plate with a picture of a golden
//! city at the same place, the left edge of its holder's half, which pops in with a flash as the
//! tenth permanent enters (`uzg_P976qhc` 55:27.5). Both players can hold it at once, and it
//! never changes hands, so each holder has a badge named as theirs that does not glide.

use glam::Vec2;
use kit_base::data::profiles::SlotName;
use kit_base::geometry::Rect;
use kit_base::pose::Curve;
use kit_base::tokens::{badge as badge_tokens, color, size, space, type_style};
use kit_frame::frame::Role;
use kit_ui::element::{
    Align, Anchor, Element, Justify, LayerDepth, Position, Presence, Shown, Timing, TipPlacement,
    TipSide, column, holder, text,
};
use kit_ui::input::{FaceId, FaceSize};
use kit_ui::widgets::{hover_tip, tip_label};
use vellum_messages::Msg;
use vellum_protocol::protocol::{DungeonView, PlayerDesignation, PlayerView, Side};

use super::HudIn;
use game_table::table::PerSide;

/// The designations that have a badge. Protection from everything is drawn on the life orb
/// instead (`avatar_glow::protection`). The initiative's badge stands where the monarch's does,
/// after it when one player holds both, and the city's blessing's after those.
const SHOWN: [PlayerDesignation; 3] = [
    PlayerDesignation::Monarch,
    PlayerDesignation::Initiative,
    PlayerDesignation::CitysBlessing,
];

/// Whether `side` holds `designation` in `badges` (`HudIn::badges`). Both players can hold
/// the city's blessing at once (CR 702.131c: "Any number of players may have the city’s
/// blessing at the same time."), so each side is asked on its own.
fn holds(badges: PerSide<u8>, side: Side, designation: PlayerDesignation) -> bool {
    badges
        .get(side)
        .is_some_and(|bits| bits & (1 << designation as u8) != 0)
}

/// Whether only one player at a time can hold `designation`, so that its badge is one element
/// that glides to its new holder. The monarch and the initiative change hands; the city's
/// blessing never leaves a player, and each holder has a badge of their own.
const fn exclusive(designation: PlayerDesignation) -> bool {
    !matches!(designation, PlayerDesignation::CitysBlessing)
}

/// Which badged designations the player of each of the first `sides` sides holds, one bit for each,
/// from the designations `held_by` gives each player as the table shows them: the client hands these to the HUD
/// (`HudIn::badges`), and builds the screen again when they change. A badge moves as the
/// script step that moves its designation begins, which is while the ability that moves it
/// resolves, as Arena moves the monarch's (`gIhJjyoJ0_M` 38:23.95). Before the table has shown
/// a view no player holds any, and there is no badge.
#[must_use]
pub fn held<'a>(
    sides: usize,
    held_by: impl Fn(Side) -> Option<&'a [PlayerDesignation]>,
) -> PerSide<u8> {
    PerSide::from_fn(sides, |side| {
        (held_by(side).unwrap_or_default().iter())
            .filter(|designation| SHOWN.contains(designation))
            .fold(0, |bits, &designation| bits | (1 << designation as u8))
    })
}

/// What each player's plates after their designation badges show in one view: how many
/// emblems they have, and the room their venture marker is on with the number of rooms in its
/// dungeon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plates {
    emblems: usize,
    dungeon: Option<(u8, usize)>,
}

/// The [`Plates`] of the player of each of the first `sides` sides in `played`, the view at rest after the
/// last script to end, so that the client builds the screen again when an emblem is added or a
/// venture marker moves.
#[must_use]
pub fn plates_held(sides: usize, played: Option<&PlayerView>) -> PerSide<Plates> {
    PerSide::from_fn(sides, |side| {
        played.map_or(Plates::default(), |view| {
            let state = view.players.at(side);
            Plates {
                emblems: state.emblems.len(),
                dungeon: (state.dungeon.as_ref())
                    .map(|dungeon| (dungeon.room, dungeon.rooms.len())),
            }
        })
    })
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

/// The cards the badges' tips show at full size: the designations', the emblems' and the
/// dungeons'.
pub fn faces(input: &HudIn<'_>) -> impl Iterator<Item = FaceId> {
    let (faces, badges) = (input.faces, input.badges);
    let designations = (SHOWN.into_iter())
        .filter(move |&designation| badges.sides().any(|side| holds(badges, side, designation)))
        .filter_map(move |designation| faces?.find(designation.title()));
    let emblems = (input.played.into_iter())
        .flat_map(move |view| badges.sides().map(|side| &view.players.at(side).emblems))
        .flatten()
        .filter_map(move |name| faces?.find(name));
    let dungeons = (input.played.into_iter())
        .flat_map(move |view| badges.sides().map(|side| &view.players.at(side).dungeon))
        .flatten()
        .filter_map(move |dungeon| faces?.find(&dungeon.name));
    designations.chain(emblems).chain(dungeons)
}

/// The badges of the designations held as the table shows them, and of each player's emblems
/// and dungeon after them.
#[must_use]
pub fn furniture(input: &HudIn<'_>) -> Option<Element> {
    let mut badges: Vec<Element> = Vec::new();
    for side in input.sides() {
        let held = SHOWN
            .into_iter()
            .filter(|&designation| holds(input.badges, side, designation));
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
        let dungeon = input
            .played
            .and_then(|view| view.players.at(side).dungeon.as_ref());
        if let Some(dungeon) = dungeon {
            badges.extend(badge(input, Shows::Dungeon(dungeon), side, along)?);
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

/// What a badge shows: a designation, the emblems of one name and how many there are, or a
/// dungeon and the room its owner's venture marker is on.
#[derive(Clone, Copy)]
enum Shows<'a> {
    Designation(PlayerDesignation),
    Emblem(&'a str, usize),
    Dungeon(&'a DungeonView),
}

/// The badge's place in the row and whether it shares its place with the browser toggle, so that
/// it moves clear of it while that is up.
fn badge_area(input: &HudIn<'_>, side: Side, along: usize) -> Option<(Rect, bool)> {
    let mut area = input.profile.designation(side)?;
    let step = (area.width + space::S) * along as f32;
    let compact = input.profile.data().hud.floating_prompt.is_some();
    // The phone's browser toggle occupies the opponent's usual badge slot. While the toggle
    // is present, start on the other side of their life total and continue away from it.
    let shares_browser_spot = compact
        && side != Side::YOU
        && input
            .profile
            .slot(SlotName::PromptBrowser)
            .is_some_and(|slot| kit_scene::hit::intersection(area, slot.rect).is_some());
    let beside_browser =
        shares_browser_spot && input.prompt.is_some_and(crate::prompts::has_browser);
    if beside_browser {
        let life = super::players::face_centre(side, input.profile);
        area.x = life.x - size::ICON_BUTTON / 2.0 - space::M - area.width - step;
        // The pile button for revealed cards stands on that side of the life total, so while
        // cards are revealed the row goes under the strip instead of over the button.
        if let Some(pile) = input
            .profile
            .slot(SlotName::RevealedPile)
            .filter(|slot| kit_scene::hit::intersection(area, slot.rect).is_some())
        {
            area.y = pile.rect.y + pile.rect.height + space::S;
        }
    } else if area.x + area.width / 2.0 < input.window.size.width / 2.0 {
        area.x += step;
    } else {
        area.x -= step;
    }
    if compact && side == Side::YOU && input.prompt.is_some() {
        // The prompt dock stands at the right end of the same strip and grows leftwards with
        // the font scale, so a badge on the right of the life total would be drawn under the
        // dock's buttons. While a prompt is up, the row starts on the left of the life total
        // and continues away from it, the way the opponent's row does beside the browser. It
        // stands flush with the column under the life orb, where life loss drifts: on the
        // narrowest phone (375 points) any gap there puts the badge over your graveyard.
        let life = super::players::face_centre(side, input.profile);
        area.x = life.x - size::ICON_BUTTON / 2.0 - area.width - step;
    } else if compact && side == Side::YOU && along == 0 {
        // Life loss can drift below the life orb into the strip where the first badge sits.
        let life = super::players::face_centre(side, input.profile);
        area.x = area.x.max(life.x + size::ICON_BUTTON / 2.0 + space::S);
    }
    // The badge crosses the life total when the toggle appears or goes, so it never glides on
    // a layout where it can: a glide would carry it over the opponent's portrait.
    Some((area, shares_browser_spot))
}

/// The badge of what `shows`, which `side` holds, and the tip that shows its card.
fn badge(input: &HudIn<'_>, shows: Shows<'_>, side: Side, along: usize) -> Option<[Element; 2]> {
    let (area, snaps) = badge_area(input, side, along)?;
    let tuning = input.data.flat.badge;
    let title = match shows {
        Shows::Designation(designation) => designation.title(),
        Shows::Emblem(title, _) => title,
        Shows::Dungeon(dungeon) => &dungeon.name,
    };
    // A designation only one player can hold names its badge by its title alone, so that the
    // badge stays the same element when it changes hands. Anything else a player has is named
    // as theirs, so that both players' badges of the same kind are told apart.
    let glides = matches!(shows, Shows::Designation(d) if exclusive(d));
    let name = if glides {
        title.to_owned()
    } else {
        let owned = title.strip_prefix("The ").unwrap_or(title);
        if side == Side::YOU {
            format!("Your {owned}")
        } else {
            format!("Opponent's {owned}")
        }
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
    let mark = area.height * tuning.crown;
    plate = match shows {
        Shows::Designation(PlayerDesignation::Initiative) => {
            plate.child(crate::art::initiative::banner(mark))
        }
        Shows::Designation(PlayerDesignation::CitysBlessing) => {
            plate.child(crate::art::blessing::city(mark))
        }
        Shows::Designation(_) => plate.child(crate::art::crown::crown(mark)),
        Shows::Emblem(_, count) => plate.children(emblem(input, face, area.height, count)),
        Shows::Dungeon(dungeon) => {
            plate.style.leave = plate.style.enter;
            plate
                .child(picture(input, face, area.height, &Msg::hud_badge_dungeon()))
                .child(room_mark(dungeon.room, mark))
        }
    };
    plate.layer_depth = LayerDepth::AboveCards;
    if snaps {
        // Every element slides by default, so snapping takes a slide of no length.
        slides(&mut plate, Timing::new(0.0, 0.0, Curve::EASE_IN_OUT));
    } else if glides {
        slides(
            &mut plate,
            Timing::new(tuning.glide_ms, 0.0, Curve::EASE_IN_OUT),
        );
    }
    let tip = hover_tip(
        String::new(),
        &name,
        input.data.flat.tooltip,
        TipPlacement {
            target: Role::Region,
            side: tip_side(side),
        },
    );
    let room = match shows {
        Shows::Dungeon(dungeon) => dungeon.rooms.get(usize::from(dungeon.room)),
        _ => None,
    };
    let mut preview = inspection(input, title, room.map(String::as_str), face).passes(true);
    preview.name = tip.name;
    preview.anchor = tip.anchor;
    Some([plate, preview])
}

/// What an emblem's plate holds: the emblem's card, as tall as the plate less its border, or
/// the word "Emblem" (`hud-badge-emblem`) while the card has no face, and "x2" after it for two of the same name, as
/// a pile of lands counts its cards.
fn emblem(input: &HudIn<'_>, face: Option<FaceId>, height: f32, count: usize) -> Vec<Element> {
    let count = (count > 1).then(|| {
        text(&input.words.format(&Msg::hud_badge_count(
            i64::try_from(count).unwrap_or(i64::MAX),
        )))
        .style(type_style::TIP)
        .color(color::TEXT)
        .passes(true)
    });
    std::iter::once(picture(input, face, height, &Msg::hud_badge_emblem()))
        .chain(count)
        .collect()
}

/// The card `face` on a plate `height` points tall, as tall as the plate less its border, or
/// `fallback` while the card has no face.
fn picture(input: &HudIn<'_>, face: Option<FaceId>, height: f32, fallback: &Msg) -> Element {
    let card = input.profile.card();
    let tall = height - 2.0 * (size::MENU_BORDER + space::S);
    face.map_or_else(
        || {
            text(&input.words.format(fallback))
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
    )
}

/// The mark of the room at place `room` of a dungeon, `height` points tall: its number from
/// the top as a Roman numeral on the gold plate a Saga's current chapter wears
/// (`game_table::table::badges::saga`).
fn room_mark(room: u8, height: f32) -> Element {
    let mut mark = Element::new(Role::Region)
        .name("venture marker")
        .height(height)
        .radius(height / 2.0)
        .background(color::GOLD)
        .border((badge_tokens::PLAQUE_BORDER, size::MENU_BORDER))
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .passes(true)
        .child(
            text(&roman(room.saturating_add(1)))
                .style(type_style::TIP)
                .color(badge_tokens::PLAQUE_INK)
                .passes(true),
        );
    mark.style.padding = [0.0, space::S, 0.0, space::S];
    mark
}

/// `number` in Roman numerals, as a Saga numbers its chapters.
fn roman(mut number: u8) -> String {
    let mut out = String::new();
    for (value, letters) in [
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while number >= value {
            number -= value;
            out.push_str(letters);
        }
    }
    out
}

/// Gives `element` and everything in it the same slide, since the layer slides each node that
/// layout moves on its own.
fn slides(element: &mut Element, timing: Timing) {
    element.style.layout_slide = Some(timing);
    for child in &mut element.children {
        slides(child, timing);
    }
}

/// The designation's card, as Arena opens "The Monarch" over its badge, under its title, with
/// the name of the `room` a dungeon's venture marker is on between them, on its gold plate.
fn inspection(input: &HudIn<'_>, title: &str, room: Option<&str>, face: Option<FaceId>) -> Element {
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
            .children(room.map(|room| {
                Element::new(Role::Region)
                    .padding(space::S)
                    .radius(size::TIP_RADIUS)
                    .background(color::GOLD)
                    .passes(true)
                    .child(
                        text(room)
                            .style(type_style::TIP)
                            .color(badge_tokens::PLAQUE_INK)
                            .passes(true),
                    )
            }))
            .children(face),
    )
}

/// Which way the tip of `side`'s badge opens: above the viewer's, toward the table, and below
/// each opponent's.
fn tip_side(side: Side) -> TipSide {
    if side == Side::YOU {
        TipSide::Above
    } else {
        TipSide::Below
    }
}

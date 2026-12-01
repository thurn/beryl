//! A choice of how to use a card shows its face once per way, in a row
//! over the table as the web's `Ways` does. Unusable abilities are dimmed.

use beryl_protocol::prompt::{
    ButtonId, Click, ModeSelection, PromptButton, PromptView, ShapeBody, WayDisplay,
};
use beryl_protocol::protocol::{Candidate, CandidateView, ObjectView, Side, Status};
use glam::Vec2;
use kit_base::data::profiles::SlotName;
use kit_base::pose::Curve;

use super::Mode;
use crate::hud::HudIn;
use crate::hud::placement_scene::{Group, rect};
use crate::hud::players::face_centre;
use crate::prompts::{feature::Details, modal_selection, shade, ways};
use game_table::faces::FaceList;
use kit_base::tokens::{ratio, space, type_style};
use kit_ui::element::{Align, Anchor, Element, Justify, Shown as Showing, Timing, row};
use kit_ui::input::{FaceId, FaceSize};
use kit_ui::widgets::card_chooser::{Choice, Tile, card_button, line_height};

/// The ways stand outside the bar's flow, leaving its buttons in place.
pub(super) fn view(prompt: &PromptView, input: &HudIn, mut bar: Element) -> Element {
    if modal_selection(prompt).is_some() {
        bar.children.insert(0, shade(input));
    } else if let Some(row) = ways_row(prompt, input) {
        bar.children.insert(0, shade(input));
        bar.children.push(row);
    }
    bar
}

/// The individually worded faces of the spell's modes, in printed order.
pub(in crate::prompts) fn modal_faces(
    prompt: &PromptView,
    selection: &ModeSelection,
    input: &HudIn<'_>,
) -> Vec<Option<FaceId>> {
    let source = prompt
        .about
        .first()
        .zip(input.view)
        .and_then(|(slot, view)| view.objects.iter().find(|object| object.slot == *slot));
    selection
        .options
        .iter()
        .map(|option| input.faces?.mode_face(source?, &option.label))
        .collect()
}

/// The ways to use the card `prompt` is about, in a row over the table where the tray would
/// hold cards up, as the web's `Ways` lays them out: the card once a way, each as wide as the
/// tray's cards are drawn for that many, over what the session calls the way. Nothing where
/// the prompt does not choose among a card's ways, or the view does not show the card.
fn ways_row(prompt: &PromptView, input: &HudIn) -> Option<Element> {
    let ways: Vec<&PromptButton> = ways(prompt).collect();
    if ways.is_empty() {
        return None;
    }
    let space = input.profile.tray();
    let (mut tray, per_stage) = space.on_window(input.window.size);
    #[expect(clippy::cast_precision_loss, reason = "a card has a few ways")]
    let count = ways.len() as f32;
    let tray_wide = tray.width / per_stage;
    let gap = space.gap * per_stage;
    // Each way's caption may use the way's whole share of the tray, so that a long one such
    // as "Remote Isle: {2}, Discard this card" wraps to two lines rather than four under a
    // narrow face.
    let share = (tray.width - gap * (count - 1.0)) / count;
    // The face, the gap under it and two lines of caption fit the tray's height, so that a
    // short tray (a phone's) does not push the captions down over the prompt's title.
    let displays = displays(prompt);
    let upper = displays
        .iter()
        .map(|way| way.captions.len())
        .max()
        .unwrap_or(0);
    let upper = (0..upper).fold(0.0, |height, _| {
        height + line_height(type_style::BODY) + line_height(type_style::WAY_CAPTION) + space::S
    });
    let lower = if ways
        .iter()
        .any(|way| !displays.iter().any(|display| display.button == way.id))
    {
        space::M + 2.0 * line_height(type_style::WAY_CAPTION)
    } else {
        0.0
    };
    let banded = input.profile.data().table.banded.is_some();
    // On short phones the tray starts inside the opponent's strip. Keep the lines above
    // the choices below the opponent's life total, then fit the faces in the remaining room.
    if banded
        && upper > 0.0
        && let Some(opponent) = input.profile.slot(SlotName::PlayerOpponent)
    {
        let strip_bottom = opponent.rect.y + opponent.rect.height;
        let life = input.profile.data().play.life.text.style();
        let life_bottom = face_centre(Side::Opponent, input.profile).y + line_height(life) / 2.0;
        let clear = strip_bottom.max(life_bottom) + space::S * per_stage;
        let shift = (clear - tray.y).max(0.0);
        tray.y += shift;
        tray.height = (tray.height - shift).max(0.0);
    }
    // Leave room in the tray for the hover growth of a face.
    let hover = if !banded && !displays.is_empty() {
        ratio::WAY_HOVER_SCALE
    } else {
        1.0
    };
    let face_tall = (tray.height - (upper + lower) * per_stage) / hover;
    let width = (((tray_wide - space.gap) / count - space.gap).clamp(space.least, space.most)
        * per_stage)
        .min(face_tall * space.card.width / space.card.height)
        .max(0.0);
    let hover = hover.min(1.0 + gap / width.max(1.0));
    let hover_timing = Timing::new(input.data.flat.way_hover_ms, 0.0, Curve::EASE);
    let tile = Tile {
        width,
        share,
        aspect: space.card.height / space.card.width,
        scale: per_stage,
        upper,
        hover: (hover, hover_timing),
    };
    let drawn = ways
        .into_iter()
        .zip(way_faces(prompt, input).map(|face| shown_face(face, input.faces)))
        .map(|(way, face)| draw_way(way, face, displays, tile));
    // Align the choices at their tops so a caption that wraps cannot lift its card.
    let choices = row().gap(gap).align_items(Align::Start).children(drawn);
    // The phone starts below the menu even when captions make the row taller than its tray.
    let vertical = if banded { Align::Start } else { Align::Center };
    let mut element = row()
        .name("ways")
        .width(tray.width)
        .height(tray.height)
        .justify_content(Justify::Center)
        .align_items(vertical)
        .child(choices);
    let mut top = tray.y;
    if let (Some(scene), Some(slot)) = (
        input.placement_scene,
        input.profile.slot(SlotName::PromptWays),
    ) {
        let area = slot.rect;
        let above = area.y + area.height - tray.height;
        let candidates = [top, above]
            .into_iter()
            .filter(|&top| top >= area.y && (upper == 0.0 || top >= tray.y))
            .map(|top| rect(tray.x, top, tray.width, tray.height).into());
        // The choices are shown over a shaded table. Prefer the normal tray, then the
        // last position above the viewer's front row before using the shaded tray.
        let avoids = vec![Group::YourRows.children(), Group::Stack.children()];
        if let Some((_, placed)) = scene.place("ways to use a card", avoids, candidates) {
            top = placed.y;
        }
    }
    element.anchor = Some(Anchor::Point(Vec2::new(tray.x, top), Vec2::ZERO));
    Some(element)
}

fn draw_way(
    way: &PromptButton,
    face: Option<Showing>,
    displays: &[WayDisplay],
    tile: Tile,
) -> Element {
    let captions = displays
        .iter()
        .find(|display| display.button == way.id)
        .map(|display| {
            display.captions.iter().map(|caption| {
                let detail = caption
                    .casting
                    .as_ref()
                    .filter(|cost| !cost.mana.is_empty())
                    .map_or_else(
                        || caption.name.clone(),
                        |cost| format!("{} {}", caption.name, cost.mana),
                    );
                (caption.heading.as_str(), detail)
            })
        });
    card_button(
        Choice {
            label: &way.label,
            face,
            enabled: way.enabled,
        },
        tile,
        captions,
    )
    .on_press(Mode::message(Click::Button { button: way.id }))
}

fn displays(prompt: &PromptView) -> &[WayDisplay] {
    match &prompt.body {
        ShapeBody::Mode { displays, .. } => displays,
        _ => &[],
    }
}

fn shown_face(face: Option<FaceId>, faces: Option<&FaceList>) -> Option<Showing> {
    let face = face?;
    let listed = faces?.get(face)?;
    Some(if listed.plate.is_some() {
        Showing::CutoutFace(face, FaceSize::Full)
    } else {
        Showing::Face(face, FaceSize::Full)
    })
}

/// The face for each way of using the card, in button order, where it is known.
pub(in crate::prompts) fn way_faces<'a>(
    prompt: &'a PromptView,
    input: &'a HudIn,
) -> impl Iterator<Item = Option<FaceId>> + 'a {
    let about = match &prompt.body {
        ShapeBody::Mode { about, .. } => about.first(),
        _ => None,
    };
    let object = input
        .view
        .zip(about)
        .and_then(|(view, slot)| view.objects.iter().find(|object| object.slot == *slot));
    let candidates = match input.view.map(|view| &view.status) {
        Some(Status::Deciding { decision }) => &decision.candidates[..],
        _ => &[],
    };
    let payment = displays(prompt)
        .iter()
        .flat_map(|way| &way.captions)
        .any(|caption| caption.casting.is_none());
    ways(prompt).map(move |way| {
        let (faces, object) = (input.faces?, object?);
        if payment {
            return object
                .printing
                .and_then(|ix| faces.printing(ix))
                .or_else(|| faces.find(object.name.as_deref()?));
        }
        way_face(faces, object, way.id, candidates)
    })
}

/// The face the way `id` of using `object` shows: the cast or land face, or an activated
/// ability's plate face as the stack shows it.
fn way_face(
    faces: &FaceList,
    object: &ObjectView,
    id: ButtonId,
    candidates: &[CandidateView],
) -> Option<FaceId> {
    let name = object.name.as_deref()?;
    let printed = || object.printing.and_then(|ix| faces.printing(ix));
    let nth = match id {
        ButtonId::Ability { nth } => nth,
        ButtonId::Face { face: 0 } => return printed().or_else(|| faces.face_of(name, 0)),
        ButtonId::Face { face } => return faces.face_of(name, face),
        ButtonId::Option { index } => {
            let candidate = candidates.get(usize::from(index))?;
            match candidate.option {
                Candidate::Cast { face, .. } => return faces.face_of(name, face),
                Candidate::PlayLand { .. } => {
                    return printed()
                        .or_else(|| faces.land_face(name))
                        .or_else(|| faces.find(name));
                }
                _ => candidate.nth.unwrap_or(0),
            }
        }
        _ => return None,
    };
    faces.choice_plate(name, object.printing, nth)
}

pub(super) fn details(input: &HudIn<'_>) -> Details {
    Details::Ways(
        input
            .prompt
            .into_iter()
            .flat_map(|prompt| way_faces(prompt, input))
            .collect(),
    )
}

//! The card chooser shows one face per way, with unavailable ways dimmed.

use beryl_protocol::prompt::{
    ButtonId, Click, ModeSelection, PromptButton, PromptView, ShapeBody, WayCaption, WayDisplay,
};
use beryl_protocol::protocol::{Candidate, CandidateView, ObjectView, Side, Status};
use glam::Vec2;
use kit_base::data::profiles::SlotName;
use kit_base::pose::Curve;

use super::Mode;
use crate::hud::HudIn;
use crate::hud::placement_scene::{Group, rect};
use crate::hud::players::face_centre;
use crate::prompts::{clear_of_log, feature::Details, modal_selection, shade, ways};
use game_table::faces::FaceList;
use game_table::words::Words;
use kit_base::tokens::{ratio, space, type_style};
use kit_ui::element::{Align, Anchor, Element, Justify, Shown as Showing, Timing, row};
use kit_ui::input::{FaceId, FaceSize};
use kit_ui::widgets::card_chooser::{Choice, Tile, card_button, line_height};

pub(super) fn view(prompt: &PromptView, input: &HudIn, mut bar: Element) -> Element {
    if modal_selection(prompt).is_some() {
        bar.children.insert(0, shade(input));
    } else if let Some(row) = ways_row(prompt, input) {
        bar.children.insert(0, shade(input));
        bar.children.push(row);
    }
    bar
}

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
        .map(|option| input.faces?.mode_face(source?, option.label.as_literal()?))
        .collect()
}

#[expect(clippy::too_many_lines, reason = "shared tray layout")]
fn ways_row(prompt: &PromptView, input: &HudIn) -> Option<Element> {
    let ways: Vec<&PromptButton> = ways(prompt).collect();
    if ways.is_empty() {
        return None;
    }
    let space = input.profile.tray();
    let (mut tray, per_stage) = space.on_window(input.window.size);
    tray = clear_of_log(tray, input.log_panel);
    #[expect(clippy::cast_precision_loss, reason = "a card has a few ways")]
    let count = ways.len() as f32;
    let gap = space.gap * per_stage;
    // Keep the dimmed stack visible beside the choices on a compact window.
    if let Some(left) = input
        .placement_scene
        .and_then(|scene| scene.stack_left_in(tray))
    {
        let width = left - tray.x - gap;
        if width >= (space.least * count + space.gap * (count + 1.0)) * per_stage {
            tray.width = width;
        }
    }
    let tray_wide = tray.width / per_stage;
    let displays = displays(prompt);
    let upper = displays
        .iter()
        .map(|way| {
            caption_lines(way)
                .map(|(caption, starts_group)| {
                    let heading = if !starts_group || caption.heading.is_empty() {
                        0.0
                    } else {
                        line_height(type_style::BODY)
                    };
                    (heading + line_height(type_style::WAY_CAPTION)) * input.font_scale + space::S
                })
                .sum::<f32>()
        })
        .fold(0.0, f32::max);
    let lower = if ways
        .iter()
        .any(|way| !displays.iter().any(|display| display.button == way.id))
    {
        space::M + 2.0 * line_height(type_style::WAY_CAPTION) * input.font_scale
    } else {
        0.0
    };
    let banded = input.profile.data().table.banded.is_some();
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
        let target_height =
            input.profile.data().checks.target_points * space.card.height / space.card.width;
        tray.height = (tray.height - shift).max((upper + lower) * per_stage + target_height);
    }
    let hover = if !banded && !displays.is_empty() {
        ratio::WAY_HOVER_SCALE
    } else {
        1.0
    };
    let face_tall = (tray.height - (upper + lower) * per_stage) / hover;
    let share = ((tray.width - gap * (count - 1.0)) / count).max(0.0);
    let width = (((tray_wide - space.gap) / count - space.gap).clamp(space.least, space.most)
        * per_stage)
        .min(face_tall * space.card.width / space.card.height)
        .min(share)
        .max(0.0);
    let hover = hover.min(1.0 + gap / width.max(1.0));
    let hover_timing = Timing::new(input.data.flat.way_hover_ms, 0.0, Curve::EASE);
    let tile = Tile {
        width,
        share,
        aspect: space.card.height / space.card.width,
        scale: per_stage,
        text: input.font_scale,
        upper,
        least: input.profile.data().checks.text_points.unwrap_or(0.0),
        hover: (hover, hover_timing),
    };
    let drawn = ways
        .into_iter()
        .zip(way_faces(prompt, input).map(|face| shown_face(face, input.faces)))
        .map(|(way, face)| draw_way(way, face, displays, tile, input.words));
    let choices = row().gap(gap).align_items(Align::Start).children(drawn);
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
        let avoids = vec![Group::YourRows.children(), Group::Stack.children()];
        if let Some((_, placed)) = scene.place("ways to use a card", avoids, candidates) {
            top = placed.y;
        }
    }
    element.anchor = Some(Anchor::Point(Vec2::new(tray.x, top), Vec2::ZERO));
    Some(element)
}

/// Consecutive costs with the same heading share it, even when their mana costs differ.
fn caption_lines(display: &WayDisplay) -> impl Iterator<Item = (&WayCaption, bool)> {
    display.captions.iter().enumerate().map(|(index, caption)| {
        let starts_group = index == 0 || display.captions[index - 1].heading != caption.heading;
        (caption, starts_group)
    })
}

fn draw_way(
    way: &PromptButton,
    face: Option<Showing>,
    displays: &[WayDisplay],
    tile: Tile,
    words: &Words,
) -> Element {
    let captions = displays
        .iter()
        .find(|display| display.button == way.id)
        .map(|display| {
            caption_lines(display).map(|(caption, starts_group)| {
                let name = words.format(&caption.name);
                let detail = caption
                    .casting
                    .as_ref()
                    .filter(|cost| !cost.mana.is_empty())
                    .map_or_else(|| name.clone(), |cost| format!("{name} {}", cost.mana));
                let heading = if starts_group {
                    words.format(&caption.heading)
                } else {
                    String::new()
                };
                (heading, detail)
            })
        })
        .map(Iterator::collect::<Vec<_>>);
    let label = words.format(&way.label);
    card_button(
        Choice {
            label: &label,
            face,
            enabled: way.enabled,
            badge: None,
            selected: false,
        },
        tile,
        (captions.as_ref()).map(|captions| {
            (captions.iter()).map(|(heading, detail)| (heading.as_str(), detail.clone()))
        }),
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
        .any(|caption| caption.casting.is_none() && !caption.heading.is_empty());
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

/// A cast or land uses a card face. An activated ability uses its stack plate.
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
                Candidate::Cast { .. } => return faces.cast_choice_face(object, candidate),
                Candidate::PlayLand { .. } => {
                    return printed()
                        .or_else(|| faces.land_face(name))
                        .or_else(|| faces.find(name));
                }
                Candidate::Activate { .. } => {
                    if let Some(face) = candidate
                        .text
                        .as_deref()
                        .and_then(|rules| faces.activation_choice_face(object, rules))
                    {
                        return Some(face);
                    }
                    candidate.nth.unwrap_or(0)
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

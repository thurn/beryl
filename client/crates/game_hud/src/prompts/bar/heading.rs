//! Prompts whose question is written across the middle of the table on the desktop, with their
//! buttons in the bottom-right dock: hand-pick prompts (`3SEgIYXJgdQ 40:41.5`, `sybcO8S7x6A 26:34.5`,
//! `nBj2ikeYCtk 17:02.5`, `5UHzpVvUkfI 41:56.5`, `3sEoP_s4DQE 39:01.5`) and table yes/no questions
//! that hold no cards up (`AhTcvQ-lQQQ 2:04`, `XQi0k3X_Zu0 17:12`, `UrGalw_f35w 57:17.0`). A pick from
//! cards revealed in a browser puts its heading above the fan and its buttons below it.

use glam::{Vec2, Vec3};
use vellum_protocol::PlayerView;
use vellum_protocol::prompt::{ButtonId, PromptButton, PromptView, Purpose, ShapeBody};
use vellum_protocol::protocol::{Side, ZoneName};
use vellum_protocol::script::Subject;

use super::view::{subtitle, turn_action};
use super::{Controls, Message, captioned_dock, dock_sized};
use crate::hud::{HudIn, players::face_centre};
use crate::prompts::bar_buttons;
use game_table::words::Words;
use kit_base::data::profiles::{Heading, SlotName};
use kit_base::tokens::{color, gradient, shadow, size, space, type_style};
use kit_text::text::TypeStyle;
use kit_ui::element::{
    Align, Anchor, Element, Justify, LayerDepth, TextAlign, column, holder, row, text,
};
use kit_ui::layout::{DOCK_BOTTOM, DOCK_RIGHT};
use kit_ui::widgets::screen::centered_sections;
use kit_ui::widgets::{button, primary};

/// A desktop browser (surveil or graveyard exile cost) frames its tray with a centered heading
/// and subtitle above, and its action buttons centered below (`2VW6ZzmS8U4 12:47.5`,
/// `9-iWvWANENU 34:25.7`, `T83EnnSBzLA 8:58.1`).
pub(super) fn browser(prompt: &PromptView, asks: &str, input: &HudIn) -> Element {
    let window = input.window;
    let (tray, _) = input.profile.tray().on_window(window.size);
    let center = tray.x + tray.width / 2.0;
    let heading_fraction = 0.04; // scene-literals: 0.04 keeps the heading above the opposing orb and phase stops.
    let done_fraction = 0.85; // scene-literals: 0.85 button fraction at 2VW6ZzmS8U4 12:47.5.
    let (top, title, body) = fit_heading_above_opponent(prompt, input, |height| {
        window.size.height * heading_fraction - height / 2.0
    });
    // Match the tray's width and fit each line to it. A wrapped subtitle can cover the
    // opponent's phase stops, even when the heading itself clears the top of the window.
    let width = tray.width.max(size::BUTTON_WIDTH);
    let fit_line = |line: Element| line.width(width).fit(true);
    let bottom =
        (window.size.height * done_fraction).min(window.size.height - window.safe_area.bottom);
    let mut words = column()
        .align_items(Align::Center)
        .width(width)
        .child(fit_line(
            text(asks).style(title).text_align(TextAlign::Center),
        ))
        .children(subtitle(prompt, input.words, body.size).map(fit_line))
        .passes(true);
    words.anchor = Some(Anchor::Point(Vec2::new(center, top), Vec2::new(0.5, 0.0)));
    let mut buttons: Vec<&PromptButton> = bar_buttons(prompt).collect();
    buttons.sort_by_key(|b| b.id != ButtonId::Confirm);
    let mut actions = match buttons.as_slice() {
        [] => None,
        [only] => Some(dock_sized(action_button(only, input.words, true))),
        many => Some(
            row()
                .gap(space::M)
                .children(many.iter().map(|b| action_button(b, input.words, false))),
        ),
    };
    if let Some(bar) = &mut actions {
        bar.anchor = Some(Anchor::Point(Vec2::new(center, bottom), Vec2::splat(0.5)));
    }
    holder().name("prompt").child(words).children(actions)
}

pub(in crate::prompts) fn action_button(
    b: &PromptButton,
    words: &Words,
    force_primary: bool,
) -> Element {
    let widget = if force_primary || b.primary {
        primary
    } else {
        button
    };
    widget(&words.format(&b.label))
        .enabled(b.enabled)
        .on_press(Message::Button(b.id))
}

/// The desktop dock's primary action, its caption, and the optional Pass On control.
pub(super) fn dock_forward(
    forward: &PromptButton,
    pass_on: Option<&PromptButton>,
    input: &HudIn,
) -> Element {
    let pass_on_label = pass_on.map(|button| input.words.format(&button.label));
    turn_action(
        dock_sized(action_button(forward, input.words, true)),
        pass_on.zip(pass_on_label.as_deref()),
        &input.words.format(&forward.caption),
    )
    .children(
        pass_on
            .zip(pass_on_label.as_deref())
            .filter(|(button, _)| button.enabled)
            .map(|(_, label)| kit_ui::widgets::tooltip(label, label, input.data.flat.tooltip)),
    )
}

pub(super) fn candidate_button(
    b: &crate::prompts::candidates::CandidateButton,
    force_primary: bool,
) -> Element {
    let widget = if force_primary || b.primary {
        primary
    } else {
        button
    };
    widget(&b.label).on_press(b.message)
}

pub(super) fn candidate_dock(
    candidates: &[crate::prompts::candidates::CandidateButton],
    title: Option<Element>,
    subtitle: Option<Element>,
    controls: Option<super::Controls>,
    input: &HudIn,
) -> Element {
    let forward = candidates.iter().find(|b| b.primary);
    let others = candidates
        .iter()
        .filter(|b| !b.primary)
        .rev()
        .map(|b| super::dock_sized(candidate_button(b, false)));
    let dock =
        super::question::bar_column(input.profile)
            .children(title)
            .children(subtitle)
            .children(others)
            .children(controls.map(|controls| controls.element))
            .children(forward.map(|b| {
                super::turn_action(super::dock_sized(candidate_button(b, true)), None, "")
            }));
    super::question::scale_short_dock(dock, input.profile)
}

/// Crew and similar instructions stand between the creature rows, as they do during crew in
/// Arena (`RwKoGGUmw2k` at 23:07.5). Mana payment titles stay with Auto Pay in the dock. Project
/// the table's middle with the same camera that places the cards.
pub(super) fn payment(prompt: &PromptView, asks: &str, input: &HudIn) -> Option<Element> {
    let mut heading = (!prompt.is(Purpose::Mana))
        .then_some(input.profile.data().hud.heading)
        .flatten()?;
    let (window, layout) = (input.window, input.profile.layout());
    let camera = layout.fit(window);
    let height = window.size.height - window.safe_area.top - window.safe_area.bottom;
    heading.line = (camera.to_screen(Vec3::ZERO).y - window.safe_area.top) / height;
    let right = layout
        .stack_reservation(&camera)
        .map(|(left, _)| left.x - space::M);
    Some(line(asks, prompt, input, heading, right))
}

/// Replicate, multikicker and variable counter payments put the stepper under the stack
/// and keep Cancel in the action dock (`yvNZVakbnrQ 54:31.5`, `Ho50lkx10Zc 14:48.0`).
fn number(
    prompt: &PromptView,
    asks: &str,
    input: &HudIn,
    controls: Controls,
    heading: Heading,
) -> Element {
    let layout = input.profile.layout();
    let stack = layout.stack_reservation(&layout.fit(input.window));
    let mut dock = captioned_dock().children(
        bar_buttons(prompt)
            .filter(|button| button.id != ButtonId::Confirm)
            .map(|button| dock_sized(action_button(button, input.words, false))),
    );
    let corner = dock_corner(input);
    dock.anchor = Some(Anchor::Point(corner, Vec2::ONE));
    let mut stepper = controls.element;
    let at = stack.map_or(corner - Vec2::Y * size::BUTTON_HEIGHT, |(_, foot)| {
        Vec2::new(
            foot.x,
            (foot.y + space::S + controls.size.1).min(corner.y - size::BUTTON_HEIGHT - space::S),
        )
    });
    stepper.anchor = Some(Anchor::Point(at, Vec2::ONE));
    holder()
        .name("prompt")
        .child(line(asks, prompt, input, heading, None))
        .child(stepper)
        .children((!dock.children.is_empty()).then_some(dock))
}

/// Whether every card `prompt` marks lies in the viewer's own hand, with at least one marked,
/// while it holds no cards up. Priority marks the cards the player may play, and the cards put
/// on the bottom after a mulligan and those an opening hand acts with are picked on the
/// opening's own screen, so none of these counts.
pub(super) fn picks_in_hand(prompt: &PromptView, view: &PlayerView) -> bool {
    let ShapeBody::Pick { tray, .. } = &prompt.body else {
        return false;
    };
    if !tray.is_empty()
        || prompt.marks.is_empty()
        || prompt.is(Purpose::Priority)
        || prompt.is(Purpose::PutOnBottom)
        || prompt.is(Purpose::OpeningHand)
    {
        return false;
    }
    prompt.marks.iter().all(|marked| {
        matches!(marked.on, Subject::Object { slot } if view.objects.iter().any(|o| {
            o.slot == slot && o.zone == ZoneName::Hand && o.owner == Side::YOU
        }))
    })
}

/// Prompt bar with a centered table heading and bottom-right button dock (Submit or primary at
/// the foot, other buttons stacked above it).
pub(super) fn bar(
    prompt: &PromptView,
    asks: &str,
    input: &HudIn,
    controls: Option<Controls>,
    heading: Heading,
) -> Element {
    if crate::prompts::number::inline_confirm(prompt).is_some()
        && let Some(controls) = controls
    {
        return number(prompt, asks, input, controls, heading);
    }
    let buttons: Vec<&PromptButton> = bar_buttons(prompt).collect();
    let foot = buttons
        .iter()
        .copied()
        .find(|b| b.id == ButtonId::Confirm)
        .or_else(|| buttons.iter().copied().find(|b| b.primary));
    let face = |b: &PromptButton| dock_sized(action_button(b, input.words, false));
    let others: Vec<Element> = buttons
        .iter()
        .copied()
        .filter(|b| foot.is_none_or(|f| f.id != b.id))
        .rev()
        .map(face)
        .collect();
    let mut dock = captioned_dock()
        .children(others)
        .children(controls.map(|controls| controls.element))
        .children(foot.map(|foot| {
            let caption = input.words.format(&foot.caption);
            turn_action(face(foot), None, &caption)
        }));
    dock.anchor = Some(Anchor::Point(dock_corner(input), Vec2::ONE));
    holder()
        .name("prompt")
        .children((!asks.is_empty()).then(|| line(asks, prompt, input, heading, None)))
        .child(dock)
}

fn dock_corner(input: &HudIn) -> Vec2 {
    input.profile.slot(SlotName::PromptBar).map_or_else(
        || {
            Vec2::new(
                input.window.size.width - input.window.safe_area.right - DOCK_RIGHT,
                input.window.size.height - input.window.safe_area.bottom - DOCK_BOTTOM,
            )
        },
        |s| Vec2::new(s.rect.x + s.rect.width, s.rect.y + s.rect.height),
    )
}

/// The heading: what the prompt asks, `asks`, centred on the line across the middle of the
/// table, over a soft dark band, with the prompt's subtitle under it where it has one. It lets
/// the pointer through, so it never covers a card the prompt picks.
fn line(
    asks: &str,
    prompt: &PromptView,
    input: &HudIn,
    heading: Heading,
    right: Option<f32>,
) -> Element {
    let window = input.profile.window();
    let safe_left = window.safe_area.left;
    let top = window.safe_area.top;
    let (width, height) = (
        window.size.width - safe_left - window.safe_area.right,
        window.size.height - top - window.safe_area.bottom,
    );
    let safe_right = safe_left + width;
    let style = TypeStyle {
        size: heading.text * height,
        ..type_style::TITLE
    };
    let band_y = top + heading.line * height;
    let log_right = input.log_open.then(|| {
        let shared = input.view.is_some_and(|view| view.shared.is_some());
        match crate::hud::log::Layout::for_table(input.profile, input.window, true, shared) {
            Some(crate::hud::log::Layout::Column { panel, .. }) => {
                let half =
                    (heading.band * height / 2.0).max(style.size * style.line_height) + space::S;
                (panel.y < band_y + half && panel.y + panel.height > band_y - half)
                    .then_some(panel.x + panel.width + space::M)
            }
            _ => None,
        }
    });
    let left = log_right
        .flatten()
        .map_or(safe_left, |edge| safe_left.max(edge))
        .min(safe_right - size::BUTTON_WIDTH.min(width));
    let right = right
        .unwrap_or(safe_right)
        .clamp(left + size::BUTTON_WIDTH.min(safe_right - left), safe_right);
    let band_width = (heading.width * width).min((right - left).max(0.0));
    let centre = (safe_left + width / 2.0).clamp(left + band_width / 2.0, right - band_width / 2.0);
    let words = text(asks)
        .style(style)
        .color(color::QUESTION_TITLE)
        .text_align(TextAlign::Center)
        .drop_shadow(shadow::QUESTION_TITLE.to_vec())
        .passes(true);
    let below = subtitle(
        prompt,
        input.words,
        style.size * type_style::BODY.size / type_style::TITLE.size,
    );
    let mut band = column()
        .name("prompt heading")
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .width(band_width)
        .min_height(heading.band * height)
        // The band's fade reaches zero at its edge, so pad it past the text. Without the padding
        // a heading that wraps to two lines (the legend rule prompt) sits where the band is
        // already thin, and its words show over the bare table.
        .padding(style.size)
        .background_image(vec![gradient::PROMPT_HEADING_BAND])
        .child(words)
        .children(below)
        .passes(true);
    band.anchor = Some(Anchor::Point(Vec2::new(centre, band_y), Vec2::splat(0.5)));
    band
}

/// The highest point of the opponent's orb HUD (phase stops or life total), which a desktop
/// browser or reveal heading must stay above.
fn opponent_hud_top(input: &HudIn) -> f32 {
    let face_y = face_centre(Side::OPPONENT, input.profile).y;
    let stops_top = face_y - size::STEP - size::STEP_ROW_GAP / 2.0;
    let life = input.profile.data().play.life.text.style();
    let life_top = face_y - life.size * life.line_height * input.font_scale / 2.0;
    stops_top.min(life_top)
}

/// Places a desktop browser or reveal heading above `opponent_hud_top`, scaling its title and
/// subtitle together when `font_scale` makes them taller than the strip above the opponent HUD.
pub(in crate::prompts) fn fit_heading_above_opponent(
    prompt: &PromptView,
    input: &HudIn,
    preferred_top: impl FnOnce(f32) -> f32,
) -> (f32, TypeStyle, TypeStyle) {
    let mut title = type_style::TITLE;
    let mut body = type_style::BODY;
    let heading_height = (title.size * title.line_height
        + if prompt.subtitle.is_empty() {
            0.0
        } else {
            body.size * body.line_height
        })
        * input.font_scale;
    let min_top = input.window.safe_area.top + space::S;
    let ceiling = opponent_hud_top(input) - space::S;
    let mut top = preferred_top(heading_height).max(min_top);
    if top + heading_height > ceiling {
        top = (ceiling - heading_height).max(min_top);
        let scale = ((ceiling - top) / heading_height).clamp(f32::EPSILON, 1.0);
        title.size *= scale;
        body.size *= scale;
    }
    (top, title, body)
}

/// The desktop reveal browser puts its heading above the fan and its actions below it
/// (`krskVfn2v5Q` 23:46.5, `FGsR_FGChOU` 37:08.0).
pub(super) fn reveal_bar(prompt: &PromptView, asks: &str, input: &HudIn) -> Element {
    let (top, title, body) =
        fit_heading_above_opponent(prompt, input, |_| input.window.safe_area.top + space::L);
    let heading = column()
        .align_items(Align::Center)
        .child(text(asks).style(title).passes(true))
        .children(subtitle(prompt, input.words, body.size));
    let actions = row()
        .gap(space::M)
        .children(bar_buttons(prompt).map(|b| action_button(b, input.words, false)));
    let stops_bottom =
        face_centre(Side::YOU, input.profile).y + size::STEP + size::STEP_ROW_GAP / 2.0;
    let sections = centered_sections(
        input.window.size,
        (top, stops_bottom + space::S),
        heading,
        actions,
    );
    // The prompt inserts its shade into this holder. Leave the shade below the HUD.
    holder()
        .name("prompt")
        .children(sections.map(|mut section| {
            section.layer_depth = LayerDepth::AboveCards;
            section
        }))
}

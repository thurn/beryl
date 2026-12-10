//! Adapts the spell's modes and the profile's chooser space to the card chooser.

use kit_base::data::profiles::SlotName;
use kit_base::geometry::Rect;
use kit_base::pose::Curve;
use kit_base::tokens::{ratio, size, space, type_style};
use kit_ui::element::{Align, Element, Justify, Shown, Timing, column, row};
use kit_ui::input::FaceSize;
use kit_ui::widgets::{
    button,
    card_chooser::{Choice, Grid, Panel},
};
use vellum_protocol::prompt::{ButtonId, PromptView};
use vellum_protocol::protocol::Side;

use super::{Message, PromptSlots};
use crate::hud::HudIn;
use crate::hud::placement_scene::PlacementScene;
use crate::prompts::{bar_buttons, modal_selection, mode};

pub(super) fn view(
    prompt: &PromptView,
    asks: &str,
    slots: Option<&PromptSlots<'_>>,
    input: &HudIn<'_>,
) -> Element {
    let panel = panel(slots, input);
    let words = input.words;
    let choices = if let Some(selection) = modal_selection(prompt) {
        let labels: Vec<String> = (selection.options.iter())
            .map(|option| words.format(&option.label))
            .collect();
        let choices: Vec<_> = selection
            .options
            .iter()
            .zip(&labels)
            .zip(&selection.picked)
            .zip(mode::modal_faces(prompt, selection, input))
            .map(|(((option, label), picked), face)| {
                (
                    Choice {
                        label,
                        face: face.map(|face| Shown::Face(face, FaceSize::Full)),
                        enabled: option.candidate.is_some(),
                        badge: option.additional_cost.as_deref(),
                        selected: option.additional_cost.is_some() && *picked != 0,
                    },
                    option
                        .candidate
                        .map(|index| Message::Button(ButtonId::Option { index })),
                )
            })
            .collect();
        let actions = prompt
            .buttons
            .iter()
            .filter(|action| matches!(action.id, ButtonId::Confirm | ButtonId::Cancel))
            .map(|action| {
                slots.map_or_else(
                    || super::super::heading::action_button(action, words, false),
                    |slots| slots.button(action),
                )
            });
        let tray = input.profile.tray();
        let hover = if input.profile.data().table.banded.is_some() {
            1.0
        } else {
            ratio::WAY_HOVER_SCALE
        };
        let grid = Grid {
            aspect: tray.card.height / tray.card.width,
            min_width: input.profile.data().checks.target_points,
            max_width: tray.most,
            hover: (
                hover,
                Timing::new(input.data.flat.way_hover_ms, 0.0, Curve::EASE),
            ),
        };
        let picks = (prompt.count.unwrap_or(1) > 1).then_some(selection.picked.as_slice());
        // Choices without a face, such as a dungeon's rooms, are only words. A card-shaped
        // tile on a short phone window shrinks to the 40-point press target, too narrow for a
        // room's line, so the phone lists them as the text chooser does, each as wide as its
        // column and as tall as its words.
        let actions: Vec<Element> = actions.collect();
        if let Some(slots) = slots.filter(|_| {
            picks.is_none()
                && choices
                    .iter()
                    .all(|(choice, _)| choice.face.is_none() && choice.badge.is_none())
        }) {
            let lines = panel.text_choices(choices.iter().map(|(choice, action)| {
                let mut line = slots.sized(button(choice.label).enabled(choice.enabled));
                if let Some(action) = action {
                    line = line.on_press(*action);
                }
                (line, choice.label, choice.enabled)
            }));
            return panel.view(
                asks,
                &words.format(&prompt.subtitle),
                column()
                    .gap(panel.gap)
                    .align_items(Align::Stretch)
                    .min_height(0.0)
                    .shrink(1.0)
                    .child(lines)
                    .children((!actions.is_empty()).then(|| {
                        row()
                            .gap(panel.gap)
                            .justify_content(Justify::Center)
                            .children(actions)
                    })),
            );
        }
        panel.face_choices(&choices, picks, grid, actions)
    } else {
        let slots = slots.expect("the original text chooser uses a compact profile");
        let labels: Vec<String> = bar_buttons(prompt)
            .map(|b| words.format(&b.label))
            .collect();
        panel.text_choices(
            (bar_buttons(prompt).zip(&labels))
                .map(|(b, label)| (slots.button(b), label.as_str(), b.enabled)),
        )
    };
    panel.view(asks, &words.format(&prompt.subtitle), choices)
}

fn panel(slots: Option<&PromptSlots<'_>>, input: &HudIn<'_>) -> Panel {
    let window = input.window.size;
    let landscape = window.width > window.height;
    let Some(slots) = slots else {
        let tray = input.profile.tray();
        let (mut area, scale) = tray.on_window(window);
        area.height += size::BUTTON_HEIGHT;
        if let Some(steps) = crate::hud::steps::bounds(Side::YOU, input.profile) {
            area.height = area.height.min((steps.y - space::S - area.y).max(0.0));
        }
        area = crate::prompts::clear_of_log(area, input.log_panel);
        return Panel {
            area,
            landscape,
            gap: tray.gap * scale,
            title_size: type_style::TITLE.size,
            subtitle_size: None,
            font_scale: input.font_scale,
            button_height: size::BUTTON_HEIGHT,
        };
    };
    let gap = slots.metrics.gap;
    let area = slots.clearance;
    // The phone's Phase button sits at the top edge of the play area. At enlarged font scales,
    // use the full vertical room below the opponent's strip/orb and keep the panel left of Phase.
    let phase = input.profile.slot(SlotName::PhaseIcon);
    let enlarged = input.font_scale > 1.0 && !landscape;
    let opponent_bottom = input
        .profile
        .slot(SlotName::PlayerOpponent)
        .map_or(area.y, |opponent| {
            let strip = opponent.rect.y + opponent.rect.height;
            let orb = crate::hud::players::face_centre(Side::OPPONENT, input.profile).y
                + kit_ui::widgets::card_chooser::line_height(
                    input.profile.data().play.life.text.style(),
                ) / 2.0;
            strip.max(orb)
        });
    let top = if enlarged {
        area.y.max(opponent_bottom)
    } else {
        phase.map_or(area.y, |phase| area.y.max(phase.rect.y + phase.rect.height))
    } + gap;
    let bottom = slots
        .scene
        .and_then(PlacementScene::viewer_controls_bounds)
        .map_or(area.y + area.height, |orb| orb.y.min(area.y + area.height))
        - gap;
    let (start, end) = if landscape {
        slots.middle_room()
    } else {
        (area.x, area.x + area.width)
    };
    let left = start.max(area.x + gap);
    let mut right = end.min(area.x + area.width - gap);
    if enlarged && let Some(phase) = phase {
        right = right.min(phase.rect.x - gap);
    }
    let width = if landscape {
        right - left
    } else {
        (right - left).min(size::DOCK_MAX_WIDTH)
    };
    let subtitle_size = enlarged.then(|| {
        (type_style::BODY.size * slots.metrics.pill_text / type_style::TITLE.size)
            .max(slots.text_points)
    });
    Panel {
        area: Rect {
            x: f32::midpoint(left, right) - width / 2.0,
            y: top,
            width,
            height: (bottom - top).max(0.0),
        },
        landscape,
        gap,
        title_size: slots.metrics.pill_text,
        subtitle_size,
        font_scale: input.font_scale,
        button_height: slots.dock.height,
    }
}

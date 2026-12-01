//! A prompt that picks cards in the viewer's hand, on the desktop: what it asks is written across
//! the middle of the table and its buttons stand in the dock in the window's bottom right corner,
//! as Arena lays out "Put an artifact, creature, enchantment, or land card onto the battlefield?"
//! and "Discard a card." (`3SEgIYXJgdQ 40:41.5`, `sybcO8S7x6A 26:34.5`, `nBj2ikeYCtk 17:02.5`,
//! `5UHzpVvUkfI 41:56.5`, `3sEoP_s4DQE 39:01.5`). The hand stays where it is, so nothing of the
//! prompt stands over a card the player may pick.

use beryl_protocol::PlayerView;
use beryl_protocol::prompt::{ButtonId, PromptButton, PromptView, Purpose, ShapeBody};
use beryl_protocol::protocol::{Side, ZoneName};
use beryl_protocol::script::Subject;
use glam::{Vec2, Vec3};

use super::Message;
use super::view::{Controls, captioned_dock, dock_sized, subtitle, turn_action};
use crate::hud::HudIn;
use crate::prompts::bar_buttons;
use game_table::profiles::Profile;
use kit_base::data::profiles::{Heading, SlotName};
use kit_base::tokens::{color, gradient, shadow, size, space, type_style};
use kit_text::text::TypeStyle;
use kit_ui::element::{Align, Anchor, Element, Justify, TextAlign, column, holder, row, text};
use kit_ui::layout::{DOCK_BOTTOM, DOCK_RIGHT};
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
    let top = (window.size.height * heading_fraction).max(window.safe_area.top);
    let bottom =
        (window.size.height * done_fraction).min(window.size.height - window.safe_area.bottom);
    let mut words = column()
        .align_items(Align::Center)
        .width(tray.width.max(size::BUTTON_WIDTH))
        .child(
            text(asks)
                .style(type_style::TITLE)
                .text_align(TextAlign::Center),
        )
        .children(subtitle(prompt, type_style::BODY.size))
        .passes(true);
    words.anchor = Some(Anchor::Point(Vec2::new(center, top), Vec2::splat(0.5)));
    let mut buttons: Vec<&PromptButton> = bar_buttons(prompt).collect();
    buttons.sort_by_key(|b| b.id != ButtonId::Confirm);
    let mut actions = match buttons.as_slice() {
        [] => None,
        [only] => Some(dock_sized(action_button(only, true))),
        many => Some(
            row()
                .gap(space::M)
                .children(many.iter().map(|b| action_button(b, false))),
        ),
    };
    if let Some(bar) = &mut actions {
        bar.anchor = Some(Anchor::Point(Vec2::new(center, bottom), Vec2::splat(0.5)));
    }
    holder().name("prompt").child(words).children(actions)
}

pub(super) fn action_button(b: &PromptButton, force_primary: bool) -> Element {
    let widget = if force_primary || b.primary {
        primary
    } else {
        button
    };
    widget(&b.label)
        .enabled(b.enabled)
        .on_press(Message::Button(b.id))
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
    Some(line(asks, prompt, input.profile, heading, right))
}

/// Whether every card `prompt` marks lies in the viewer's own hand, with at least one marked,
/// while it holds no cards up. Priority marks the cards the player may play, and the cards put
/// on the bottom after a mulligan are picked on the opening's own screen, so neither counts.
pub(super) fn picks_in_hand(prompt: &PromptView, view: &PlayerView) -> bool {
    let ShapeBody::Pick { tray, .. } = &prompt.body else {
        return false;
    };
    if !tray.is_empty()
        || prompt.marks.is_empty()
        || prompt.is(Purpose::Priority)
        || prompt.is(Purpose::PutOnBottom)
    {
        return false;
    }
    prompt.marks.iter().all(|marked| {
        matches!(marked.on, Subject::Object { slot } if view.objects.iter().any(|o| {
            o.slot == slot && o.zone == ZoneName::Hand && o.owner == Side::You
        }))
    })
}

/// The prompt bar for a prompt that picks in the hand: the heading with what it asks, `asks`,
/// and the dock with its buttons. Submit stands at the dock's foot, where Arena's stands, and
/// each other button over it, the first lowest; each wears the face the session gives it, so a
/// Decline put forward while Submit can't be pressed stands out over it, as Arena's does.
pub(super) fn bar(
    prompt: &PromptView,
    asks: &str,
    input: &HudIn,
    controls: Option<Controls>,
    heading: Heading,
) -> Element {
    let buttons: Vec<&PromptButton> = bar_buttons(prompt).collect();
    let foot = buttons
        .iter()
        .copied()
        .find(|b| b.id == ButtonId::Confirm)
        .or_else(|| buttons.iter().copied().find(|b| b.primary));
    let face = |b: &PromptButton| dock_sized(action_button(b, false));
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
        .children(foot.map(|foot| turn_action(face(foot), None, &foot.caption)));
    let corner = input.profile.slot(SlotName::PromptBar).map_or_else(
        || {
            Vec2::new(
                input.window.size.width - input.window.safe_area.right - DOCK_RIGHT,
                input.window.size.height - input.window.safe_area.bottom - DOCK_BOTTOM,
            )
        },
        |s| Vec2::new(s.rect.x + s.rect.width, s.rect.y + s.rect.height),
    );
    dock.anchor = Some(Anchor::Point(corner, Vec2::ONE));
    holder()
        .name("prompt")
        .children((!asks.is_empty()).then(|| line(asks, prompt, input.profile, heading, None)))
        .child(dock)
}

/// The heading: what the prompt asks, `asks`, centred on the line across the middle of the
/// table, over a soft dark band, with the prompt's subtitle under it where it has one. It lets
/// the pointer through, so it never covers a card the prompt picks.
fn line(
    asks: &str,
    prompt: &PromptView,
    profile: Profile,
    heading: Heading,
    right: Option<f32>,
) -> Element {
    let window = profile.window();
    let left = window.safe_area.left;
    let top = window.safe_area.top;
    let (width, height) = (
        window.size.width - left - window.safe_area.right,
        window.size.height - top - window.safe_area.bottom,
    );
    let style = TypeStyle {
        size: heading.text * height,
        ..type_style::TITLE
    };
    let right = right
        .unwrap_or(left + width)
        .clamp(left + size::BUTTON_WIDTH.min(width), left + width);
    let band_width = (heading.width * width).min((right - left).max(0.0));
    let centre = (left + width / 2.0).min(right - band_width / 2.0);
    let words = text(asks)
        .style(style)
        .color(color::QUESTION_TITLE)
        .text_align(TextAlign::Center)
        .drop_shadow(shadow::QUESTION_TITLE.to_vec())
        .passes(true);
    let below = subtitle(
        prompt,
        style.size * type_style::BODY.size / type_style::TITLE.size,
    );
    let mut band = column()
        .name("prompt heading")
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .width(band_width)
        .min_height(heading.band * height)
        .background_image(vec![gradient::PROMPT_HEADING_BAND])
        .child(words)
        .children(below)
        .passes(true);
    band.anchor = Some(Anchor::Point(
        Vec2::new(centre, top + heading.line * height),
        Vec2::splat(0.5),
    ));
    band
}

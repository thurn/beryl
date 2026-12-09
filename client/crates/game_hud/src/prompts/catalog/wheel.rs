//! The mana catalog presents its entries in a ring of color buttons.

use glam::Vec2;
use kit_base::data::profiles::SlotName;
use kit_base::paint::Filter;
use kit_base::tokens::{color, ratio, size, space, type_style};
use kit_frame::frame::Role;
use kit_ui::element::{Align, Anchor, Element, Justify, LayerDepth, TextAlign, column, row, text};
use kit_ui::widgets::{self, choice_wheel};
use vellum_protocol::prompt::{Click, ManaSelection, PromptButton};
use vellum_protocol::protocol::Mana;

use super::Catalog;
use crate::hud::HudIn;

const COLORS: [Mana; 5] = [Mana::White, Mana::Blue, Mana::Black, Mana::Red, Mana::Green];

pub(super) fn view(mana: &ManaSelection, decline: Option<&PromptButton>, input: &HudIn) -> Element {
    let slot = input
        .profile
        .slot(SlotName::PromptWheel)
        .expect("each profile places the mana wheel")
        .rect;
    let button = input
        .profile
        .data()
        .checks
        .target_points
        .max(size::MANA_WHEEL_BUTTON);
    let colorless = mana.choices.contains(&Mana::Colorless);
    // Leave room between the rectangular press targets as well as between the round faces.
    let radius = button
        * if colorless {
            ratio::MANA_WHEEL_RADIUS_WITH_COLORLESS
        } else {
            ratio::MANA_WHEEL_RADIUS
        };
    let hub = if colorless {
        (choice(mana, Mana::Colorless), button)
    } else {
        (
            column()
                .name("Mana wheel center")
                .background(color::ENTRY)
                .border((color::METAL, 1.0))
                .passes(true),
            button / 2.0,
        )
    };
    let ring = choice_wheel(
        "Mana colors",
        button,
        radius,
        COLORS.into_iter().map(|kind| choice(mana, kind)),
        hub,
    );
    let mut panel = column()
        .name("Mana wheel")
        .gap(space::S)
        .align_items(Align::Center);
    panel.style.width = ring.style.width;
    if let Some(remaining) = mana.remaining {
        panel.children.push(progress(&mana.picked, remaining));
    }
    panel.children.push(ring);
    if let Some(decline) = decline {
        panel.children.push(
            widgets::button(&input.words.format(&decline.label))
                .enabled(decline.enabled)
                .on_press(Catalog::message(Click::Button { button: decline.id })),
        );
    }
    panel.anchor = Some(Anchor::Point(
        Vec2::new(slot.x + slot.width / 2.0, slot.y + slot.height / 2.0),
        Vec2::splat(0.5),
    ));
    panel.layer_depth = LayerDepth::AboveCards;
    panel
}

fn choice(mana: &ManaSelection, kind: Mana) -> Element {
    let (name, glyph) = words(kind);
    let index = mana
        .choices
        .iter()
        .position(|&choice| choice == kind)
        .and_then(|index| u16::try_from(index).ok());
    let mut button = Element::new(Role::Button)
        .name(name)
        .justify_content(Justify::Center)
        .align_items(Align::Center)
        .background(color::ENTRY)
        .border((color::ENTRY_RIM, 1.0))
        .child(symbol(glyph, type_style::POOL.size))
        .enabled(index.is_some());
    if let Some(index) = index {
        button.style.hover_filter = Some(Filter::Brightness(ratio::MANA_WHEEL_HOVER_BRIGHTNESS));
        button = button.on_press(Catalog::message(Click::Entry { index }));
    } else {
        button = button.opacity(ratio::MANA_WHEEL_DISABLED_OPACITY);
    }
    button
}

fn progress(picked: &[Mana], remaining: u8) -> Element {
    let slots = picked.len() + usize::from(remaining);
    let mut progress = row().name("Mana choices").gap(space::S).passes(true);
    if slots > COLORS.len() {
        return progress.child(text(&format!("? × {remaining}")).style(type_style::POOL));
    }
    for index in 0..slots {
        let glyph = picked.get(index).map_or("?", |&mana| words(mana).1);
        progress.children.push(
            column()
                .width(size::MANA_WHEEL_PROGRESS)
                .height(size::MANA_WHEEL_PROGRESS)
                .radius(size::MANA_WHEEL_PROGRESS / 2.0)
                .background(color::SURFACE)
                .border((color::METAL, 1.0))
                .justify_content(Justify::Center)
                .align_items(Align::Center)
                .child(symbol(glyph, size::MANA_WHEEL_PROGRESS_SYMBOL)),
        );
    }
    progress
}

fn symbol(glyph: &str, size: f32) -> Element {
    text(glyph)
        .style(kit_text::text::TypeStyle {
            size,
            ..type_style::POOL
        })
        .text_align(TextAlign::Center)
        .passes(true)
}

fn words(mana: Mana) -> (&'static str, &'static str) {
    match mana {
        Mana::White => ("White", "{W}"),
        Mana::Blue => ("Blue", "{U}"),
        Mana::Black => ("Black", "{B}"),
        Mana::Red => ("Red", "{R}"),
        Mana::Green => ("Green", "{G}"),
        Mana::Colorless => ("Colorless", "{C}"),
    }
}

//! Controls for a menu card. The owner supplies the same typed actions and
//! field state it uses on other screens. Only the presentation changes.

use super::Card;
use crate::element::{Align, Element, Justify, Position, Shown, TextAlign, column, row, text};
use crate::widgets::{FieldState, IconId, field, icon_button, icons};
use kit_base::paint::MenuSurface;
use kit_base::tokens::{color, gradient, ratio, shadow, size, space, type_style};
use kit_frame::frame::Role;

/// A section moves as a group under Tab and shoulder navigation.
#[must_use]
pub fn section(icon: IconId, title: &str) -> Element {
    let mut mark = Element::new(Role::Icon)
        .width(size::AMETHYST_CHECK)
        .height(size::AMETHYST_CHECK)
        .shrink(0.0)
        .color(color::AMETHYST_HEADING);
    mark.shows = Some(Shown::Icon(icon, icons::atlas_size(icon)));
    let heading = row()
        .align_items(Align::Center)
        .gap(space::M)
        .min_height(size::AMETHYST_ROW)
        .child(mark)
        .child(
            text(title)
                .fit(true)
                .min_width(0.0)
                .style(type_style::AMETHYST_SECTION)
                .color(color::AMETHYST_HEADING),
        )
        .child(
            row()
                .grow(1.0)
                .height(size::AMETHYST_HAIRLINE)
                .background_image(vec![gradient::AMETHYST_RULE]),
        );
    let mut group = column()
        .name(title)
        .gap(space::S)
        .shrink(0.0)
        .child(heading);
    group.role = Role::Custom("section");
    group
}

/// Keeps the explanation and its button outside the action that toggles the setting.
#[must_use]
pub fn with_help(
    control: Element,
    info: Element,
    explanation: Option<&str>,
    stacked: bool,
) -> Element {
    let line = if stacked {
        column()
            .gap(space::S)
            .child(control)
            .child(info.align_self(Align::End))
    } else {
        row()
            .align_items(Align::Center)
            .gap(space::S)
            .child(control.min_width(0.0).grow(1.0).basis(0.0))
            .child(info)
    };
    setting().child(line).children(explanation.map(|words| {
        text(words)
            .style(type_style::AMETHYST_HELP)
            .color(color::AMETHYST_HEADING)
    }))
}

pub(super) fn setting() -> Element {
    let mut group = column().shrink(0.0);
    group.role = Role::Custom("setting");
    group
}

pub(super) fn label(name: &str) -> Element {
    text(name)
        .style(type_style::AMETHYST_LABEL)
        .color(color::AMETHYST_TEXT)
        .min_width(0.0)
}

/// Give the glyph a target of its own even when it sits beside another action.
#[must_use]
pub fn icon(id: IconId, name: &str) -> Element {
    icon_button(id, name)
        .surface(MenuSurface::Button)
        .background(color::AMETHYST_FIELD)
        .box_shadow(shadow::AMETHYST_FACE.to_vec())
        .color(color::AMETHYST_HEADING)
}

#[must_use]
pub fn info(name: &str, expanded: bool) -> Element {
    icon(icons::INFO, name).selected(expanded)
}

/// The bundled typefaces lack a check glyph. Two diagonal strokes form one
/// mark so an option and a checkbox can show the same saved value.
pub(super) fn mark() -> Element {
    let short = size::AMETHYST_CHECK * ratio::QUARTER;
    let stroke = |side, ink| row().width(side).height(side).background_image(vec![ink]);
    row()
        .name("mark")
        .align_items(Align::End)
        .shrink(0.0)
        .child(stroke(short, gradient::AMETHYST_FALL))
        .child(stroke(short * 2.0, gradient::AMETHYST_RISE).margin([
            0.0,
            0.0,
            0.0,
            -size::AMETHYST_HAIRLINE,
        ]))
}

#[must_use]
pub fn checkbox(name: &str, checked: bool) -> Element {
    toggle(name, checked, label(name).grow(1.0).basis(0.0))
}

fn toggle(name: &str, checked: bool, caption: Element) -> Element {
    let square = row()
        .width(size::AMETHYST_CHECK)
        .height(size::AMETHYST_CHECK)
        .shrink(0.0)
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .radius(space::S)
        .border((color::AMETHYST_SILVER, size::AMETHYST_HAIRLINE))
        .background(if checked {
            color::AMETHYST_SELECTION
        } else {
            color::AMETHYST_PANEL
        })
        .children(checked.then(mark));
    Element::new(Role::Toggle)
        .name(name)
        .selected(checked)
        .surface(MenuSurface::Button)
        .background(color::AMETHYST_FIELD)
        .radius(size::AMETHYST_FIELD_RADIUS)
        .padding(space::M)
        .gap(space::M)
        .shrink(0.0)
        .min_height(size::AMETHYST_ROW)
        .align_items(Align::Center)
        .justify_content(Justify::SpaceBetween)
        .child(caption)
        .child(square)
}

pub(super) fn chevron(open: bool) -> Element {
    let side = size::AMETHYST_CHECK * ratio::QUARTER;
    let mut strokes = [gradient::AMETHYST_FALL, gradient::AMETHYST_RISE];
    if open {
        strokes.reverse();
    }
    row()
        .name("arrow")
        .shrink(0.0)
        .width(side * 2.0)
        .height(side)
        .children(strokes.map(|ink| row().width(side).height(side).background_image(vec![ink])))
}

#[must_use]
pub fn disclosure(label: &str, open: bool) -> Element {
    field_face(Element::new(Role::Button).name(label))
        .surface(MenuSurface::Button)
        .min_height(size::AMETHYST_ROW)
        .selected(open)
        .child(self::label(label).fit(true).grow(1.0).basis(0.0))
        .child(chevron(open))
}

/// Keep device bindings legible without widening the neighboring column.
#[must_use]
pub fn binding(name: &str, value: &str, active: bool) -> Element {
    field_face(Element::new(Role::Button).name(name))
        .padding(space::S)
        .selected(active)
        .child(
            text(value)
                .style(type_style::AMETHYST_BINDING)
                .color(color::AMETHYST_TEXT)
                .text_align(TextAlign::Center)
                .min_width(0.0)
                .grow(1.0)
                .basis(0.0)
                .fit(true),
        )
}

pub(super) fn field_face(element: Element) -> Element {
    element
        .surface(MenuSurface::Field)
        .min_height(size::AMETHYST_TARGET)
        .radius(size::AMETHYST_FIELD_RADIUS)
        .border((color::AMETHYST_SILVER, size::AMETHYST_HAIRLINE))
        .background(color::AMETHYST_FIELD)
        .color(color::AMETHYST_TEXT)
        .padding(space::M)
        .gap(space::S)
        .align_items(Align::Center)
        .min_width(0.0)
        .shrink(0.0)
}

#[must_use]
pub fn text_field(name: &str, state: &FieldState) -> Element {
    let edit = field_face(field(name, state)).style(type_style::AMETHYST_VALUE);
    if state.text.is_empty() {
        edit.color(color::AMETHYST_SILVER)
    } else {
        edit
    }
}

impl Card {
    fn inset(self) -> f32 {
        (size::AMETHYST_TARGET * self.scale).max(space::L)
    }

    /// A scrollable page with room along the edge for the thumb and focus ring.
    #[must_use]
    pub fn body(self) -> Element {
        let inset = self.inset();
        let mut body = column().gap(space::S);
        body.style.padding = [space::M, inset, space::M, inset];
        body
    }

    #[must_use]
    pub fn footer(self, actions: impl IntoIterator<Item = Element>) -> Element {
        let mut footer = column().gap(space::M).children(actions);
        footer.style.padding = [space::M, self.inset(), space::L, self.inset()];
        footer
    }

    /// Keep a column for info buttons so adjacent controls share their right edge.
    #[must_use]
    pub fn without_info(self, control: Element) -> Element {
        control.margin([0.0, self.width - self.beside_info().width, 0.0, 0.0])
    }

    /// A field and its popup need the same width when an info button shares the row.
    #[must_use]
    pub fn beside_info(self) -> Self {
        Self {
            width: self.width - size::ICON_BUTTON - space::S,
            ..self
        }
    }

    // On compact screens some rows have room for a second column only
    // without Help. Use one column for the field and popup in both cases.
    pub(super) fn stacked_fields(self) -> bool {
        self.compact || self.stacked()
    }

    pub(super) fn field_width(self) -> f32 {
        let width = self.width - 2.0 * (self.inset() + size::AMETHYST_HAIRLINE);
        if self.stacked_fields() {
            width
        } else {
            width * ratio::AMETHYST_FIELD_SHARE
        }
    }

    /// Whether two controls would be too narrow side by side in the body.
    #[must_use]
    pub fn stacked(self) -> bool {
        let room = self.width - 2.0 * (self.inset() + size::AMETHYST_HAIRLINE);
        room * ratio::AMETHYST_FIELD_SHARE < size::SLIDER_WIDTH
    }

    /// In a settings list, wrap long labels in the same column as dropdown labels.
    #[must_use]
    pub fn checkbox(self, name: &str, checked: bool) -> Element {
        if self.stacked_fields() {
            let mut caption = label(name).grow(1.0).basis(0.0);
            caption.style.text.size = type_style::AMETHYST_VALUE.size;
            return toggle(name, checked, caption)
                .padding(space::S)
                .gap(space::S);
        }
        let width = self.width - 2.0 * (self.inset() + size::AMETHYST_HAIRLINE);
        toggle(name, checked, label(name).width(width / 2.0))
    }

    /// Let translated labels wrap within their half of the row. When a
    /// full control will no longer fit, put it under the label.
    #[must_use]
    pub fn row(self, name: &str, control: Element) -> Element {
        let control = control.width(self.field_width());
        let line = if self.stacked_fields() {
            // An upward-opening popup must cover the entire line above its field.
            column()
                .gap(size::AMETHYST_POPUP_GAP)
                .child(label(name))
                .child(control)
        } else {
            row()
                .align_items(Align::Center)
                .gap(space::M)
                .child(label(name).grow(1.0).basis(0.0))
                .child(control)
        };
        setting()
            .min_height(size::AMETHYST_ROW)
            .justify_content(Justify::Center)
            .child(line)
    }

    /// The readout occupies a fixed column even as the number of digits changes.
    #[must_use]
    pub fn slider(
        self,
        name: &str,
        level: u8,
        readout: &str,
        action: crate::element::Action,
    ) -> Element {
        let width = self.field_width() - size::AMETHYST_READOUT - space::S;
        let track = size::AMETHYST_TRACK;
        let thumb = size::AMETHYST_THUMB;
        let height = size::AMETHYST_TARGET;
        let value = f32::from(level.min(100)) / ratio::PERCENT;
        let centre = (width - thumb) * value;
        let mut slider = Element::new(Role::Slider)
            .surface(MenuSurface::Field)
            .name(name)
            .width(width)
            .height(height)
            .shrink(0.0)
            .background(color::AMETHYST_PANEL)
            .radius(size::AMETHYST_FIELD_RADIUS)
            .align_items(Align::Center)
            .child(
                row()
                    .name("track")
                    .width(width)
                    .height(track)
                    .radius(track / 2.0)
                    .background(color::AMETHYST_FIELD)
                    .child(
                        row()
                            .name("fill")
                            .width(centre + thumb / 2.0)
                            .height(track)
                            .radius(track / 2.0)
                            .background(color::AMETHYST_GLOW),
                    ),
            )
            .child(
                row()
                    .name("thumb")
                    .position(Position::Absolute)
                    .inset([Some((height - thumb) / 2.0), None, None, Some(centre)])
                    .width(thumb)
                    .height(thumb)
                    .radius(thumb / 2.0)
                    .background(color::AMETHYST_TEXT),
            );
        slider.focus = true;
        slider.press = Some(action);
        row()
            .align_items(Align::Center)
            .gap(space::S)
            .child(slider)
            .child(
                text(readout)
                    .style(type_style::AMETHYST_VALUE)
                    .text_align(TextAlign::Center)
                    .color(color::AMETHYST_TEXT)
                    .width(size::AMETHYST_READOUT)
                    .fit(true),
            )
    }
}

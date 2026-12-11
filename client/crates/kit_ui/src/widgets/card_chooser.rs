//! Flat card choices, including the captions, selected copies and chooser controls.

use glam::Vec2;
use kit_base::geometry::Rect;
use kit_base::tokens::{color, ratio, shadow, size, space, type_style};
use kit_base::typography::TypeStyle;
use kit_frame::frame::Role;

use super::list;
use crate::element::{
    Align, Anchor, Direction, Element, Filter, Justify, LayerDepth, Shadow, Shown, TextAlign,
    Timing, column, row, text,
};

/// A face the player can choose, described without its action.
#[derive(Clone, Copy)]
pub struct Choice<'a> {
    pub label: &'a str,
    pub face: Option<Shown>,
    pub enabled: bool,
    pub badge: Option<&'a str>,
    pub selected: bool,
}

/// How much room a choice and its captions have, in logical points.
#[derive(Clone, Copy)]
pub struct Tile {
    pub width: f32,
    pub share: f32,
    pub aspect: f32,
    pub scale: f32,
    /// The interface font-scale multiplier (`1.0` at 100%), which makes caption lines taller
    /// than their type style says.
    pub text: f32,
    /// Height reserved for captions above each face, in unscaled points.
    pub upper: f32,
    /// The smallest type size, in points, that a caption shrinks to before it is cut with an
    /// ellipsis. `0.0` lets it shrink without limit.
    pub least: f32,
    pub hover: (f32, Timing),
}

#[must_use]
pub fn line_height(style: TypeStyle) -> f32 {
    style.size * style.line_height
}

/// A card button with optional two-line captions. Without captions, the option's label
/// goes below the face. An empty list leaves the face to speak for itself.
#[must_use]
pub fn card_button<'a>(
    choice: Choice<'_>,
    tile: Tile,
    captions: Option<impl Iterator<Item = (&'a str, String)>>,
) -> Element {
    let Choice {
        label,
        face,
        enabled,
        badge,
        selected,
    } = choice;
    let Tile {
        width,
        share,
        aspect,
        scale,
        text: text_scale,
        upper,
        least,
        hover,
    } = tile;
    let height = width * aspect;
    let face = face.map(|face| {
        let mut element = Element {
            shows: Some(face),
            ..Element::new(Role::Region)
        }
        .name("face")
        .width(width)
        .height(height)
        .radius(width * ratio::WAY_FACE_RADIUS)
        .parent_highlight_shadow(&shadow::WAY_HIGHLIGHT);
        if selected {
            element = element.border((color::GOLD, size::ORDER_ITEM_RING));
        }
        if !enabled {
            // The face stays opaque so the choice behind it cannot show through.
            return element.filter(vec![
                Filter::Grayscale(ratio::WAY_DISABLED_GRAYSCALE),
                Filter::Brightness(ratio::WAY_DISABLED_BRIGHTNESS),
            ]);
        }
        if hover.0 > 1.0 {
            element.style.scale_on_hover = Some(hover);
            element.style.scale_origin = Vec2::new(0.5, 0.0);
        }
        element
    });
    let caption_below = captions.is_none().then(|| {
        column()
            .align_items(Align::Center)
            .gap(space::M * scale)
            .child(Element::new(Role::Region).height(height * (hover.0 - 1.0)))
            // The row reserves two lines for the label, so a longer one is cut with an ellipsis
            // instead of growing the button over the prompt's heading.
            .child(
                caption_text(
                    label,
                    type_style::WAY_CAPTION,
                    share.max(width),
                    scale,
                    enabled,
                )
                .line_clamp(2),
            )
    });
    let caption_above = (upper > 0.0).then(|| {
        column()
            .min_height(upper * scale)
            .justify_content(Justify::End)
            .align_items(Align::Center)
            .children(captions.into_iter().flatten().map(|(heading, detail)| {
                let line = |words: &str, style| {
                    let mut label = caption_text(words, style, share, scale, enabled)
                        .min_height(line_height(style) * scale * text_scale);
                    label.style.fit = true;
                    label.style.fit_least = least;
                    label
                };
                column()
                    .align_items(Align::Center)
                    .children((!heading.is_empty()).then(|| line(heading, type_style::BODY)))
                    .child(line(&detail, type_style::WAY_CAPTION))
                    .child(Element::new(Role::Region).height(space::S * scale))
            }))
    });
    // A badge keeps to one line, shrinking to fit over its face, so that every face in a row
    // starts at the same height whatever its badge says, such as a dungeon room's name.
    let badge = badge.map(|label| {
        let mut badge = caption_text(label, type_style::WAY_CAPTION, share, scale, enabled)
            .padding(space::S)
            .background(color::PANEL)
            .radius(type_style::WAY_CAPTION.size);
        badge.style.fit = true;
        badge
    });
    let mut button = Element::new(Role::Button);
    button.style.direction = Direction::Column;
    button
        .name(label)
        .background([0; 4])
        .border(([0; 4], 0.0))
        .align_items(Align::Center)
        .children(caption_above)
        .children(badge)
        .children(face)
        .children(caption_below)
        .enabled(enabled)
}

fn caption_text(words: &str, style: TypeStyle, share: f32, scale: f32, enabled: bool) -> Element {
    let shadows = shadow::WAY_CAPTION
        .into_iter()
        .map(|shadow| Shadow {
            y: shadow.y * scale,
            blur: shadow.blur * scale,
            ..shadow
        })
        .collect();
    text(words)
        .style(TypeStyle {
            size: style.size * scale,
            ..style
        })
        .text_align(TextAlign::Center)
        .drop_shadow(shadows)
        .max_width(share)
        .color(if enabled {
            color::TEXT
        } else {
            color::WAY_DISABLED_INK
        })
}

/// The space, text sizes and action height for a panel of choices.
#[derive(Clone, Copy)]
pub struct Panel {
    pub area: Rect,
    pub gap: f32,
    pub title_size: f32,
    pub subtitle_size: Option<f32>,
    pub font_scale: f32,
    pub button_height: f32,
    pub landscape: bool,
}

impl Panel {
    fn subtitle_size(self) -> f32 {
        if let Some(size) = self.subtitle_size {
            return size;
        }
        if self.landscape {
            type_style::MENU.size
        } else {
            type_style::BODY.size
        }
    }

    /// Puts the heading and choices together in the panel's space.
    #[must_use]
    pub fn view(self, title: &str, subtitle: &str, choices: Element) -> Element {
        let label = |words, style| {
            text(words)
                .style(style)
                .text_align(TextAlign::Center)
                .passes(true)
        };
        let mut heading = column()
            .align_items(Align::Stretch)
            .shrink(0.0)
            .padding(self.gap)
            .background(color::PANEL)
            .radius(self.title_size)
            .passes(true)
            .child(label(
                title,
                TypeStyle {
                    size: self.title_size,
                    ..type_style::TITLE
                },
            ))
            .children((!subtitle.is_empty()).then(|| {
                label(
                    subtitle,
                    TypeStyle {
                        size: self.subtitle_size(),
                        ..type_style::BODY
                    },
                )
            }));
        heading.layer_depth = LayerDepth::AboveCards;
        let area = self.area;
        let mut panel = column()
            .name("prompt")
            .width(area.width)
            .height(area.height)
            .gap(self.gap)
            .align_items(Align::Stretch)
            .justify_content(Justify::Center)
            .child(heading)
            .child(choices);
        panel.anchor = Some(Anchor::Point(
            Vec2::new(area.x + area.width / 2.0, area.y),
            Vec2::new(0.5, 0.0),
        ));
        panel
    }

    /// A scrollable list of options whose text can wrap within each supplied control.
    #[must_use]
    pub fn text_choices<'a>(
        self,
        choices: impl Iterator<Item = (Element, &'a str, bool)>,
    ) -> Element {
        let gap = self.gap;
        let width = if self.landscape {
            let columns = size::MODE_LANDSCAPE_COLUMNS;
            (self.area.width - (columns - 1.0) * gap) / columns
        } else {
            self.area.width
        };
        let buttons = choices.map(|(mut button, words, enabled)| {
            let mut label = text(words)
                .style(button.style.text)
                .text_align(TextAlign::Center)
                .passes(true);
            label.style.color = if enabled {
                button.style.color
            } else {
                Some(color::DISABLED_INK)
            };
            button.text = None;
            button.style.fit = false;
            button.style.direction = Direction::Column;
            button.style.height = None;
            button.style.padding[0] = gap / 2.0;
            button.style.padding[2] = gap / 2.0;
            button
                .width(width)
                .shrink(0.0)
                .min_height(self.button_height)
                .align_items(Align::Stretch)
                .justify_content(Justify::Center)
                .child(label)
        });
        let mut choices = list("modes", buttons)
            .gap(gap)
            .align_items(Align::Stretch)
            .justify_content(if self.landscape {
                Justify::Center
            } else {
                Justify::Start
            })
            .min_height(0.0)
            .shrink(1.0);
        choices.layer_depth = LayerDepth::AboveCards;
        if self.landscape {
            choices.style.direction = Direction::Row;
            choices.style.wrap = true;
        }
        choices
    }

    /// How wide [`Self::face_choices`] draws each of `count` faces, `picked` where the
    /// player picks several and `badged` where any face wears a badge.
    #[must_use]
    pub fn face_width(&self, count: usize, picked: bool, geometry: Grid, badged: bool) -> f32 {
        let columns = count.clamp(1, 4);
        let rows = count.div_ceil(columns).max(1);
        let gap = self.gap;
        let pick_scale = if picked {
            ratio::CHOOSER_PICK_SCALE
        } else {
            0.0
        };
        let heading = self.heading_height(picked);
        let footer_gaps = if picked { 2.0 } else { 1.0 };
        let height_per_row = (self.area.height
            - heading
            - self.button_height
            - gap * (rows as f32 + footer_gaps + 2.0)
            - self.badge_height(badged) * rows as f32)
            / (rows as f32 + pick_scale);
        ((self.area.width - gap * (columns as f32 - 1.0)) / columns as f32)
            .min(height_per_row / geometry.aspect)
            .min(geometry.max_width)
            .max(geometry.min_width.max(1.0))
    }

    /// How tall the title and subtitle stand over the faces, `picked` where the player picks
    /// several.
    fn heading_height(&self, picked: bool) -> f32 {
        let subtitle_lines = if self.landscape || !picked { 1.0 } else { 2.0 };
        (self.title_size * type_style::TITLE.line_height
            + subtitle_lines * self.subtitle_size() * type_style::BODY.line_height)
            * self.font_scale
    }

    /// How tall a row's badges stand over its faces: none where no face wears one.
    fn badge_height(&self, badged: bool) -> f32 {
        if badged {
            line_height(type_style::WAY_CAPTION) * self.font_scale + 2.0 * space::S
        } else {
            0.0
        }
    }

    /// Rows of card buttons, a thumbnail for each earlier pick, and the action buttons.
    #[must_use]
    pub fn face_choices<T: Clone + PartialEq + std::fmt::Debug + 'static>(
        self,
        choices: &[(Choice<'_>, Option<T>)],
        picked: Option<&[u8]>,
        geometry: Grid,
        actions: impl IntoIterator<Item = Element>,
    ) -> Element {
        let columns = choices.len().clamp(1, 4);
        let rows = choices.len().div_ceil(columns).max(1);
        let heading = self.heading_height(picked.is_some());
        let gap = self.gap;
        let pick_scale = if picked.is_some() {
            ratio::CHOOSER_PICK_SCALE
        } else {
            0.0
        };
        let badge_height =
            self.badge_height(choices.iter().any(|(choice, _)| choice.badge.is_some()));
        let width = self.face_width(
            choices.len(),
            picked.is_some(),
            geometry,
            badge_height > 0.0,
        );
        let height = width * geometry.aspect;
        let tile = Tile {
            width,
            share: width,
            aspect: geometry.aspect,
            scale: 1.0,
            text: 1.0,
            upper: 0.0,
            least: 0.0,
            hover: (
                geometry.hover.0.min(1.0 + gap / width.max(1.0)),
                geometry.hover.1,
            ),
        };
        let mut options = column().name("modes").gap(gap).align_items(Align::Center);
        for line in choices.chunks(columns) {
            options =
                options.child(row().gap(gap).children(line.iter().map(|(choice, action)| {
                    grid_button(*choice, action.as_ref(), tile, badge_height)
                })));
        }
        let picks = picked.map(|counts| {
            let wide = width * pick_scale;
            let tall = height * pick_scale;
            row()
                .name("picked modes")
                .width(self.area.width)
                .height(tall)
                .gap(gap)
                .children(
                    choices
                        .iter()
                        .zip(counts)
                        .flat_map(|((choice, _), &count)| {
                            std::iter::repeat_n(*choice, usize::from(count))
                        })
                        .enumerate()
                        .map(|(i, choice)| picked_card(choice, wide, tall, i + 1)),
                )
        });
        let stacked = heading
            + rows as f32 * (height + badge_height + gap)
            + picked.map_or(0.0, |_| height * pick_scale + gap)
            + gap
            + self.button_height;
        let mut body = self.arrange(options, picks, actions, stacked);
        body.layer_depth = LayerDepth::AboveCards;
        body
    }
}

impl Panel {
    /// The choices, the thumbnails of earlier picks and the actions, as a column `stacked`
    /// points high. On a short landscape window, such as a phone held sideways, the actions
    /// under the choices can push the panel's content past its space, and the heading then
    /// spills over the opponent's life total above it. There the actions stand beside the
    /// choices, as the window has width to spare, and the thumbnails under both.
    fn arrange(
        self,
        options: Element,
        picks: Option<Element>,
        actions: impl IntoIterator<Item = Element>,
        stacked: f32,
    ) -> Element {
        let gap = self.gap;
        let actions = row().gap(gap).children(actions);
        let body = column().gap(gap).align_items(Align::Center);
        if self.landscape && stacked > self.area.height {
            body.child(
                row()
                    .gap(gap)
                    .align_items(Align::Center)
                    .child(options)
                    .child(actions),
            )
            .children(picks)
        } else {
            body.child(options).children(picks).child(actions)
        }
    }
}

/// A shared aspect ratio, width range and pointer hover for cards in a chooser.
#[derive(Clone, Copy)]
pub struct Grid {
    pub aspect: f32,
    pub min_width: f32,
    pub max_width: f32,
    pub hover: (f32, Timing),
}

fn grid_button<T: Clone + PartialEq + std::fmt::Debug + 'static>(
    choice: Choice<'_>,
    action: Option<&T>,
    tile: Tile,
    badge_height: f32,
) -> Element {
    let mut button = card_button(choice, tile, Some(std::iter::empty()))
        .width(tile.width)
        .height(tile.width * tile.aspect + badge_height)
        .shrink(0.0)
        .justify_content(if badge_height > 0.0 {
            Justify::End
        } else {
            Justify::Center
        });
    if choice.face.is_none() {
        button = button.background(color::PANEL).child(caption_text(
            choice.label,
            type_style::WAY_CAPTION,
            tile.width,
            tile.scale,
            choice.enabled,
        ));
    }
    if let Some(action) = action {
        button = button.on_press(action.clone());
    }
    button
}

fn picked_card(choice: Choice<'_>, width: f32, height: f32, pick: usize) -> Element {
    let mut card = Element {
        shows: choice.face,
        ..Element::new(Role::Region)
    }
    .name(&format!("{} ({pick})", choice.label))
    .width(width)
    .height(height)
    .shrink(0.0)
    .border((color::GOLD, size::ORDER_ITEM_RING))
    .radius(width * ratio::WAY_FACE_RADIUS)
    .passes(true);
    if choice.face.is_none() {
        card = card.background(color::PANEL).child(caption_text(
            choice.label,
            type_style::WAY_CAPTION,
            width,
            1.0,
            true,
        ));
    }
    card
}

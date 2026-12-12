//! The pill that says what a prompt asks on the phone, and where it stands.

use glam::Vec2;
use kit_base::geometry::Rect;
use kit_base::tokens::{color, type_style};
use kit_scene::Candidate;
use kit_text::text::TypeStyle;
use kit_ui::element::{Align, Anchor, Element, TextAlign, column, text};
use vellum_protocol::prompt::PromptView;

use super::{PromptSlots, table_rows};
use crate::hud::placement_scene::{Group, PlacementScene, inset, rect};

/// The space between vertical pile boxes, narrowed around the spell on the stack.
pub(super) fn split_gap(input: &crate::hud::HudIn, bar: Rect, gap: f32) -> Option<Rect> {
    let piles = crate::prompts::Piles::of(input.prompt?)?;
    let boxes =
        game_table::table::tray_boxes(&piles.held(None), input.profile.tray(), input.window.size);
    let [first, second] = boxes.as_slice() else {
        return None;
    };
    let top = first.y + first.height;
    if second.y <= top {
        return None;
    }
    let (mut left, mut right) = (bar.x, bar.x + bar.width);
    for card in input
        .placement_scene
        .into_iter()
        .flat_map(|scene| scene.group(Group::Stack))
    {
        if card.y < second.y && card.y + card.height > top {
            let before = card.x - gap;
            let after = card.x + card.width + gap;
            if before - left >= right - after {
                right = right.min(before);
            } else {
                left = left.max(after);
            }
        }
    }
    (right > left).then(|| rect(left, top, right - left, second.y - top))
}

/// How many lines `subtitle`, if any, at `size` takes in a pill `width` wide. A
/// long subtitle, such as ward's warning, wraps, and the pill is placed clear of the cards at
/// the height of all its lines.
fn lines(subtitle: Option<&str>, size: f32, width: f32, slots: &PromptSlots<'_>) -> f32 {
    subtitle.map_or(0.0, |subtitle| {
        let room = (width - 2.0 * slots.metrics.pill_padding).max(1.0);
        let wide = slots.metrics.text_width(subtitle, size * slots.font_scale);
        (wide / room).ceil().max(1.0)
    })
}

/// Where the pill with what a prompt asks stands on the phone.
#[derive(Clone, Copy)]
enum PillPlace {
    /// Centred on the middle band's line, or at the nearest height clear of every card.
    Middle,
    /// At the same height, narrowed for buttons this wide at the middle band's left or right
    /// end.
    Beside { left: f32, right: f32 },
    /// Over the viewer's strip, its foot at this height, beside the stacked buttons, while the
    /// table lies under a shade.
    Over(f32),
}

impl PillPlace {
    fn beside_controls(held: bool, over: f32, left: f32, right: f32) -> Self {
        if held {
            Self::Over(over)
        } else if (left > 0.0) == (right > 0.0) {
            // Buttons at both ends can leave too little room to wrap the pill without covering a row.
            Self::Middle
        } else {
            Self::Beside { left, right }
        }
    }
}

/// Places the phone bar's question beside its controls and records the occupied box.
pub(super) fn in_bar(
    asks: &str,
    prompt: &PromptView,
    slots: &PromptSlots<'_>,
    over: f32,
    (left, right): (f32, f32),
) -> Option<(Element, Rect)> {
    (!asks.is_empty()).then(|| {
        let place = PillPlace::beside_controls(slots.held, over, left, right);
        let (element, bounds) = pill(asks, prompt, place, slots);
        if let Some(scene) = slots.scene {
            scene.register_prompt_pill(bounds);
        }
        (element, bounds)
    })
}

/// The pill that says what `prompt` asks, `asks`, at `place`, with the prompt's subtitle on a
/// line under it where it has one: a fixed width, so that a long question is laid out on as
/// many lines as it takes. It lets the pointer through, so it never covers a card the prompt
/// picks.
fn pill(
    asks: &str,
    prompt: &PromptView,
    place: PillPlace,
    slots: &PromptSlots<'_>,
) -> (Element, Rect) {
    let style = TypeStyle {
        size: slots.metrics.pill_text,
        ..type_style::TITLE
    };
    let padding = slots.metrics.pill_padding;
    let line = style.size * style.line_height + padding;
    // The subtitle's body type is scaled down as far as the pill's title is from the dock's, but
    // never under the least text size the phone allows.
    let below_size =
        (type_style::BODY.size * style.size / type_style::TITLE.size).max(slots.text_points);
    let below_text = (!prompt.subtitle.is_empty()).then(|| slots.words.format(&prompt.subtitle));
    let below = super::subtitle(prompt, slots.words, below_size);
    let (x, end) = pill_span(asks, place, slots);
    let below_line = below_size * type_style::BODY.line_height;
    let mut height = line + below_line * lines(below_text.as_deref(), below_size, end - x, slots);
    let between = matches!(place, PillPlace::Over(_))
        .then(|| {
            let subtitle = below_text
                .as_deref()
                .map(|text| (text, below_size, below_line));
            let gap = slots.split_gap?;
            fit_between(slots, gap, asks, subtitle, (line, padding)).or_else(|| {
                let full = rect(slots.bar.x, gap.y, slots.bar.width, gap.height);
                (full.width > gap.width)
                    .then(|| fit_between(slots, full, asks, subtitle, (line, padding)))
                    .flatten()
            })
        })
        .flatten();
    height = between.map_or(height, |(_, tall, _)| tall);
    let one_line = between.is_some_and(|(_, _, fit)| fit);
    let between = between.map(|(gap, _, _)| gap);
    let (x, end) = between.map_or((x, end), |gap| (gap.x, gap.x + gap.width));
    let width = end - x;
    let centred = slots.middle.y + (slots.middle.height - height) / 2.0;
    let top = match place {
        PillPlace::Over(bottom) => bottom - height,
        _ => centred,
    };
    let top = between.map_or(top, |gap| gap.y + (gap.height - height) / 2.0);
    let min_width = {
        let sub_word = below_text.as_deref().map_or(0.0, |sub| {
            let scaled = below_size * slots.font_scale;
            sub.split_whitespace()
                .map(|word| slots.metrics.text_width(word, scaled))
                .fold(0.0, f32::max)
        });
        slots.word_width(asks).max(sub_word) + 2.0 * padding
    };
    let mut bounds = rect(x, top, width, height);
    if between.is_none()
        && let Some(scene) = slots.scene
    {
        let needed = slots.pill_width(asks);
        if matches!(place, PillPlace::Over(_)) {
            let ways_width = crate::prompts::ways(prompt).next().map(|_| {
                below_text.as_deref().map_or(needed, |subtitle| {
                    let subtitle = slots
                        .metrics
                        .text_width(subtitle, below_size * slots.font_scale);
                    needed.max(subtitle + 2.0 * padding)
                })
            });
            bounds = over_slot(scene, slots, bounds, needed, min_width, ways_width);
        } else {
            bounds = pill_slot(scene, slots, bounds, needed, slots.word_width(asks));
            bounds = clear_life_orb(
                bounds,
                asks,
                below_text.as_deref().map(|text| (text, below_size)),
                style,
                slots,
                scene,
            );
        }
    }
    let mut title = text(asks).style(style).text_align(TextAlign::Center);
    title.style.fit = one_line;
    let mut pill = match below {
        Some(below) => column()
            .align_items(Align::Stretch)
            .child(title.passes(true))
            .child(below),
        None => title,
    }
    .width(bounds.width)
    .min_height(if between.is_some() { line } else { height })
    .background(color::PANEL)
    // A pill of two lines keeps the ends of one, rounding only its corners.
    .radius(line / 2.0)
    .passes(true);
    pill.style.padding = [padding / 2.0, padding, padding / 2.0, padding];
    pill.anchor = Some(match (between, place) {
        (Some(gap), _) => Anchor::Point(
            Vec2::new(bounds.x, gap.y + gap.height / 2.0),
            Vec2::new(0.0, 0.5),
        ),
        (None, PillPlace::Over(_)) => {
            Anchor::Point(Vec2::new(bounds.x, bounds.y + bounds.height), Vec2::Y)
        }
        (None, _) => Anchor::Point(Vec2::new(bounds.x, bounds.y), Vec2::ZERO),
    });
    (pill, bounds)
}

/// The left and right edges available to the pill at `place` before checking `split_gap`.
fn pill_span(asks: &str, place: PillPlace, slots: &PromptSlots<'_>) -> (f32, f32) {
    let room = |taken: f32| {
        if taken > 0.0 {
            taken + slots.metrics.gap
        } else {
            0.0
        }
    };
    let (left, right) = match place {
        PillPlace::Middle => (0.0, 0.0),
        PillPlace::Beside { left, right } => (room(left), room(right)),
        PillPlace::Over(_) => (0.0, room(slots.metrics.button_min_width)),
    };
    let area = if matches!(place, PillPlace::Over(_)) {
        slots.asked
    } else {
        slots.bar
    };
    if matches!(place, PillPlace::Over(_)) {
        return (area.x + left, area.x + area.width - right);
    }
    // On the middle band's line, the pill stands beside the phase icon and between the
    // shared piles, if the game has them. Its rounded end may run under the icon by its
    // padding, which holds no text, so that a crowded band leaves its words more room.
    let padding = slots.metrics.pill_padding;
    let (phase_left, phase_right) = slots.phase;
    let (start, end) = slots.middle_room();
    let band_end = slots.middle.x + slots.middle.width;
    let (start, end) = (
        start.min(phase_right - padding).max(slots.middle.x),
        end.max(phase_left + padding).min(band_end),
    );
    let beside = (
        (area.x + left).max(start),
        (area.x + area.width - right).min(end),
    );
    // Where that is too narrow for the longest word, the pill takes the icon's room, and
    // the bar leaves the icon out (`PromptSlots::phase_icon`).
    if beside.1 - beside.0 - 2.0 * padding >= slots.word_width(asks) {
        beside
    } else {
        (
            (area.x + left).max(slots.middle.x),
            (area.x + area.width - right).min(band_end),
        )
    }
}

/// Fit the instruction between vertical piles, clear of their cards and labels, and whether
/// it stays on one line, shrunk to the gap's width (`Style::fit`). The words must fit in the
/// space between the two piles' boxes, but the pill's padding, which holds no words, may run
/// over the empty edges of the boxes. On a landscape phone the boxes of a shared library's top
/// and bottom stand too close for two lines, and anywhere else the pill would cover the label
/// of the lower pile or the viewer's life total, so there the words stay on one line, shrunk
/// where they need to be, but never below the least text size the phone allows.
fn fit_between(
    slots: &PromptSlots,
    gap: Rect,
    asks: &str,
    subtitle: Option<(&str, f32, f32)>,
    (line, padding): (f32, f32),
) -> Option<(Rect, f32, bool)> {
    // The boxes' own edges stand clear of their cards and labels, so the words may take the
    // whole height between them.
    let room = gap.height;
    let inner = gap.width - 2.0 * padding;
    if inner < slots.word_width(asks) {
        return None;
    }
    if let Some((sub_text, sub_size, sub_line)) = subtitle {
        let sub_scaled = sub_size * slots.font_scale;
        let sub_word = sub_text
            .split_whitespace()
            .map(|word| slots.metrics.text_width(word, sub_scaled))
            .fold(0.0, f32::max);
        if inner < sub_word {
            return None;
        }
        let title_lines = (slots
            .metrics
            .text_width(asks, slots.metrics.pill_text * slots.font_scale)
            / inner)
            .ceil()
            .max(1.0);
        let sub_lines = (slots.metrics.text_width(sub_text, sub_scaled) / inner)
            .ceil()
            .max(1.0);
        let scaled_line = (line - padding) * slots.font_scale;
        let text_height = scaled_line * title_lines + sub_line * slots.font_scale * sub_lines;
        return (text_height <= room).then_some((gap, text_height + padding, false));
    }
    let lines = (slots.pill_width(asks) / gap.width).ceil().max(1.0);
    if line * lines - padding <= room {
        return Some((gap, line * lines, false));
    }
    // A profile that sets no least text size lets the words shrink not at all.
    let least = if slots.text_points > 0.0 {
        (slots.text_points / slots.metrics.pill_text).min(1.0)
    } else {
        1.0
    };
    let shrunk = (slots.pill_width(asks) - 2.0 * padding) * least + 2.0 * padding;
    (line - padding <= room && shrunk <= gap.width).then_some((gap, line, true))
}

/// Held cards shade the battlefield. A casting chooser keeps its heading beside the life orb
/// when moving it above the orb would put the heading over the cards.
fn over_slot(
    scene: &PlacementScene,
    slots: &PromptSlots,
    preferred: Rect,
    needed: f32,
    min_width: f32,
    ways_width: Option<f32>,
) -> Rect {
    let Some((orb_query, orb)) = scene.viewer_orb() else {
        scene.place_named(
            "prompt pill",
            Vec::new(),
            [("prompt.asked", preferred.into())],
        );
        return preferred;
    };
    let gap = slots.metrics.asked_gap;
    // The pill stands beside the words the tray writes under an ordered pile: left of them,
    // or else right of them where they begin at the band's left end, as on the landscape phone,
    // provided that space is wide enough for the pill's longest word.
    let (left, right) = slots.middle_room();
    let beside = slots.keep_clear.and_then(|words| {
        [(left, words.x - gap), (words.x + words.width + gap, right)]
            .into_iter()
            .find(|(from, to)| to - from >= slots.metrics.button_min_width.max(min_width))
    });
    let preferred = beside.map_or(preferred, |(from, to)| Rect {
        x: from,
        width: to - from,
        ..preferred
    });
    // When beside is too narrow for the scaled words, the pill moves above the life orb and can
    // use the full strip width so the wrapped instruction stays clear of the pile-ends label.
    let above = if beside.is_none() && slots.keep_clear.is_some() {
        Rect {
            x: slots.asked.x,
            y: orb.y - gap - preferred.height,
            width: slots.asked.width,
            ..preferred
        }
    } else {
        Rect {
            y: orb.y - gap - preferred.height,
            ..preferred
        }
    };
    let candidate = |bounds: Rect| {
        let extra_line = if bounds.width < needed {
            bounds.height - slots.metrics.pill_padding
        } else {
            0.0
        };
        Candidate {
            bounds,
            clearance: rect(
                bounds.x,
                bounds.y - extra_line,
                bounds.width,
                bounds.height + extra_line,
            ),
        }
    };
    let beside_orb = ways_width.into_iter().flat_map(|needed| {
        [
            (slots.bar.x, orb.x - gap),
            (orb.x + orb.width + gap, preferred.x + preferred.width),
        ]
        .into_iter()
        .filter_map(move |(left, right)| {
            let width = preferred.width.min(right - left);
            (width >= needed).then(|| {
                let x = preferred.x.min(right - width).max(left);
                (
                    "prompt.asked (beside life orb)",
                    candidate(rect(x, preferred.y, width, preferred.height)),
                )
            })
        })
    });
    scene
        .place_named(
            "prompt pill",
            vec![orb_query],
            [("prompt.asked", candidate(preferred))]
                .into_iter()
                .chain(beside_orb)
                .chain([("prompt.asked (above life orb)", candidate(above))]),
        )
        .map_or(above, |(_, bounds)| bounds)
}

/// Tries the pill at `preferred` and then at the nearest quiet height. Off the middle band,
/// where neither the phase icon, a shared pile nor a stacked button stands, the pill takes the
/// prompt's full width. A pill narrower than `needed`, the width its words take on one line,
/// wraps, so it must be clear of cards for two lines. When cards fill the middle of the board
/// from top to bottom, the pill can use the space to either side of those cards.
fn pill_slot(
    scene: &PlacementScene,
    slots: &PromptSlots,
    preferred: Rect,
    needed: f32,
    word_width: f32,
) -> Rect {
    let gap = slots.metrics.asked_gap;
    let padding = slots.metrics.pill_padding;
    let height = preferred.height;
    // A narrower pill can wrap. Reserve an extra line when finding its slot.
    let tall = 2.0 * height - padding;
    let cards: Vec<_> = [
        Group::YourRows,
        Group::TheirRows,
        Group::Stack,
        Group::Piles,
    ]
    .into_iter()
    .flat_map(|group| scene.group(group))
    .chain(scene.viewer_controls_bounds())
    // The stepper or stacked buttons, once placed, may stand on the strip's line, such as a
    // stepper below the stack, so the pill needs a height clear of them too.
    .chain(scene.prompt_stack())
    .collect();
    let band = slots.middle;
    // Just above and below the middle band, a pill clears whatever stands on the band's line.
    let mut tops = vec![preferred.y];
    tops.extend(
        [band.y - gap - height, band.y + band.height + gap]
            .into_iter()
            .chain(
                cards
                    .iter()
                    .flat_map(|card| [card.y + card.height + gap, card.y - gap - height]),
            )
            .filter(|&top| top >= slots.clearance.y && top + height <= slots.strip_top()),
    );
    tops.sort_by(|a, b| (a - preferred.y).abs().total_cmp(&(b - preferred.y).abs()));
    let full_width = tops.into_iter().filter_map(|y| {
        let in_band = y < band.y + band.height && y + height > band.y;
        if in_band && preferred.width - 2.0 * padding < word_width {
            return None;
        }
        let bounds = if in_band {
            Rect { y, ..preferred }
        } else {
            rect(slots.bar.x, y, slots.bar.width, height)
        };
        let high = if bounds.width >= needed { height } else { tall };
        Some(Candidate {
            bounds,
            clearance: rect(slots.bar.x, y - gap, slots.bar.width, high + 2.0 * gap),
        })
    });

    let end = preferred.x + preferred.width;
    let (left, right) = cards
        .iter()
        .filter(|card| {
            card.y < preferred.y + tall + gap && card.y + card.height > preferred.y - gap
        })
        .fold((end, preferred.x), |(left, right), card| {
            (left.min(card.x), right.max(card.x + card.width))
        });
    let start = preferred.x;
    let room = [((right + gap).max(start), end), (start, left - gap)];
    let beside = room
        .into_iter()
        .filter(|(left, right)| {
            let width = right - left;
            width >= slots.metrics.button_min_width && width - 2.0 * padding >= word_width
        })
        .map(|(left, right)| {
            let width = right - left;
            let bounds = rect(left, preferred.y, width, height);
            let clearance = inset(
                Rect {
                    height: tall,
                    ..bounds
                },
                -gap,
            );
            Candidate {
                bounds,
                clearance: clearance.clearance,
            }
        });
    // A full-width pill can reach the opponent's piles when the rows push it up.
    let mut obstacles = table_rows();
    obstacles.push(Group::Piles.children());
    obstacles.push(PlacementScene::prompt_stack_query());
    scene
        .place_named(
            "prompt pill",
            obstacles,
            full_width
                .chain(beside)
                .map(|candidate| ("prompt.bar", candidate)),
        )
        .map_or(preferred, |(_, bounds)| bounds)
}

/// Estimates how many lines `text` wraps to inside `inner` width at font size `size`.
fn wrapped_lines(
    text: &str,
    inner: f32,
    size: f32,
    metrics: &kit_base::data::profiles::FloatingPrompt,
) -> usize {
    let space = metrics.text_width(" ", size);
    let mut lines = 1usize;
    let mut line_width = 0.0f32;
    for word in text.split_whitespace() {
        let word_width = metrics.text_width(word, size);
        if line_width > 0.0 && line_width + space + word_width > inner {
            lines += 1;
            line_width = word_width;
        } else {
            if line_width > 0.0 {
                line_width += space;
            }
            line_width += word_width;
        }
    }
    lines
}

/// Enlarged text can wrap below the reserved space. Move the pill up when its
/// estimated height would reach the viewer's life orb.
fn clear_life_orb(
    mut bounds: Rect,
    asks: &str,
    subtitle: Option<(&str, f32)>,
    style: TypeStyle,
    slots: &PromptSlots<'_>,
    scene: &PlacementScene,
) -> Rect {
    if slots.font_scale <= 1.0 {
        return bounds;
    }
    let Some((_, orb)) = scene.viewer_orb() else {
        return bounds;
    };
    if bounds.x >= orb.x + orb.width
        || orb.x >= bounds.x + bounds.width
        || bounds.y >= orb.y + orb.height
    {
        return bounds;
    }

    let padding = slots.metrics.pill_padding;
    let inner = (bounds.width - 2.0 * padding).max(1.0);
    let title_lines = wrapped_lines(asks, inner, style.size * slots.font_scale, &slots.metrics);
    let title_height = style.size * style.line_height * slots.font_scale * title_lines as f32;
    let subtitle_height = subtitle.map_or(0.0, |(text, size)| {
        let lines = wrapped_lines(text, inner, size * slots.font_scale, &slots.metrics);
        size * type_style::BODY.line_height * slots.font_scale * lines as f32
    });
    let height = title_height + subtitle_height + padding;
    let gap = slots.metrics.asked_gap;
    if orb.y < bounds.y + height + gap {
        bounds.y = (orb.y - gap - height).max(slots.clearance.y);
    }
    bounds
}

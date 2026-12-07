//! Layout choices and metrics used by the game's screen furniture.

use serde::Deserialize;

use super::super::tuning::{finite, fraction, interior, nonnegative, positive, positive_fraction};

/// Pieces of the screen drawn around the opening and the action bar.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Piece {
    Players,
    StepStops,
    FullControl,
    Phase,
    Menu,
    Gear,
    LogColumn,
    LogSheet,
    Viewer,
    Result,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Hud {
    pub table: Vec<Piece>,
    pub overlays: Vec<Piece>,
    pub table_under_opening: bool,
    pub anchored_to_window: bool,
    pub incoming: Incoming,
    /// Controls in this bar may move to keep the cards and phase icon clear.
    pub floating_prompt: Option<FloatingPrompt>,
    /// Where a centered prompt writes what it asks across the middle of the table. Without it,
    /// the prompt bar says it.
    #[serde(default)]
    pub heading: Option<Heading>,
    pub opening: Opening,
    pub result: ResultLayout,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Incoming {
    pub left: f32,
    pub top: f32,
    pub opponent_top: f32,
    #[serde(deserialize_with = "positive")]
    pub min_width: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub padding_x: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub padding_y: f32,
    #[serde(deserialize_with = "positive")]
    pub text: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FloatingPrompt {
    #[serde(deserialize_with = "positive")]
    pub button_min_width: f32,
    #[serde(deserialize_with = "positive")]
    pub character_width: f32,
    #[serde(deserialize_with = "positive")]
    pub button_text: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub button_padding: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub overlap: f32,
    /// How far a control on the middle band's line may reach past each of the band's edges, in
    /// logical points. At 375 by 647 the band is 38 points tall, 6 short of a touch target, and
    /// a 44-point button centred in it covered 3 points of an eligible attacker, so a control
    /// that would overhang by more stands elsewhere.
    #[serde(deserialize_with = "nonnegative")]
    pub middle_overhang: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub gap: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub asked_gap: f32,
    #[serde(deserialize_with = "positive")]
    pub pill_text: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub pill_padding: f32,
}

impl FloatingPrompt {
    /// Estimates how wide `text` is in type `size` points tall, before it is laid out: a share
    /// of an em per character (`character_width`), except that a wide character takes a whole
    /// em. Kana, kanji and hangul are drawn about one em wide, nearly twice a Latin letter, so
    /// counting them as Latin letters made a button in a Japanese interface lay out half again
    /// as wide as the room found for it, and run off the window's edge.
    #[must_use]
    pub fn text_width(&self, text: &str, size: f32) -> f32 {
        let ems: f32 = text
            .chars()
            .map(|character| {
                if is_wide(character) {
                    1.0
                } else {
                    self.character_width
                }
            })
            .sum();
        ems * size
    }
}

/// Whether `character` is drawn about one em wide: the East Asian wide and fullwidth ranges of
/// Unicode Standard Annex 11 that hold Japanese, Chinese and Korean text.
const fn is_wide(character: char) -> bool {
    matches!(
        character,
        '\u{1100}'..='\u{115F}'
            | '\u{2E80}'..='\u{303E}'
            | '\u{3041}'..='\u{33FF}'
            | '\u{3400}'..='\u{4DBF}'
            | '\u{4E00}'..='\u{9FFF}'
            | '\u{A960}'..='\u{A97F}'
            | '\u{AC00}'..='\u{D7A3}'
            | '\u{F900}'..='\u{FAFF}'
            | '\u{FE30}'..='\u{FE4F}'
            | '\u{FF00}'..='\u{FF60}'
            | '\u{FFE0}'..='\u{FFE6}'
    )
}

/// The line across the middle of the table on which a centered prompt writes what it asks, with a
/// dark band behind it that fades toward its ends. Each value is a share of the window less its
/// safe area, as read off Arena's whole-table frames.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Heading {
    /// The height of the line's middle, from the top.
    #[serde(deserialize_with = "interior")]
    pub line: f32,
    /// The size of its type, against the height.
    #[serde(deserialize_with = "positive_fraction")]
    pub text: f32,
    /// The band's height, against the height.
    #[serde(deserialize_with = "positive_fraction")]
    pub band: f32,
    /// The band's width, against the width, centred.
    #[serde(deserialize_with = "positive_fraction")]
    pub width: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Opening {
    pub start_choice: bool,
    pub waiting_dots: bool,
    pub wrapped_hand: Option<WrappedHand>,
    pub single_row: Option<SingleRow>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SingleRow {
    #[serde(deserialize_with = "positive")]
    pub coin_height: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub coin_gap: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub title_gap: f32,
    #[serde(deserialize_with = "positive")]
    pub card: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub card_gap: f32,
    /// Degrees of rotation per step from the middle card.
    #[serde(deserialize_with = "nonnegative")]
    pub fan_turn: f32,
    /// Downward offset in stage points per squared step from the middle card.
    #[serde(deserialize_with = "nonnegative")]
    pub fan_drop: f32,
    #[serde(deserialize_with = "positive")]
    pub slot: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub slot_gap: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub slots_gap: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct WrappedHand {
    #[serde(deserialize_with = "positive")]
    pub coin: f32,
    #[serde(deserialize_with = "positive")]
    pub coin_narrow: f32,
    #[serde(deserialize_with = "positive")]
    pub narrow_below: f32,
    #[serde(deserialize_with = "positive")]
    pub coin_line: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub coin_gap: f32,
    #[serde(deserialize_with = "positive")]
    pub title: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub title_gap: f32,
    #[serde(deserialize_with = "positive")]
    pub card_most: f32,
    #[serde(deserialize_with = "positive")]
    pub card_most_narrow: f32,
    pub per_row: std::num::NonZeroUsize,
    #[serde(deserialize_with = "nonnegative")]
    pub gap: f32,
    #[serde(deserialize_with = "fraction")]
    pub slot_scale: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub slots_gap: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub slot_edge: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub no_actions: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub dock_bottom: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ResultLayout {
    #[serde(deserialize_with = "positive")]
    pub title: f32,
    #[serde(deserialize_with = "positive")]
    pub reason: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub reason_gap: f32,
    #[serde(deserialize_with = "positive")]
    pub card: f32,
    pub narrow_card: Option<NarrowCard>,
    #[serde(deserialize_with = "nonnegative")]
    pub card_gap: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct NarrowCard {
    #[serde(deserialize_with = "positive")]
    pub below: f32,
    #[serde(deserialize_with = "positive")]
    pub width: f32,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Inspector {
    #[serde(deserialize_with = "positive")]
    pub stage_height: f32,
    #[serde(deserialize_with = "positive")]
    pub base_width: f32,
    #[serde(deserialize_with = "positive")]
    pub width: f32,
    #[serde(deserialize_with = "finite")]
    pub top: f32,
    #[serde(default)]
    pub dual_top: Option<f32>,
    #[serde(deserialize_with = "nonnegative")]
    pub pad: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub artist: f32,
    #[serde(deserialize_with = "positive")]
    pub least_width: f32,
    #[serde(deserialize_with = "positive")]
    pub narrow_step: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub edge: f32,
    #[serde(deserialize_with = "finite")]
    pub orbs_right: f32,
    #[serde(deserialize_with = "finite")]
    pub between_top: f32,
    #[serde(deserialize_with = "finite")]
    pub stack_left: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub stack_gap: f32,
}

/// An inspector placement described relative to the inspected item's origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InspectorPlace {
    pub offset: glam::Vec2,
    /// Width of each panel in logical points.
    pub panel_width: f32,
    /// Whether the inspector sits on the left side of the stage.
    pub on_left: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct StageSide {
    left: f32,
    top: f32,
    width: f32,
}

impl Inspector {
    /// Chooses the inspector's slot on a stage scaled to `self.stage_height`, returned in logical
    /// points. When `dual` is true, two equal-width panels sit side by side separated by `gap`,
    /// scaled down if needed to fit inside `area`. Each rectangle is `[x, y, width, height]`.
    #[must_use]
    pub fn place(
        self,
        area: [f32; 4],
        aspect: f32,
        card_pos: (f32, glam::Vec2),
        taken: bool,
        targets: &[[f32; 4]],
        dual: bool,
    ) -> InspectorPlace {
        self.place_with_extra(area, aspect, card_pos, taken, targets, (dual, 0.0))
    }

    /// `place`, accounting for `extra_height` (in logical points of `area`) below the card face
    /// when a card has rules text, progress or state lines.
    #[must_use]
    pub fn place_with_extra(
        self,
        area: [f32; 4],
        aspect: f32,
        (item_x, item_origin): (f32, glam::Vec2),
        taken: bool,
        targets: &[[f32; 4]],
        (dual, extra_height): (bool, f32),
    ) -> InspectorPlace {
        let [ax, ay, aw, ah] = area;
        let per_point = self.stage_height / ah;
        let stage_width = aw * per_point;
        let gap = if dual {
            crate::tokens::space::S * per_point
        } else {
            0.0
        };
        let extra = extra_height.max(0.0) * per_point;
        let (left, right, fits_with_edge, least_width, narrow_step) =
            self.candidate_sides(stage_width, per_point, taken, dual, gap);
        let sides = if (item_x - ax) * per_point >= stage_width / 2.0 {
            [left, right]
        } else {
            [right, left]
        };
        let scaled: Vec<[f32; 4]> = targets
            .iter()
            .map(|&[tx, ty, tw, th]| {
                [
                    (tx - ax) * per_point,
                    (ty - ay) * per_point,
                    tw * per_point,
                    th * per_point,
                ]
            })
            .collect();
        let min_edge = (crate::tokens::space::S * per_point).min(self.edge);
        let margin = crate::tokens::space::S * per_point;
        // Never shrink a single panel below least_width, and never shrink a dual panel below
        // 160 logical points per card so body text words still fit.
        let min_panel = (160.0 * per_point).min(self.least_width);
        let floor_width = if dual {
            (2.0 * min_panel + gap).min(least_width)
        } else {
            least_width
        };
        let mut search = PlaceSearch {
            inspector: self,
            left,
            fits_with_edge,
            aspect,
            dual,
            gap,
            extra,
            min_edge,
            margin,
            scaled: &scaled,
            best: None,
        };
        let chosen = search
            .try_width_range(sides, least_width, narrow_step)
            .or_else(|| search.try_narrow(sides, least_width, floor_width, narrow_step))
            .or_else(|| search.try_vertical(sides, least_width, narrow_step))
            .or_else(|| search.try_vertical(sides, floor_width, narrow_step));
        let (place, on_left) = chosen.unwrap_or_else(|| {
            search.best.map_or(
                (sides[0], fits_with_edge && sides[0] == left),
                |(place, on_left, _, _)| (place, on_left),
            )
        });
        let panel_width = if dual {
            (place.width - gap) / 2.0
        } else {
            place.width
        };
        InspectorPlace {
            offset: glam::Vec2::new(place.left, place.top) / per_point
                - (item_origin - glam::Vec2::new(ax, ay)),
            panel_width: panel_width / per_point,
            on_left,
        }
    }

    fn candidate_sides(
        self,
        stage_width: f32,
        per_point: f32,
        taken: bool,
        dual: bool,
        gap: f32,
    ) -> (StageSide, StageSide, bool, f32, f32) {
        let min_edge = (crate::tokens::space::S * per_point).min(self.edge);
        let max_total = (stage_width - 2.0 * min_edge).max(1.0);
        let from_middle = |at: f32| at + (stage_width - self.base_width) / 2.0;
        let from_right = |at: f32| at + stage_width - self.base_width;
        let right_start = from_middle(self.orbs_right);
        let side_cap =
            ((stage_width - right_start) - self.edge).min((stage_width - self.edge) - right_start);
        let dual_least = 2.0 * self.least_width + gap;
        let fits_beside_center = !dual || side_cap >= dual_least;
        let full_width = if !dual {
            self.width
        } else if fits_beside_center {
            (2.0 * self.width + gap).min(side_cap)
        } else {
            (2.0 * self.width + gap).min(max_total)
        };
        let least_width = if dual {
            dual_least.min(full_width)
        } else {
            self.least_width
        };
        let narrow_step = if dual {
            2.0 * self.narrow_step
        } else {
            self.narrow_step
        };
        let fits_with_edge = fits_beside_center && full_width <= stage_width - 2.0 * self.edge;
        let top = if dual && !fits_with_edge {
            self.dual_top
                .map_or(self.top, |dual_top| self.top.max(dual_top * per_point))
        } else {
            self.top
        };
        let centered = (stage_width - full_width) / 2.0;
        let left = StageSide {
            left: if fits_with_edge { self.edge } else { centered },
            top,
            width: full_width,
        };
        let right = if taken {
            let right_edge = from_right(self.stack_left) - self.stack_gap;
            let between_width = right_edge - right_start;
            let between_top = if fits_with_edge {
                self.between_top
            } else {
                top
            };
            if dual && between_width < least_width {
                let clamped_left = (right_edge - full_width).max(min_edge);
                let clamped_width = (right_edge - clamped_left).min(full_width);
                if clamped_width >= least_width {
                    StageSide {
                        left: clamped_left,
                        top: between_top,
                        width: clamped_width,
                    }
                } else {
                    left
                }
            } else {
                StageSide {
                    left: right_start,
                    top: between_top,
                    width: between_width.min(full_width),
                }
            }
        } else {
            StageSide {
                left: if fits_with_edge {
                    stage_width - full_width - self.edge
                } else {
                    centered
                },
                top,
                width: full_width,
            }
        };
        (left, right, fits_with_edge, least_width, narrow_step)
    }

    fn panel_height(self, width: f32, aspect: f32, (dual, gap): (bool, f32), extra: f32) -> f32 {
        let panel_width = if dual { (width - gap) / 2.0 } else { width };
        let inner = panel_width - 2.0 * self.pad;
        inner * aspect + 2.0 * self.pad + self.artist + extra
    }

    fn covered(
        self,
        place: StageSide,
        targets: &[[f32; 4]],
        aspect: f32,
        (dual, gap): (bool, f32),
        extra: f32,
    ) -> f32 {
        let right = place.left + place.width;
        let bottom = place.top + self.panel_height(place.width, aspect, (dual, gap), extra);
        targets
            .iter()
            .map(|&[tx, ty, tw, th]| {
                let width = right.min(tx + tw) - place.left.max(tx);
                let height = bottom.min(ty + th) - place.top.max(ty);
                if width > 0.0 && height > 0.0 {
                    width * height
                } else {
                    0.0
                }
            })
            .sum()
    }
}

struct PlaceSearch<'a> {
    inspector: Inspector,
    left: StageSide,
    fits_with_edge: bool,
    aspect: f32,
    dual: bool,
    gap: f32,
    extra: f32,
    min_edge: f32,
    margin: f32,
    scaled: &'a [[f32; 4]],
    best: Option<(StageSide, bool, bool, f32)>,
}

impl PlaceSearch<'_> {
    fn try_place(&mut self, side: StageSide, top: f32, width: f32) -> Option<(StageSide, bool)> {
        let place = StageSide {
            left: if side == self.left {
                side.left
            } else {
                side.left + side.width - width
            },
            top,
            width,
        };
        let on_left = self.fits_with_edge && side == self.left;
        let h = self
            .inspector
            .panel_height(width, self.aspect, (self.dual, self.gap), self.extra);
        let overflow = (top + h - (self.inspector.stage_height - self.min_edge)).max(0.0) * width
            + (self.min_edge - top).max(0.0) * width;
        let cov = self.inspector.covered(
            place,
            self.scaled,
            self.aspect,
            (self.dual, self.gap),
            self.extra,
        ) + overflow;
        if cov <= 0.0 {
            return Some((place, on_left));
        }
        let out_of_bounds = overflow > 0.0;
        if self
            .best
            .is_none_or(|(_, _, best_oob, best_cov)| (out_of_bounds, cov) < (best_oob, best_cov))
        {
            self.best = Some((place, on_left, out_of_bounds, cov));
        }
        None
    }

    fn clamped_top(&self, side: StageSide, width: f32) -> f32 {
        let h = self
            .inspector
            .panel_height(width, self.aspect, (self.dual, self.gap), self.extra);
        let max_top = (self.inspector.stage_height - self.min_edge - h).max(self.min_edge);
        side.top.min(max_top)
    }

    /// Pass 1: preferred width range `[least_width, side.width]` at the profile's top (shifted up
    /// only when a tall inspector would otherwise overflow the bottom of the stage).
    fn try_width_range(
        &mut self,
        sides: [StageSide; 2],
        least_width: f32,
        narrow_step: f32,
    ) -> Option<(StageSide, bool)> {
        for side in sides {
            let mut width = side.width;
            while width >= least_width {
                let top = self.clamped_top(side, width);
                if let Some(found) = self.try_place(side, top, width) {
                    return Some(found);
                }
                width -= narrow_step;
            }
            if side.width >= least_width && width + narrow_step > least_width {
                let top = self.clamped_top(side, least_width);
                if let Some(found) = self.try_place(side, top, least_width) {
                    return Some(found);
                }
            }
        }
        None
    }

    /// Pass 2: narrow below `least_width` down to `floor_width` before overlapping any control.
    fn try_narrow(
        &mut self,
        sides: [StageSide; 2],
        least_width: f32,
        floor_width: f32,
        narrow_step: f32,
    ) -> Option<(StageSide, bool)> {
        for side in sides {
            let mut width = side.width.min(least_width - narrow_step);
            while width >= floor_width {
                let top = self.clamped_top(side, width);
                if let Some(found) = self.try_place(side, top, width) {
                    return Some(found);
                }
                width -= narrow_step;
            }
            if floor_width <= side.width {
                let top = self.clamped_top(side, floor_width);
                if let Some(found) = self.try_place(side, top, floor_width) {
                    return Some(found);
                }
            }
        }
        None
    }

    /// Pass 3: shift vertically within the stage to clear controls near the top or bottom.
    fn try_vertical(
        &mut self,
        sides: [StageSide; 2],
        floor_width: f32,
        narrow_step: f32,
    ) -> Option<(StageSide, bool)> {
        for side in sides {
            let mut width = side.width;
            while width >= floor_width {
                let h = self.inspector.panel_height(
                    width,
                    self.aspect,
                    (self.dual, self.gap),
                    self.extra,
                );
                let max_top = (self.inspector.stage_height - self.min_edge - h).max(self.min_edge);
                let place_left = if side == self.left {
                    side.left
                } else {
                    side.left + side.width - width
                };
                let place_right = place_left + width;
                for top in [self.min_edge, max_top] {
                    if let Some(found) = self.try_place(side, top, width) {
                        return Some(found);
                    }
                }
                for &[tx, ty, tw, th] in self.scaled {
                    if place_right <= tx || place_left >= tx + tw {
                        continue;
                    }
                    for top in [ty + th + self.margin, ty - self.margin - h] {
                        if top >= self.min_edge
                            && top <= max_top
                            && let Some(found) = self.try_place(side, top, width)
                        {
                            return Some(found);
                        }
                    }
                }
                if width <= floor_width {
                    break;
                }
                width = (width - narrow_step).max(floor_width);
            }
        }
        None
    }
}

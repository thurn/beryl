//! A permanent's badges move and turn with its face. Power, toughness and loyalty sit at
//! the lower right. Class levels and counters run down the right edge. A pile shows its count
//! at the top. A manual permanent can have a lock and rows of named counters.
//!
//! `data/client/badges.json` sizes the badges in ems, each a tenth of the card's width.
//! `Badges::shape` prepares the digits and signs. `Badges::shape_names` prepares counter names
//! as views introduce them. The frame places their glyphs without allocating. See `tags`
//! for a permanent's note, chosen value and copy label.

pub mod discs;
mod named;
mod saga;
mod tags;

use named::Name;
pub use named::counter_label;

use game_art::badges::{Disc, GLYPHS, Label, Tone, counters, plaque};
use glam::{Affine3A, Quat, Vec2};
use vellum_protocol::protocol::{DesignationView, ExileCastKind, ObjectView, PlayerView, ZoneName};

use crate::faces::ListedFace;
use crate::words::Words;
use kit_base::data::{BadgeTuning, Card, Data};
use kit_base::pose::Pose;
use kit_base::tokens::{badge, color, type_style};
use kit_frame::frame::{Band, Draw, FrameBuilder, RECORDS_PER_OBJECT, Sprite};
use kit_text::text::{Block, Glyphs, PlacedGlyph, Text, TypeStyle, glyph_key};
use kit_ui::input::{GlyphCell, IconCell};
use kit_ui::widgets::icons::{BOOK, CHAIN, EARTHBEND, LOCK, LOCK_SIDE, MONSTROUS, WARP};

/// The style every badge's number is shaped in: the card font's bold, at the size in points a
/// plaque's numerals have on a battlefield card of the web interface (`numeral_points`).
#[must_use]
pub fn style(tuning: &BadgeTuning) -> TypeStyle {
    // The size comes from the badge tuning data; the token supplies the rest.
    TypeStyle {
        size: tuning.numeral_points,
        ..type_style::BADGE_NUMERAL
    }
}

/// The style a named counter's name is shaped in: the interface font's bold, which the web's
/// `.mark-badge` sets its label in, at the size the numerals are shaped at, so that both are
/// drawn from cells of about the same size.
#[must_use]
pub fn name_style(tuning: &BadgeTuning) -> TypeStyle {
    TypeStyle {
        size: tuning.numeral_points,
        ..type_style::BADGE_LABEL
    }
}

/// The sizes badges are shaped and drawn at: the badges' tuning and the card they lie on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BadgeSizes {
    pub tuning: BadgeTuning,
    pub card: Card,
}

impl BadgeSizes {
    /// The sizes `data` sets.
    #[must_use]
    pub fn of(data: &Data) -> Self {
        Self {
            tuning: data.badges,
            card: data.card,
        }
    }

    /// One millimetre of the web card's em, a share of a battlefield card's width.
    fn em(&self) -> f32 {
        self.tuning.em * self.card.width
    }
}

/// The records a permanent's badges may write: every record a card may write besides itself,
/// its soft edge, its contact shadow and a mark (`RECORDS_PER_OBJECT`). That is a plaque of
/// single-digit power and toughness (a panel and three glyphs), the manual table's lock (a
/// panel and its icon) and a named counter of six letters and a single-digit count (a panel and
/// seven glyphs), or the plaque, the lock and four single-digit counter badges.
const BUDGET: usize = RECORDS_PER_OBJECT - 4;

/// The shaped numbers and signs badges are made of, and where the glyph atlas holds their
/// glyphs.
#[derive(Debug, Default)]
pub struct Badges {
    /// The sizes everything below was shaped for. None until shaped.
    sizes: Option<BadgeSizes>,
    /// By piece: the digits, then `+`, `-`, `/` and `×`. Empty until shaped.
    pieces: Vec<Block>,
    glyphs: Glyphs,
    /// Physical pixels per logical point, which picks the glyphs' size in the atlas.
    scale: f32,
    /// The shaped label of each named counter a view has named, by the counter's whole name,
    /// sorted by it: the name itself, or its first five letters and an ellipsis if it is longer
    /// than six, as the web's `NamedCounterBadge` cuts it.
    names: Vec<(Box<str>, Block)>,
    /// Where the atlas holds the lock, adventure book, warp, earthbend, monstrous and chain icons.
    lock: Option<Sprite>,
    book: Option<Sprite>,
    warp: Option<Sprite>,
    earthbend: Option<Sprite>,
    monstrous: Option<Sprite>,
    chain: Option<Sprite>,
    /// The lines of text of the permanents of the views so far.
    tags: tags::Tags,
}

impl Badges {
    /// Whether the pieces are shaped.
    #[must_use]
    pub fn shaped(&self) -> bool {
        !self.pieces.is_empty()
    }

    /// Whether the pieces are shaped at `sizes`.
    #[must_use]
    pub fn shaped_at(&self, sizes: &BadgeSizes) -> bool {
        self.shaped() && self.sizes.as_ref() == Some(sizes)
    }

    /// Shapes every piece with `text` at `sizes`, and asks `wanted` for their glyphs at `scale`.
    /// New sizes discard shaped names and lines of text. The callers shape them again
    /// through `shape_names` and `prepare` as views arrive.
    pub fn shape(&mut self, text: &mut Text, wanted: &mut Glyphs, scale: f32, sizes: BadgeSizes) {
        self.scale = scale;
        if !self.shaped_at(&sizes) {
            self.sizes = Some(sizes);
            self.names.clear();
            self.tags = tags::Tags::default();
            let style = style(&sizes.tuning);
            self.pieces = GLYPHS
                .into_iter()
                .map(|piece| text.unscaled_block(piece, style).clone())
                .collect();
        }
        self.want(wanted);
    }

    /// The sizes the badges were shaped at.
    ///
    /// # Panics
    ///
    /// If they are not shaped. Every caller checks first, since nothing is drawn before then.
    fn sizes(&self) -> &BadgeSizes {
        self.sizes
            .as_ref()
            .expect("the badges are shaped before they are drawn")
    }

    fn tuning(&self) -> &BadgeTuning {
        &self.sizes().tuning
    }

    /// One millimetre of the web card's em, a share of a battlefield card's width.
    fn em(&self) -> f32 {
        self.sizes().em()
    }

    /// How far a badge's panel lies above the card's face, in millimetres of card space.
    /// Clamped so that glyphs at `2 * raise` stay within half of `card.layer` along a tilted
    /// card's normal, never poking through a card stacked in front of it.
    fn raise(&self, pose: &Pose) -> f32 {
        let base = self.tuning().raise * self.em();
        let normal_z = (pose.rotation * glam::Vec3::Z).z.abs();
        let limit = self.sizes().card.layer * normal_z / 2.0 / 2.0;
        if limit > 0.0 { base.min(limit) } else { base }
    }

    fn style(&self) -> TypeStyle {
        style(self.tuning())
    }

    fn name_style(&self) -> TypeStyle {
        name_style(self.tuning())
    }

    /// Takes a new number of physical pixels per logical point, and asks `wanted` for the
    /// glyphs at that size.
    pub fn rescale(&mut self, scale: f32, wanted: &mut Glyphs) {
        self.scale = scale;
        self.want(wanted);
    }

    /// Records the glyphs of an atlas page that is ready.
    pub fn add(&mut self, page: u16, cells: &[GlyphCell]) {
        self.glyphs.add(page, cells);
    }

    /// Records where the card-badge icons are in an atlas page of icons that is ready.
    pub fn add_icons(&mut self, page: u16, cells: &[IconCell]) {
        for (icon, dst) in [
            (LOCK, &mut self.lock),
            (BOOK, &mut self.book),
            (WARP, &mut self.warp),
            (EARTHBEND, &mut self.earthbend),
            (MONSTROUS, &mut self.monstrous),
            (CHAIN, &mut self.chain),
        ] {
            if let Some(c) = cells
                .iter()
                .rfind(|c| c.icon == icon && c.size == LOCK_SIDE && c.shadow == 0)
            {
                *dst = Some(Sprite { page, rect: c.rect });
            }
        }
    }

    /// Shapes the label of every named counter on a permanent of `objects` not shaped yet, and
    /// asks `wanted` for its glyphs. A name already shaped costs a look-up.
    pub fn shape_names<'a>(
        &mut self,
        text: &mut Text,
        wanted: &mut Glyphs,
        objects: impl IntoIterator<Item = &'a ObjectView>,
    ) {
        if self.sizes.is_none() {
            return;
        }
        let names = objects
            .into_iter()
            .flat_map(|object| object.named_counters.iter());
        for counter in names {
            let Err(at) = self
                .names
                .binary_search_by(|(shaped, _)| (**shaped).cmp(&counter.name))
            else {
                continue;
            };
            let block = text
                .unscaled_block(&counter_label(&counter.name), self.name_style())
                .clone();
            wanted.want(&block, self.scale);
            self.names.insert(at, (counter.name.as_str().into(), block));
        }
    }

    /// Shapes the line of text of each permanent in `view` that wears one (`tags`), once for
    /// each text, and asks `wanted` for their glyphs. Called for every view as it arrives,
    /// after `shape`, so that a frame shapes none.
    pub fn prepare(
        &mut self,
        view: &PlayerView,
        text: &mut Text,
        wanted: &mut Glyphs,
        words: &Words,
    ) {
        let Some(sizes) = self.sizes else {
            return;
        };
        self.tags
            .prepare(view, text, wanted, (self.scale, &sizes.tuning), words);
    }

    /// The shaped label of the named counter called `name`, if it is shaped.
    fn name(&self, name: &str) -> Option<&Block> {
        let at = self
            .names
            .binary_search_by(|(shaped, _)| (**shaped).cmp(name))
            .ok()?;
        Some(&self.names[at].1)
    }

    fn want(&self, wanted: &mut Glyphs) {
        for block in &self.pieces {
            wanted.want(block, self.scale);
        }
        for (_, block) in &self.names {
            wanted.want(block, self.scale);
        }
        self.tags.want(wanted, self.scale);
    }
}

/// One badge's shape on the card's face, in millimetres from the face's middle, x to the right
/// and y up.
struct Plate {
    /// Its middle.
    at: Vec2,
    size: Vec2,
    radius: f32,
    border: f32,
    fill: [u8; 4],
    edge: [u8; 4],
    /// The height of its numerals or text.
    numerals: f32,
}

/// Where a card's badges go: the card's pose, the band they are drawn in and their opacity,
/// and whether a group of identical cards shows its copy label.
#[derive(Clone, Copy)]
pub(super) struct On {
    pub pose: Pose,
    pub band: Band,
    pub opacity: f32,
    pub show_copy_label: bool,
}

impl Badges {
    /// Draws the plaque of `object`, its power and toughness or its loyalty, at the foot of a
    /// card's right edge, if it has one.
    fn write_plaque(
        &self,
        (object, face): (&ObjectView, Option<&ListedFace>),
        corner: Vec2,
        (card, on): (Affine3A, &On),
        left: &mut usize,
        builder: &mut FrameBuilder,
    ) {
        let Some((label, fill)) = plaque(object, face) else {
            return;
        };
        let em = self.em();
        let plaque = self.tuning().plaque;
        let height = plaque.height * em;
        let max_width = 2.0 * (corner.x - plaque.right * em);
        let (numerals, width) = self.fit_label(
            &label,
            plaque.numerals * em,
            plaque.padding * em,
            plaque.min_width * em,
            max_width,
        );
        let right = corner.x - plaque.right * em;
        let bottom = -corner.y + plaque.bottom * em;
        let plate = Plate {
            at: Vec2::new(right - width / 2.0, bottom + height / 2.0),
            size: Vec2::new(width, height),
            radius: plaque.radius * em,
            border: plaque.border * em,
            fill,
            edge: badge::PLAQUE_BORDER,
            numerals,
        };
        let _ = self.badge(&plate, (None, &label), (card, on), left, builder);
    }

    /// Draws a battlefield card's badges in budget order: plaque, pile count, lock, Class
    /// levels, counter discs, Saga chapters, then named counters. Copy labels and notes use
    /// the frame's text budget.
    /// Returns the note it drew.
    pub(super) fn write(
        &self,
        (object, face, copies): (&ObjectView, Option<&ListedFace>, u64),
        on: &On,
        builder: &mut FrameBuilder,
    ) -> Option<&str> {
        if self.pieces.is_empty() {
            return None;
        }
        // The side that faces up, so that a face-down permanent wears its badges on its back
        // as the web interface draws them, and a card turning over turns them with it.
        let card = on.pose.upward();
        let mut left = BUDGET;
        let corner = self.sizes().card.half();
        if object.zone != ZoneName::Battlefield {
            let icon = match (object.zone, object.exile_cast_kind) {
                (ZoneName::Exile, Some(ExileCastKind::Adventure)) => Some(self.book),
                (ZoneName::Exile, Some(ExileCastKind::Warp)) => Some(self.warp),
                (ZoneName::Stack, _) if face.is_some_and(ListedFace::is_adventure_active) => {
                    Some(self.book)
                }
                _ => None,
            };
            match icon {
                Some(icon) => {
                    self.write_corner_icon(icon, (corner, 0), (card, on), &mut left, builder);
                }
                // A creature card whose power and toughness its ability defines (the protocol
                // tells them outside the battlefield only then) wears the plaque with the
                // numbers it has now, not the `*` its face prints.
                None => self.write_plaque((object, face), corner, (card, on), &mut left, builder),
            }
            if object.zone == ZoneName::Stack && copies > 1 {
                self.write_copies_badge(copies, corner, (card, on), &mut left, builder);
            }
            // Exiled cards keep their counters when the pile or a chooser shows them.
            if object.zone == ZoneName::Exile && !object.counters.is_empty() {
                self.write_discs(object, copies, corner, (card, on), &mut left, builder);
            }
            return None;
        }
        // Copies beneath the top card peek out of the pile but share its plaque.
        if copies > 0 {
            self.write_plaque((object, face), corner, (card, on), &mut left, builder);
        }
        if copies > 1 {
            self.write_copies_badge(copies, corner, (card, on), &mut left, builder);
        }
        // The lock, then the marks of designations, side by side from the top-left corner. An
        // earthbent land wears its mark while earthbend's ability waits for it, as MTG Arena
        // badges it (`IEXcjBn3BXk` 57:06.0); a monstrous permanent wears its own.
        let marks = [
            (object.doesnt_untap, self.lock),
            (object.skips_next_untap, self.chain),
            (
                designated(object, DesignationView::Earthbent),
                self.earthbend,
            ),
            (
                designated(object, DesignationView::Monstrous),
                self.monstrous,
            ),
        ];
        let shown = marks.into_iter().filter(|(shown, _)| *shown);
        for ((_, icon), nth) in shown.zip(0..) {
            self.write_corner_icon(icon, (corner, nth), (card, on), &mut left, builder);
        }
        // A copy's label on the foot, at its left.
        let x = -corner.x + self.tuning().counter.left * self.em();
        if let Some(line) = self.tags.copy(object).filter(|_| on.show_copy_label) {
            let _ = self.copy_label(line, x, (card, on), builder);
        }
        self.write_discs(object, copies, corner, (card, on), &mut left, builder);
        if let Some(chapters) = object.saga_chapters {
            self.write_saga(object, chapters, (card, on), &mut left, builder);
        }
        self.write_named(object, corner, (card, on), &mut left, builder);
        let (said, line) = self.tags.note(object)?;
        self.note(line, (card, on), builder).then_some(said)
    }

    /// Draws a Class's level discs, bright once reached, above the counters (`TbrYIs2juCw` 55:25).
    fn write_discs(
        &self,
        object: &ObjectView,
        copies: u64,
        corner: Vec2,
        (card, on): (Affine3A, &On),
        left: &mut usize,
        builder: &mut FrameBuilder,
    ) {
        let disc = self.tuning().disc;
        let em = self.em();
        let numerals = disc.numerals * em;
        let mut column = discs::Column::new(self.tuning(), em, corner, copies);
        let reached = (badge::PLAQUE_GOLD, badge::PLAQUE_BORDER, badge::PLAQUE_INK);
        let later = (
            badge::COUNTER_DISC_RIM,
            badge::COUNTER_DISC,
            color::WAY_DISABLED_INK,
        );
        let levels = object.class_level().into_iter().flat_map(|current| {
            (1..=object.class_level_count().unwrap_or(current)).map(move |level| {
                let (fill, edge, ink) = if level <= current { reached } else { later };
                let count = i64::from(level);
                (
                    Disc {
                        count,
                        ink,
                        sign: None,
                    },
                    fill,
                    edge,
                )
            })
        });
        let counters =
            counters(object).map(|shown| (shown, badge::COUNTER_DISC, badge::COUNTER_DISC_RIM));
        let signed = builder.colourblind();
        let max_width = 2.0 * corner.x;
        for (shown, fill, edge) in levels.chain(counters) {
            let label = Label::counter(shown, signed);
            let (numerals, width) = self.fit_label(
                &label,
                numerals,
                disc.padding * em,
                disc.size * em,
                max_width,
            );
            let Some((at, size)) = column.next(width) else {
                break;
            };
            let plate = Plate {
                at,
                size,
                radius: size.y / 2.0,
                border: disc.border * em,
                fill,
                edge,
                numerals,
            };
            if !self.badge(&plate, (None, &label), (card, on), left, builder) {
                break;
            }
        }
    }

    /// Writes a `MarkBadge` icon (untap lock, adventure book, warp, earthbend or monstrous mark)
    /// onto `card` in its top-left corner, or `nth` badges to the right of it: a counter's panel
    /// with the icon in gold. Nothing is written before the icon's sprite arrives.
    fn write_corner_icon(
        &self,
        sprite: Option<Sprite>,
        (corner, nth): (Vec2, u8),
        (card, on): (Affine3A, &On),
        left: &mut usize,
        builder: &mut FrameBuilder,
    ) {
        let Some(sprite) = sprite else { return };
        let lock = self.tuning().lock;
        if *left < 2 {
            return;
        }
        *left -= 2;
        let (icon, border, raise) = (
            lock.icon * self.em(),
            lock.border * self.em(),
            self.raise(&on.pose),
        );
        let size = Vec2::new(
            icon + (lock.padding_left + lock.padding_right) * self.em() + 2.0 * border,
            lock.height * self.em(),
        );
        let top_left = Vec2::new(
            -corner.x + lock.left * self.em() + f32::from(nth) * (size.x + lock.left * self.em()),
            corner.y - lock.top * self.em(),
        );
        let at = top_left + Vec2::new(size.x, -size.y) / 2.0;
        builder.draw(
            on.band,
            Draw::panel(
                quad(card, at, size, raise),
                faded(badge::COUNTER, on.opacity),
                faded(color::METAL_BRIGHT, on.opacity),
                size,
                lock.radius * self.em(),
                border,
            ),
        );
        let middle = Vec2::new(
            top_left.x + border + lock.padding_left * self.em() + icon / 2.0,
            at.y,
        );
        builder.draw_over(
            on.band,
            Draw::icon(
                quad(card, middle, Vec2::splat(icon), 2.0 * raise),
                faded(color::GOLD, on.opacity),
                sprite,
            ),
        );
    }

    /// How wide `label` is with numerals `numerals` millimetres high.
    fn width(&self, label: &Label, numerals: f32) -> f32 {
        let points: f32 = label
            .pieces()
            .iter()
            .map(|piece| self.pieces[piece.glyph].width)
            .sum();
        points * numerals / self.style().size
    }

    /// Fits `label` into a badge between `min_width` and `max_width`, shrinking its numeral
    /// height proportionally only when the unscaled label plus `padding` on each side would
    /// exceed `max_width`.
    fn fit_label(
        &self,
        label: &Label,
        numerals: f32,
        padding: f32,
        min_width: f32,
        max_width: f32,
    ) -> (f32, f32) {
        let natural = self.width(label, numerals);
        let max_text = (max_width - 2.0 * padding).max(0.0);
        let scale = if natural > max_text && natural > 0.0 {
            max_text / natural
        } else {
            1.0
        };
        let width = (natural * scale + 2.0 * padding)
            .max(min_width)
            .min(max_width);
        (numerals * scale, width)
    }

    /// Writes `plate` and, centred on it, `name` if any and then `label`, onto `card`, taking
    /// from the card's `left` budget first and any overflow from the frame's shared text pool.
    /// Returns whether the records fit.
    fn badge(
        &self,
        plate: &Plate,
        (name, label): (Option<&Name>, &Label),
        (card, on): (Affine3A, &On),
        left: &mut usize,
        builder: &mut FrameBuilder,
    ) -> bool {
        let bars = if builder.colourblind() {
            label.tone_bar_count()
        } else {
            0
        };
        let records = 1
            + bars
            + name.map_or(0, |name| name.block.glyphs.len())
            + label
                .pieces()
                .iter()
                .map(|piece| self.pieces[piece.glyph].glyphs.len())
                .sum::<usize>();
        let from_card = records.min(*left);
        let overflow = records - from_card;
        if overflow > 0 && !builder.take_text_room(overflow) {
            return false;
        }
        *left -= from_card;
        panel(plate, (card, on, self.raise(&on.pose)), builder);
        let width = name.map_or(0.0, Name::width) + self.width(label, plate.numerals);
        let mut x = plate.at.x - width / 2.0;
        if let Some(name) = name {
            let pen = Vec2::new(x, plate.at.y + name.size / 2.0);
            let glyphs = (name.block, name.style, name.size / name.style.size);
            self.text(glyphs, pen, name.ink, (card, on), builder);
            x += name.width();
        }
        // Millimetres per point, and the text box's top left corner.
        let k = plate.numerals / self.style().size;
        let mut pen = Vec2::new(x, plate.at.y + plate.numerals / 2.0);
        let mut run: Option<(Tone, [u8; 4], Vec2, Vec2)> = None;
        for &piece in label.pieces() {
            let block = &self.pieces[piece.glyph];
            let bounds = self.text(
                (block, self.style(), k),
                pen,
                piece.ink,
                (card, on),
                builder,
            );
            if bars > 0 {
                if let Some((tone, ink, min, max)) = run {
                    if tone == piece.tone {
                        if let Some((b_min, b_max)) = bounds {
                            run = Some((tone, ink, min.min(b_min), max.max(b_max)));
                        }
                    } else {
                        self.write_tone_bar(
                            tone,
                            ink,
                            (min, max),
                            plate.numerals,
                            (card, on),
                            builder,
                        );
                        run = bounds
                            .filter(|_| piece.tone != Tone::Printed)
                            .map(|(b_min, b_max)| (piece.tone, piece.ink, b_min, b_max));
                    }
                } else if piece.tone != Tone::Printed
                    && let Some((b_min, b_max)) = bounds
                {
                    run = Some((piece.tone, piece.ink, b_min, b_max));
                }
            }
            pen.x += block.width * k;
        }
        if let Some((tone, ink, min, max)) = run {
            self.write_tone_bar(tone, ink, (min, max), plate.numerals, (card, on), builder);
        }
        true
    }

    /// Draws the colourblind overline or underline for a raised or lowered number's glyphs.
    fn write_tone_bar(
        &self,
        tone: Tone,
        ink: [u8; 4],
        (min, max): (Vec2, Vec2),
        numerals: f32,
        (card, on): (Affine3A, &On),
        builder: &mut FrameBuilder,
    ) {
        let plaque = self.tuning().plaque;
        let thickness = plaque.bar_thickness * numerals;
        let gap = plaque.bar_gap * numerals;
        let y = match tone {
            Tone::Up => max.y + gap + thickness / 2.0,
            Tone::Down => min.y - gap - thickness / 2.0,
            Tone::Printed => return,
        };
        let at = Vec2::new(f32::midpoint(min.x, max.x), y);
        let size = Vec2::new(max.x - min.x, thickness);
        let raise = self.raise(&on.pose);
        builder.draw_over(
            on.band,
            Draw::panel(
                quad(card, at, size, 2.0 * raise),
                faded(ink, on.opacity),
                [0; 4],
                size,
                0.0,
                0.0,
            ),
        );
    }

    /// Writes the glyphs of `block`, shaped in `style` and drawn at `k` millimetres a point,
    /// with the top left corner of its text box at `pen`, in `ink`, onto `card`. Returns their
    /// bounding box in card-local millimetres if any glyph was drawn.
    fn text(
        &self,
        (block, style, k): (&Block, TypeStyle, f32),
        pen: Vec2,
        ink: [u8; 4],
        (card, on): (Affine3A, &On),
        builder: &mut FrameBuilder,
    ) -> Option<(Vec2, Vec2)> {
        self.glyphs(style, &block.glyphs, (pen, k, ink), (card, on), builder)
    }

    /// Writes `glyphs`, shaped in `style`, onto `card` in `ink`, with their text box's top
    /// left corner at `pen` on the card's face and `k` millimetres to the point. They lie on the
    /// panel written just before them, so they are drawn over it (`FrameBuilder::draw_over`).
    /// Returns their bounding box in card-local millimetres if any glyph was drawn.
    fn glyphs(
        &self,
        style: TypeStyle,
        glyphs: &[PlacedGlyph],
        (pen, k, ink): (Vec2, f32, [u8; 4]),
        (card, on): (Affine3A, &On),
        builder: &mut FrameBuilder,
    ) -> Option<(Vec2, Vec2)> {
        let scale = self.scale;
        let raise = self.raise(&on.pose);
        let mut bounds: Option<(Vec2, Vec2)> = None;
        for glyph in glyphs {
            let Some(placed) = self
                .glyphs
                .get(glyph_key(glyph.font, style, scale, glyph.glyph))
            else {
                continue;
            };
            let [_, _, w, h] = placed.rect;
            let size = Vec2::new(f32::from(w), f32::from(h)) / scale * k;
            let top_left = Vec2::new(
                glyph.x + f32::from(placed.bearing[0]) / scale,
                glyph.y + f32::from(placed.bearing[1]) / scale,
            );
            let at = pen
                + Vec2::new(
                    top_left.x * k + size.x / 2.0,
                    -top_left.y * k - size.y / 2.0,
                );
            let half = size / 2.0;
            bounds = Some(match bounds {
                Some((min, max)) => (min.min(at - half), max.max(at + half)),
                None => (at - half, at + half),
            });
            builder.draw_over(
                on.band,
                Draw::glyph(
                    quad(card, at, size, 2.0 * raise),
                    faded(ink, on.opacity),
                    Sprite {
                        page: placed.page,
                        rect: placed.rect,
                    },
                ),
            );
        }
        bounds
    }
}

/// The transform of a quad of `size` millimetres lying `height` above the face of `card`, its
/// middle at `at` on the face.
fn quad(card: Affine3A, at: Vec2, size: Vec2, height: f32) -> Affine3A {
    card * Affine3A::from_scale_rotation_translation(
        size.extend(1.0),
        Quat::IDENTITY,
        at.extend(height),
    )
}

/// Writes `plate`'s rounded panel onto `card`, `raise` millimetres above its face.
fn panel(plate: &Plate, (card, on, raise): (Affine3A, &On, f32), builder: &mut FrameBuilder) {
    builder.draw(
        on.band,
        Draw::panel(
            quad(card, plate.at, plate.size, raise),
            faded(plate.fill, on.opacity),
            faded(plate.edge, on.opacity),
            plate.size,
            plate.radius,
            plate.border,
        ),
    );
}

/// `color` with its alpha scaled by `opacity`.
fn faded(color: [u8; 4], opacity: f32) -> [u8; 4] {
    let [red, green, blue, alpha] = color;
    let alpha = (f32::from(alpha) * opacity.clamp(0.0, 1.0)).round() as u8;
    [red, green, blue, alpha]
}

/// Whether `object` has `designation`.
fn designated(object: &ObjectView, designation: DesignationView) -> bool {
    object.designations.contains(&designation)
}

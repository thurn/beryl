//! Chapter progress on a Saga and the chapter numeral on its triggered ability.

use glam::{Affine3A, Vec2};
use kit_base::tokens::{badge, color};
use kit_frame::frame::FrameBuilder;
use vellum_protocol::protocol::{Counter, ObjectView};

use super::{BUDGET, Badges, Label, On, Plate};

impl Badges {
    /// Places the chapters down the left edge of the Saga, with the current one
    /// in gold. The lore count on the other edge remains available as a number.
    pub(super) fn write_saga(
        &self,
        object: &ObjectView,
        chapters: u8,
        (card, on): (Affine3A, &On),
        left: &mut usize,
        builder: &mut FrameBuilder,
    ) {
        let lore = object
            .counters
            .iter()
            .find(|counter| counter.kind == Counter::Lore)
            .map_or(0, |counter| counter.count);
        let corner = self.sizes().card.half();
        let em = self.em();
        let tuning = self.tuning();
        let progress = tuning.progress;
        let step = progress.span * corner.y / f32::from(chapters.saturating_sub(1).max(1));
        let height = (progress.height * em).min(step * progress.max_fill);
        let current = u8::try_from(lore)
            .ok()
            .filter(|&lore| (1..=chapters).contains(&lore));
        // Reserve room for the current chapter before spending records on the others.
        for number in current
            .into_iter()
            .chain((1..=chapters).filter(|n| Some(*n) != current))
        {
            let (ink, fill, edge) = if Some(number) == current {
                (badge::PLAQUE_INK, color::GOLD, badge::PLAQUE_BORDER)
            } else if i64::from(number) < lore {
                (color::GOLD, badge::COUNTER, color::METAL_BRIGHT)
            } else {
                (
                    badge::COUNTER_DISC_INK,
                    badge::COUNTER_DISC,
                    badge::COUNTER_DISC_RIM,
                )
            };
            let label = Label::roman(number, ink);
            let offset = f32::from(number - 1) * step;
            let numerals = height * progress.numeral_scale;
            let width = (self.width(&label, numerals) + 2.0 * progress.padding * em).max(height);
            let plate = Plate {
                at: Vec2::new(
                    -corner.x + progress.left * em + width / 2.0,
                    progress.first * corner.y - offset,
                ),
                size: Vec2::new(width, height),
                radius: (tuning.plaque.radius * em).min(height / 2.0),
                border: tuning.disc.border * em,
                fill,
                edge,
                numerals,
            };
            if !self.badge(&plate, (None, &label), (card, on), left, builder) {
                break;
            }
        }
    }

    /// The numeral on a chapter's stack card, centered at its foot.
    pub(in crate::table) fn write_chapter_trigger(
        &self,
        chapter: u8,
        on: &On,
        builder: &mut FrameBuilder,
    ) {
        if !self.shaped() {
            return;
        }
        let em = self.em();
        let tuning = self.tuning().plaque;
        let label = Label::roman(chapter, badge::PLAQUE_INK);
        let numerals = tuning.numerals * em;
        let height = tuning.height * em;
        let width = (self.width(&label, numerals) + 2.0 * tuning.padding * em).max(height);
        let plate = Plate {
            // Centered on the bottom edge, below the stack card's rules text.
            at: Vec2::new(0.0, -self.sizes().card.half().y),
            size: Vec2::new(width, height),
            radius: tuning.radius * em,
            border: tuning.border * em,
            fill: color::GOLD,
            edge: badge::PLAQUE_BORDER,
            numerals,
        };
        let mut left = BUDGET;
        let _ = self.badge(
            &plate,
            (None, &label),
            (on.pose.upward(), on),
            &mut left,
            builder,
        );
    }
}

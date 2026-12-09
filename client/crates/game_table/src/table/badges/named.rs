//! Named counter badges in rows above the power/toughness plaque.

use game_art::badges::Label;
use glam::{Affine3A, Vec2};
use vellum_protocol::protocol::ObjectView;

use kit_base::tokens::{badge, color};
use kit_frame::frame::FrameBuilder;
use kit_text::text::{Block, TypeStyle};

use super::{Badges, On, Plate};

/// `name` as a named counter's badge shows it: whole up to six letters, and otherwise its first
/// five and an ellipsis (`NamedCounterBadge` in `ui/src/components/Card.tsx`).
#[must_use]
pub fn counter_label(name: &str) -> String {
    if name.chars().count() > 6 {
        name.chars().take(5).chain(['\u{2026}']).collect()
    } else {
        name.to_owned()
    }
}

/// A named counter's label before its count: its shaped name, drawn `size` millimetres high
/// in `ink`, and the gap after it.
pub(super) struct Name<'a> {
    pub block: &'a Block,
    /// The style the name was shaped in.
    pub style: TypeStyle,
    pub size: f32,
    pub gap: f32,
    pub ink: [u8; 4],
}

impl Name<'_> {
    /// Its width with the gap, in millimetres.
    pub(super) fn width(&self) -> f32 {
        self.block.width * self.size / self.style.size + self.gap
    }
}

impl Badges {
    /// Writes a badge for each named counter on `object` onto `card`, left to right in rows
    /// above the plaque, each its shortened name and then its count, as the web's
    /// `.card-named-counters` stands them: a badge that would pass the card's right edge
    /// starts a row above (`flex-wrap: wrap-reverse`). A counter whose name is not shaped yet,
    /// too wide for a row of its own or past the card's records, is left out with the ones
    /// after it, so that no later badge stands where it would have.
    pub(super) fn write_named(
        &self,
        object: &ObjectView,
        corner: Vec2,
        (card, on): (Affine3A, &On),
        left: &mut usize,
        builder: &mut FrameBuilder,
    ) {
        let mut x = -corner.x + self.tuning().counter.left * self.em();
        let end = corner.x - self.tuning().counter.named_right * self.em();
        let numerals = self.tuning().counter.numerals * self.em();
        let height = self.tuning().counter.height * self.em();
        let start = x;
        let mut bottom = -corner.y + self.tuning().counter.named_bottom * self.em();
        for counter in object
            .named_counters
            .iter()
            .filter(|counter| counter.count != 0)
        {
            let Some(block) = self.name(&counter.name) else {
                break;
            };
            let name = Name {
                block,
                style: self.name_style(),
                size: self.tuning().counter.name * self.em(),
                gap: self.tuning().counter.name_gap * self.em(),
                ink: color::TYPE,
            };
            let mut label = Label::default();
            label.number(counter.count, color::TYPE);
            let fixed = name.width() + 2.0 * self.tuning().counter.padding * self.em();
            let max_text = end - start - fixed;
            if max_text <= 0.0 {
                break;
            }
            let (badge_numerals, text_width) = self.fit_label(&label, numerals, 0.0, 0.0, max_text);
            let width = fixed + text_width;
            if x + width > end {
                x = start;
                bottom += height + self.tuning().counter.gap * self.em();
            }
            let plate = Plate {
                at: Vec2::new(x + width / 2.0, bottom + height / 2.0),
                size: Vec2::new(width, height),
                radius: self.tuning().counter.radius * self.em(),
                border: self.tuning().counter.border * self.em(),
                fill: badge::COUNTER,
                edge: color::METAL_BRIGHT,
                numerals: badge_numerals,
            };
            if !self.badge(&plate, (Some(&name), &label), (card, on), left, builder) {
                break;
            }
            x += width + self.tuning().counter.gap * self.em();
        }
    }
}

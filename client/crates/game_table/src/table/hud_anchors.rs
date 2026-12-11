//! The arranged table and layout boxes which the HUD can anchor to.

use glam::Vec2;
use kit_base::geometry::Rect;
use kit_frame::frame::{Anchor, ElementId, FrameBuilder};
use vellum_protocol::protocol::Side;

use super::Table;

/// Reserved ids for table containers that have no draw records.
const HUD_ANCHOR_IDS: u32 = 1 << 23;

/// The offset of the first id of the third side's nodes from `HUD_ANCHOR_IDS`, past the ids
/// the life orbs' targets and faces take.
const FURTHER_SIDES: usize = 64;

/// A table container or layout box with no draw records of its own.
#[derive(Clone, Copy)]
pub enum HudAnchor {
    Life(Side),
    Pool(Side),
    BackStrip(Side),
    Middle,
    CombatBanner,
}

impl HudAnchor {
    /// The stable scene id of this layout node. The two-player table's eight nodes take the
    /// first eight ids: both lives, both pools, both back strips, the middle and the combat
    /// banner. Each later side's three nodes follow from `FURTHER_SIDES`, in that order, past
    /// the life orbs' ids (`orb::target_id`), which share the range.
    #[must_use]
    pub fn id(self) -> ElementId {
        let per_side = |kind: usize, side: Side| match side.index() {
            index @ 0..2 => 2 * kind + index,
            index => FURTHER_SIDES + 3 * (index - 2) + kind,
        };
        let index = match self {
            Self::Life(side) => per_side(0, side),
            Self::Pool(side) => per_side(1, side),
            Self::BackStrip(side) => per_side(2, side),
            Self::Middle => 6,
            Self::CombatBanner => 7,
        };
        #[expect(clippy::cast_possible_truncation, reason = "a few dozen layout nodes")]
        ElementId(HUD_ANCHOR_IDS + index as u32)
    }

    /// An anchor to a point in this layout box.
    #[must_use]
    pub fn at(self, at: Vec2, align: Vec2, offset: Vec2) -> Anchor {
        Anchor::new(self.id(), at, align, offset)
    }
}

impl Table {
    /// The life orb's centre before the art's offset to its numeral.
    #[must_use]
    pub fn life_centre(&self, side: Side) -> Vec2 {
        self.camera()
            .window
            .size
            .screen(self.layout().region(side).anchor.life)
    }

    /// The point the step banner hangs from (`HudAnchor::CombatBanner`): the middle of the
    /// window's width, at the height of the opponent's player.
    #[must_use]
    pub fn combat_banner_point(&self) -> Vec2 {
        Vec2::new(
            self.camera().window.size.width / 2.0,
            self.profile().player_centre(Side::OPPONENT).y,
        )
    }

    /// The box banners cross (`HudAnchor::Middle`), in logical points: the band between the
    /// two players' permanents in a banded layout, and the whole window otherwise.
    #[must_use]
    pub fn middle(&self) -> Rect {
        let window = self.camera().window.size;
        let mut middle = Rect {
            width: window.width,
            height: window.height,
            ..Rect::default()
        };
        if let Some(bands) = self.layout().bands {
            middle.y = bands.middle.top;
            middle.height = bands.middle.height;
        }
        middle
    }

    /// The point of a pool's box that stands beside its player's life orb.
    #[must_use]
    pub fn pool_align(&self) -> Vec2 {
        (self.profile().data().table.banded).map_or(Vec2::new(1.0, 0.5), |banded| banded.pool_align)
    }

    /// Registers the life positions for the screen layer and, while HUD floats are visible,
    /// the rest of their stationary anchors. Only rows with hidden cards need a count position.
    pub fn write_hud_anchors(&self, builder: &mut FrameBuilder<'_>, floats_visible: bool) {
        let layout = self.layout();
        let window = self.camera().window.size;
        let mut register = |node: HudAnchor, bounds| builder.anchor_node(node.id(), bounds);
        for (side, region) in layout.regions.iter() {
            register(HudAnchor::Life(side), point(self.life_centre(side)));
            if floats_visible {
                let pool = region.anchor.pool;
                register(HudAnchor::Pool(side), point(window.screen(pool)));
            }
        }
        if !floats_visible {
            return;
        }
        if let Some(bands) = layout.bands {
            for (side, back) in [
                (Side::YOU, bands.your_back),
                (Side::OPPONENT, bands.opponent_back),
            ] {
                register(
                    HudAnchor::BackStrip(side),
                    Rect {
                        x: bands.left,
                        y: back.top,
                        width: bands.right - bands.left,
                        height: back.height,
                    },
                );
            }
        }
        register(HudAnchor::Middle, self.middle());
        register(HudAnchor::CombatBanner, point(self.combat_banner_point()));
    }
}

fn point(at: Vec2) -> Rect {
    Rect {
        x: at.x,
        y: at.y,
        ..Rect::default()
    }
}

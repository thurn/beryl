//! Board regions: the part of the table each player's battlefield rows, piles, hand and HUD
//! anchors stand in.
//!
//! A region is a rectangle on the table plane, `Upright` (the way the viewer's rows face) or
//! `Turned` (half a turn about the table's centre, the way an opponent across the table faces),
//! with a uniform scale. The layout's rows (`Layout::creatures`, `lands` and `others`) are
//! written for the viewer's region, and each region places them through `Region::row_y`. The
//! two-player table is two regions: the viewer's `Upright` near half and the opponent's
//! `Turned` far half.

use std::ops::{Index, IndexMut};

use glam::Vec2;
use kit_base::geometry::Rect;
use vellum_protocol::protocol::Side;

use super::{FittedSide, HandData, PlayerAnchor};

/// The most players a game seats, as the rules engine's `Seat::MAX` says, and so the most
/// regions a table has.
pub const MAX_SIDES: usize = 6;

/// Which way a region's rows face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Orientation {
    /// As the viewer's rows face: the back rows toward the bottom of the window.
    #[default]
    Upright,
    /// Half a turn about the table's centre: the back rows toward the top of the window.
    Turned,
}

/// One player's part of the table.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Region {
    /// The rectangle of the table plane the region covers, in millimetres.
    pub area: Rect,
    pub orientation: Orientation,
    /// How large the region's rows are against the viewer's.
    pub scale: f32,
    /// How far the region squeezes the rows written for the viewer's region across the table:
    /// a row's limits and centre at `x` stand at `offset.x + x * squeeze`. A region as wide as
    /// the table squeezes them by 1; one of two regions side by side, by about a half. Its
    /// cards keep their size, and the row fitting shrinks them as far as its room needs.
    pub squeeze: f32,
    /// How far the region's rows are moved on the table, after they are scaled and turned, in
    /// millimetres. Both regions of the two-player table turn about the table's centre, so
    /// neither moves.
    pub offset: Vec2,
    /// Where each pile lies: the point of the screen, in normalized device coordinates, over
    /// which its bottom card's centre lies on the table, in the order library, graveyard and
    /// exile.
    pub piles: [Vec2; 3],
    /// How large a pile's cards are against a card's printed size.
    pub pile_scale: f32,
    /// Where the player's life total and unspent mana stand on the screen.
    pub anchor: PlayerAnchor,
    /// Where the player's hand stands relative to the camera.
    pub hand: HandData,
    /// The region's rows and piles, if a projection fit supplies them.
    pub fitted: Option<FittedSide>,
}

impl Region {
    /// The table y of a row that the layout places at `y` in the viewer's region.
    #[must_use]
    pub fn row_y(&self, y: f32) -> f32 {
        let turned = match self.orientation {
            Orientation::Upright => y,
            Orientation::Turned => -y,
        };
        self.offset.y + turned * self.scale
    }

    /// The limits and centre of a row the layout writes as `area` for the viewer's region, in
    /// this region, across the table. Its height is `row_y`'s.
    #[must_use]
    pub fn row_area(&self, area: super::RowArea) -> super::RowArea {
        let across = |x: f32| self.offset.x + x * self.squeeze;
        super::RowArea {
            y: area.y,
            left: across(area.left),
            right: across(area.right),
            centre: area.centre.map(across),
        }
    }

    /// The left and right edges of the region on the screen, in logical points, where
    /// `camera` shows the middle of its height.
    #[must_use]
    pub fn screen_edges(&self, camera: &super::Camera) -> (f32, f32) {
        let y = self.area.y + self.area.height / 2.0;
        let at = |x: f32| camera.to_screen(glam::Vec3::new(x, y, 0.0)).x;
        (at(self.area.x), at(self.area.x + self.area.width))
    }

    /// Whether the region faces the viewer across the table.
    #[must_use]
    pub fn turned(&self) -> bool {
        self.orientation == Orientation::Turned
    }
}

/// One value for each side that has a region, indexed by `Side`. It holds at most
/// `MAX_SIDES` values without allocating, so a layout or HUD input that holds one stays `Copy`
/// and a frame that reads it allocates nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PerSide<T> {
    values: [T; MAX_SIDES],
    len: u8,
}

impl<T: Copy + Default> PerSide<T> {
    /// A value for each of the first `len` sides, from `value`.
    ///
    /// # Panics
    ///
    /// If `len` is more than `MAX_SIDES`.
    #[must_use]
    pub fn from_fn(len: usize, mut value: impl FnMut(Side) -> T) -> Self {
        assert!(len <= MAX_SIDES, "a table has at most {MAX_SIDES} sides");
        let mut values = [T::default(); MAX_SIDES];
        for (index, slot) in values.iter_mut().enumerate().take(len) {
            *slot = value(side(index));
        }
        Self {
            values,
            len: u8::try_from(len).expect("checked above"),
        }
    }

    /// The same `value` for each of the first `len` sides.
    #[must_use]
    pub fn filled(len: usize, value: T) -> Self {
        Self::from_fn(len, |_| value)
    }
}

impl<T> PerSide<T> {
    /// How many sides have a value.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    /// Whether no side has a value.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Each side that has a value, the viewer first.
    pub fn sides(&self) -> impl ExactSizeIterator<Item = Side> + use<T> {
        (0..self.len()).map(side)
    }

    /// The values, the viewer's first.
    #[must_use]
    pub fn as_slice(&self) -> &[T] {
        &self.values[..self.len()]
    }

    /// The values, the viewer's first.
    pub fn as_mut_slice(&mut self) -> &mut [T] {
        let len = self.len();
        &mut self.values[..len]
    }

    /// Each side with its value, the viewer first.
    pub fn iter(&self) -> impl Iterator<Item = (Side, &T)> {
        self.as_slice()
            .iter()
            .enumerate()
            .map(|(index, value)| (side(index), value))
    }

    /// The value for `side`, if it has one.
    #[must_use]
    pub fn get(&self, side: Side) -> Option<&T> {
        self.as_slice().get(side.index())
    }
}

impl<T: Copy + Default> Default for PerSide<T> {
    fn default() -> Self {
        Self::filled(0, T::default())
    }
}

impl<T> Index<Side> for PerSide<T> {
    type Output = T;

    fn index(&self, side: Side) -> &T {
        &self.as_slice()[side.index()]
    }
}

impl<T> IndexMut<Side> for PerSide<T> {
    fn index_mut(&mut self, side: Side) -> &mut T {
        &mut self.as_mut_slice()[side.index()]
    }
}

/// The side at `index`.
fn side(index: usize) -> Side {
    Side::new(u8::try_from(index).expect("at most `MAX_SIDES` sides"))
}

/// The regions of a table, by side.
pub type Regions = PerSide<Region>;

/// What a region holds besides its place on the table: its piles and their scale, its HUD
/// anchors and its hand.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Seated {
    pub(crate) piles: [Vec2; 3],
    pub(crate) pile_scale: f32,
    pub(crate) anchor: PlayerAnchor,
    pub(crate) hand: HandData,
}

/// The two-player table: the viewer's `Upright` near half of the camera's required rectangle
/// (`required`, its lowest and highest corners) and the opponent's `Turned` far half.
pub(crate) fn two_players(required: [Vec2; 2], [you, opponent]: [Seated; 2]) -> Regions {
    let [low, high] = required;
    let half = |bottom: f32, top: f32| Rect {
        x: low.x,
        y: bottom,
        width: high.x - low.x,
        height: top - bottom,
    };
    let region = |area, orientation, seated: Seated| Region {
        area,
        orientation,
        scale: 1.0,
        squeeze: 1.0,
        offset: Vec2::ZERO,
        piles: seated.piles,
        pile_scale: seated.pile_scale,
        anchor: seated.anchor,
        hand: seated.hand,
        fitted: None,
    };
    let regions = [
        region(half(low.y, 0.0), Orientation::Upright, you),
        region(half(0.0, high.y), Orientation::Turned, opponent),
    ];
    PerSide::from_fn(2, |side| regions[side.index()])
}

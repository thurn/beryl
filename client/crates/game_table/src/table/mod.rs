//! The 3D table: its space, the camera, and where each game object rests (docs/vellum-3d.md,
//! "The table").
//!
//! Units are millimetres. The table is the plane z = 0; x runs to the viewer's right, y away
//! from the viewer toward the opponent, and z up toward the camera. A card mesh is a card's
//! printed size (`card.json`, which the camera carries as `CameraData::card`), centred on the
//! origin in the plane z = 0 with its face toward +z, so a pose's scale of 1 is a card's real
//! size.

pub mod ambient;
pub mod badges;
mod clearance;
mod drop_regions;
mod focus;
pub use drop_regions::DropZone;
pub use focus::Focus;
mod hands;
pub use hands::HandFits;
mod hud_anchors;
pub use hud_anchors::HudAnchor;
pub mod labels;
pub mod lifted;
mod location;
mod look;
mod own;
pub(crate) mod pile;
mod pile_names;
mod place;
mod region;
pub use region::{MAX_SIDES, Orientation, PerSide, Region, Regions};
pub(crate) use region::{Seated, two_players};
mod region_fit;
mod revealed;
mod rows;
mod scene;
mod scry_glow;
mod shadows;
mod shown;
mod stack;
mod tray;
mod tray_layout;

use glam::Vec2;
use vellum_protocol::protocol::{PlayerView, RowName, Side, ZoneName};

use crate::profiles::TableBands;
pub use clearance::row_area;
use kit_base::data::profiles::Play;
pub use kit_base::data::profiles::TableStyle;
use kit_base::geometry::Rect;
pub use kit_space::camera::{Camera, CameraData};
pub use look::{Dress, Look};
pub use pile::{PILE_IDS, PILE_SLOTS, PileShown};
pub use pile_names::{pile_name, pile_names};
pub use place::{
    ContainerDecision, Placement, ROWS, Rest, RowDecision, Rows, Scroll, Scroller, place,
};
pub use place::{
    Group, MOST_CREATURES_UNPILED, NO_GROUP, PileRules, Zones, Zooms, arrival, blocked,
    blocking_rows, host_slot,
};
pub use place::{
    has_attachments, in_hand_fan, names_host, prepare_row, row_of, row_slots, stack_slots,
    tucked_cards, zone_members,
};
pub use region_fit::{
    FittedPiles, FittedRegions, FittedRow, FittedSide, FittedSidePiles, RegionFit, RegionPolicy,
    RowProjection, RowZoom, ScreenProjection, TabletopShade,
};
pub use rows::{Beneath, Groups, NameIds, RowChange, SameName, grouped, reposed};
pub use scene::{ABILITY_IDS, Motion, RecordAt, Table, Turn};
pub use scene::{Objects, PileCount, ZoneChange, ability_track};
pub use shown::{Moves, Relaid};
pub(crate) use stack::{CentredStack, StackPlacement};
pub use stack::{FIRST_STACK_COUNT, OnStack, on_stack};
pub use tray::PromptCover;
pub use tray_layout::{
    Across, Held, Second, TrayKind, TrayPoses, TraySpace, landing, tray, tray_area, tray_boxes,
};

use kit_base::tokens::type_style;
pub use location::Place;

/// What element names call `side`'s player: "You", "Opponent", and each later opponent by the
/// seat after the viewer they sit in, as "Opponent 2". On-screen text calls every opponent
/// "Opponent"; these names only keep each player's elements apart.
#[must_use]
pub const fn side_label(side: Side) -> &'static str {
    const LABELS: [&str; MAX_SIDES] = [
        "You",
        "Opponent",
        "Opponent 2",
        "Opponent 3",
        "Opponent 4",
        "Opponent 5",
    ];
    LABELS[side.index()]
}

/// `side_label` as a possessive in lower case: "your", "opponent's", "opponent 2's".
#[must_use]
pub const fn side_possessive(side: Side) -> &'static str {
    const LABELS: [&str; MAX_SIDES] = [
        "your",
        "opponent's",
        "opponent 2's",
        "opponent 3's",
        "opponent 4's",
        "opponent 5's",
    ];
    LABELS[side.index()]
}

/// Half the line height of a life total in logical points.
pub const HALF_LIFE: f32 = type_style::TITLE.size * type_style::TITLE.line_height / 2.0;

pub use kit_base::geometry::{RowWindow, Window};

/// Whether a card resting at `place` takes the pointer, once it is face up and the viewer knows
/// its name: one on the battlefield (including cards tucked under a permanent in exile), on the
/// stack or in the viewer's hand. A pile is one element, so no card in it does. The table
/// leaves out a face-up card with no name, such as a copy of a face-down creature, because
/// every interactive element has a name.
#[must_use]
pub fn takes_pointer(place: Place) -> bool {
    matches!(
        place,
        Place::Card {
            zone: ZoneName::Battlefield | ZoneName::Stack,
            ..
        } | Place::Card {
            zone: ZoneName::Exile,
            row: Some(_),
            ..
        } | Place::Card {
            zone: ZoneName::Hand,
            side: Side::YOU,
            ..
        }
    )
}

/// The band of the table one battlefield row lies in, on the viewer's side: the cards' centre
/// line and the left and right limits their edges stay inside.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RowArea {
    pub y: f32,
    pub left: f32,
    pub right: f32,
    /// Where across the table a row with room to spare is centred, as near as its limits let
    /// it be; none for a row laid from its left limit. The web interface centres only the
    /// creatures' row, on the stage's middle; the lands run from the table's edge inward and the
    /// other permanents from the middle outward (`sideRows` in `ui/src/game/battlefield.ts`), so
    /// a permanent that leaves one of those rows moves only the cards to its right.
    pub centre: Option<f32>,
}

/// Where a hand stands relative to the camera, after fitting the selected profile.
/// The middle of the edge of each card nearest the screen's middle (the viewer's cards' top
/// edges, the opponent's bottom edges) lies on one circle, whatever the hand's size, so a
/// crowded hand turns and sinks less for each card than a spread one, as Arena's does.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HandData {
    /// How far in front of the eye the first card stands, in millimetres.
    pub depth: f32,
    /// How much nearer the eye each card stands than the one before it, in millimetres.
    pub step_depth: f32,
    /// A card's height on screen, as a fraction of the window's height.
    pub height: f32,
    /// The height of the middle card's inner edge, in normalized device coordinates.
    pub edge: f32,
    /// The radius of the circle, in card widths.
    pub fan_radius: f32,
    /// How far apart the cards' centres stand while the hand has room, in card widths.
    pub spacing: f32,
    /// The widest the outer cards' centres may stand apart before the cards close up, in card
    /// widths.
    pub room: f32,
    /// How far the whole fan leans clockwise, in degrees.
    pub bias_degrees: f32,
    /// The preferred horizontal centre in normalized device coordinates. The opponent's
    /// phone fan stands at the right of their strip.
    pub across: f32,
    /// The right edge the viewer's desktop hand must clear, in logical points.
    pub clear_right: Option<f32>,
    /// How far down the window, in logical points, the desktop hand must clear the HUD.
    pub slide_below: Option<f32>,
    /// The highest the inner edge of the hand's back row may stand, in normalized device
    /// coordinates. Cards that cannot keep a press square below the ceiling scroll into view.
    pub ceiling: f32,
    /// The leftmost any card of a row above the front row may reach, in logical points from
    /// the window's left edge; none where back rows centre on the fan's middle as the front
    /// row does. On the phone it keeps the viewer's piles and Mana button in view.
    pub back_left: Option<f32>,
}

/// Where the stack's items stand, relative to the camera at the right of the screen (`stack`
/// in the layout profile). Distances are in normalized device coordinates' vertical unit, half the
/// window's height, both across and up the screen. The top item stands in front, and each item
/// beneath peeks out above it and to its left. A stack too tall to fit shrinks, all its items
/// alike, and one too tall to leave each item beneath a reachable strip stands in rows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StackData {
    /// How far in front of the eye the bottom item stands, in millimetres.
    pub depth: f32,
    /// How much nearer the eye each item stands than the one beneath it, in millimetres.
    pub step_depth: f32,
    /// An item's height on screen at full size, as a fraction of the window's height.
    pub height: f32,
    /// The distance from the window's right edge to the right edge of the full-size column.
    pub right: f32,
    /// The height of the top item's lower edge, in normalized device coordinates.
    pub foot: f32,
    /// The highest the stack's top may reach, in normalized device coordinates.
    pub top: f32,
    /// How far each item beneath peeks out above the one over it while the stack is short.
    pub step: f32,
    /// The most all the items beneath the top one may peek out together.
    pub reach: f32,
    /// How far each item beneath lies to the left, for each unit it peeks out above.
    pub lean: f32,
    /// How many times the reachable square's side each item beneath keeps uncovered, across
    /// and up, once the stack is too tall to lean and stands in rows.
    pub spare: f32,
    /// The smallest scale of an item in the stack.
    pub least_scale: f32,
}

/// Where one player's parts of the table that are not cards stand on the screen, in normalized
/// device coordinates: the middle of their life total, and the top left corner of their unspent
/// mana. A step about a player starts or ends there.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerAnchor {
    pub life: Vec2,
    pub pool: Vec2,
}

/// Whether the table lays out per-player piles (six) or one shared set of piles (three).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TableShape {
    #[default]
    PerPlayerPiles,
    SharedPiles,
}

impl TableShape {
    /// Chooses the table shape from whether `view` carries a shared library and graveyard.
    #[must_use]
    pub const fn of_view(view: &PlayerView) -> Self {
        if view.shared.is_some() {
            Self::SharedPiles
        } else {
            Self::PerPlayerPiles
        }
    }

    #[must_use]
    pub const fn is_shared(self) -> bool {
        matches!(self, Self::SharedPiles)
    }
}

/// Everything placement needs to know about a layout. Row positions are for the viewer's
/// region; each region places them through `Region::row_y`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub shape: TableShape,
    pub camera: CameraData,
    /// The least strip of an overlapped card left uncovered, in logical points, both across and
    /// along it.
    pub strip: f32,
    /// The creatures' row, toward the middle of the table.
    pub creatures: RowArea,
    /// The back row's left part: lands and other mana sources.
    pub lands: RowArea,
    /// The back row's right part: every other permanent.
    pub others: RowArea,
    /// How far apart cards stand in a row with room to spare, in millimetres.
    pub gap: f32,
    pub(crate) blocker_spacing: f32,
    pub(crate) life_clearance: f32,
    pub(crate) cloth: kit_base::data::profiles::Cloth,
    pub(crate) pile: kit_base::data::profiles::PileGeometry,
    /// How far each copy under the top of a pile of identical permanents peeks out, in
    /// millimetres to the right and away from the viewer.
    pub pile_step: Vec2,
    /// How many creatures a controller needs before alike creatures share piles in their row
    /// (UI Conventions, exception 5), which each profile sets.
    pub creatures_piled_from: usize,
    /// How far each card under a merged permanent peeks out from behind it, to the left and
    /// away from the viewer, as a fraction of a card's width and height: the web interface's
    /// `BENEATH_STEP` (`ui/src/game/placement.ts`).
    pub beneath_step: Vec2,
    /// The preferred strip of an Aura or Equipment behind its host, in card widths.
    pub attachment_peek: f32,
    /// Where each shared pile lies in normalized device coordinates: library, graveyard and exile.
    pub shared_piles: [Vec2; 3],
    /// How large a shared pile's cards are against a card's printed size.
    pub shared_pile_scale: f32,
    /// The space the cards a prompt holds up are laid out in.
    pub tray: TraySpace,
    pub(crate) stack: StackPlacement,
    /// Minimum reachable square for cards and controls, in logical points.
    pub target: f32,
    pub style: TableStyle,
    pub play: Play,
    /// Each player's part of the table, by side: their piles, HUD anchors and hand.
    pub regions: Regions,
    /// The window bands used by features that follow the table.
    pub bands: Option<TableBands>,
    /// In a game of more than two players on a banded layout, the phone pager: which
    /// opponent's board the top half shows, and where each opponent's badge stands.
    pub pager: Option<Pager>,
    pub(crate) camera_area: Option<Rect>,
    /// The room both players' back rows keep free at the battlefield's right, in logical points,
    /// where the prompt's buttons stack upward from the viewer's strip
    /// (`banded::Banded::dock_room`).
    pub(crate) dock_room: f32,
    /// The room both players' back rows keep free at the battlefield's left, in logical points,
    /// where the piles stand in the players' strips and reach down beside those rows
    /// (`banded::Banded::rows_clear_piles`).
    pub(crate) pile_room: f32,
    /// The room the creatures' rows keep free at the battlefield's left, in logical points,
    /// where the phase icon stands at the left end of the middle band
    /// (`banded::Banded::phase_room`).
    pub(crate) phase_room: f32,
    /// Revealed cards' centre in normalized device coordinates and height as a fraction of
    /// the window's height.
    pub(crate) revealed: Option<(Vec2, f32)>,
    pub(crate) region_fit: RegionFit,
    pub(crate) row_zoom: Option<RowZoom>,
    /// The shared piles, anchored at the projected centre of their top cards, if a projection
    /// fit supplies them. Each region holds its own rows and piles (`Region::fitted`).
    pub fitted_piles: Option<FittedPiles>,
    pub(crate) tabletop_shade: Option<TabletopShade>,
}

/// The phone pager of a game of more than two players: the top half of the table shows the
/// board of one opponent, `focus`, and a strip of badges, one for each opponent, stands where
/// the opponent's strip does (`table::focus`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pager {
    /// The opponent whose board the top half shows.
    pub focus: Side,
    /// Each opponent's badge, in logical points, by side. The viewer's entry is empty.
    pub badges: PerSide<Rect>,
}

impl Layout {
    /// Whether the table shows `side`'s board: every side's, except on the phone pager, which
    /// shows only the viewer's and the focused opponent's.
    #[must_use]
    pub fn shows(&self, side: Side) -> bool {
        self.pager
            .is_none_or(|pager| side == Side::YOU || side == pager.focus)
    }

    /// Whether the table draws the objects of `group`: every group, except that the phone
    /// pager draws no opponent's hand, whose size their badge shows, and no board but the
    /// viewer's and the focused opponent's (`shows`).
    #[must_use]
    pub fn shows_group(&self, group: Group) -> bool {
        match group {
            Group::Hand(side) => self.pager.is_none() || side == Side::YOU,
            Group::Row { side, .. }
            | Group::Pile {
                side: Some(side), ..
            } => self.shows(side),
            Group::Pile { side: None, .. } | Group::Stack => true,
        }
    }

    /// `side`'s region.
    #[must_use]
    pub fn region(&self, side: Side) -> &Region {
        &self.regions[side]
    }

    /// The viewer's hand.
    #[must_use]
    pub fn hand(&self) -> &HandData {
        &self.regions[Side::YOU].hand
    }

    /// Whether a permanent with attachments and the cards tucked behind it share a target.
    #[must_use]
    pub fn groups_attachments(&self) -> bool {
        self.bands.is_some()
    }

    /// Whether a card resting at `place` is too small to be pressed on its own: on a banded
    /// layout (the phone's), the lands' rows draw lands at most 40 points wide, under the touch
    /// target, so neither the rows nor the checks give them a target of their own.
    #[must_use]
    pub fn too_small_to_press(&self, place: Place) -> bool {
        self.bands.is_some()
            && matches!(
                place,
                Place::Card {
                    zone: ZoneName::Battlefield,
                    row: Some(RowName::Lands),
                    ..
                }
            )
    }

    /// Whether this zone has its own visible pile in the layout.
    #[must_use]
    pub fn pile_visible(&self, zone: ZoneName) -> bool {
        zone != ZoneName::Exile || self.style.show_optional_piles
    }

    /// The window line the horizontal stack scrolls along, in logical points from the top.
    #[must_use]
    pub fn centred_stack_line(&self) -> Option<f32> {
        match self.stack {
            StackPlacement::Anchored(_) => None,
            StackPlacement::Centred(stack) => Some(stack.middle),
        }
    }

    /// Fits the camera's required rectangle in its region of the window.
    #[must_use]
    pub fn fit(&self, window: Window) -> Camera {
        self.camera_area.map_or_else(
            || Camera::fit(self.camera, window),
            |area| Camera::fit_inside(self.camera, window, area),
        )
    }
}

//! The host-supplied layout profiles and the conditions that select them.

use std::collections::BTreeMap;

use glam::{Vec2, Vec3};
use serde::{Deserialize, Deserializer};

use super::Card;
use super::tuning::{fraction, nonnegative, positive, read, vector};
use crate::geometry::{Insets, Size, Window};
mod screen;
pub use screen::{BugScreen, GalleryArrangement, ScreenMetrics, StartScreen};

pub mod anchored;
mod banded;
mod hud;
mod pile;
mod set;
mod slot;
mod tray;
pub use anchored::Anchored;
pub use banded::{BadgeStrip, Banded, Rows as BandedRows};
pub use hud::{
    FloatingPrompt, Heading, Hud, Incoming, Inspector, InspectorPlace, Piece, ResultLayout,
    SingleRow, WrappedHand,
};
pub use pile::PileGeometry;
pub use set::{FILES, Orientation, Profiles, Touch};
pub use slot::{PlayerSlot, SlotName};
pub use tray::{Fan, PutBack, TrayTuning};

/// The space a feature has for its content.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SizeClass {
    Compact,
    Regular,
}

impl SizeClass {
    /// The layout spelling used by existing inspection commands and story headers.
    #[must_use]
    pub const fn legacy_layout(self) -> &'static str {
        match self {
            Self::Regular => "desktop",
            Self::Compact => "phone",
        }
    }

    /// Reads the layout spelling used by existing inspection commands and story headers.
    #[must_use]
    pub fn from_legacy_layout(label: &str) -> Option<Self> {
        match label {
            "desktop" => Some(Self::Regular),
            "phone" => Some(Self::Compact),
            _ => None,
        }
    }
}

/// A layout's camera, as data.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CameraData {
    /// The angle between the line of sight and straight down, in degrees.
    pub pitch_degrees: f32,
    /// The vertical field of view, in degrees.
    pub fov_degrees: f32,
    /// The point of the table the camera looks at, in millimetres.
    #[serde(deserialize_with = "point")]
    pub target: Vec3,
    /// The lowest and highest corners of the required rectangle, in millimetres on the table.
    #[serde(deserialize_with = "corners")]
    pub required: [Vec2; 2],
    /// The card's data (`card.json`): its printed size in millimetres, which a pose's scale of 1
    /// measures, and how far stacked cards lie apart. A profile does not write it:
    /// `Profiles::parse` copies it in, so every camera, and the placement that reads the camera,
    /// sizes cards as the card meshes do.
    #[serde(skip, default = "unset_card")]
    pub card: Card,
}

impl CameraData {
    fn validate(self) -> Result<(), String> {
        let [lower, upper] = self.required;
        let checks = [
            (
                (-90.0..90.0).contains(&self.pitch_degrees),
                "pitch_degrees",
                "must be at least -90 and less than 90 degrees",
            ),
            (
                self.fov_degrees > 0.0 && self.fov_degrees < 180.0,
                "fov_degrees",
                "must be greater than 0 and less than 180 degrees",
            ),
            (
                self.target.is_finite(),
                "target",
                "must have finite coordinates",
            ),
            (
                lower.is_finite() && upper.is_finite(),
                "required",
                "must have finite coordinates",
            ),
            (
                lower.x < upper.x && lower.y < upper.y,
                "required",
                "the lower corner must precede the upper corner on both axes",
            ),
        ];
        for (valid, field, why) in checks {
            if !valid {
                return Err(format!("table.camera.{field}: {why}"));
            }
        }
        Ok(())
    }
}

/// The card of a camera read from a profile, before `Profiles::parse` copies in the card's data.
fn unset_card() -> Card {
    Card {
        width: f32::NAN,
        height: f32::NAN,
        layer: f32::NAN,
        phased_out_opacity: f32::NAN,
        impending_opacity: f32::NAN,
    }
}

fn point<'de, D: Deserializer<'de>>(de: D) -> Result<Vec3, D::Error> {
    <[f32; 3]>::deserialize(de).map(Vec3::from_array)
}

fn corners<'de, D: Deserializer<'de>>(de: D) -> Result<[Vec2; 2], D::Error> {
    <[[f32; 2]; 2]>::deserialize(de).map(|pair| pair.map(Vec2::from_array))
}

/// The edges and depth of a table row in millimetres on the table.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub left: f32,
    pub right: f32,
    pub y: f32,
}

/// Dimensions for layouts that divide the window into player strips and a central play area.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Bands {
    #[serde(deserialize_with = "nonnegative")]
    pub side: f32,
    #[serde(deserialize_with = "positive")]
    pub opponent_strip: f32,
    #[serde(deserialize_with = "positive")]
    pub you_strip: f32,
    #[serde(deserialize_with = "positive")]
    pub hand_width: f32,
    #[serde(deserialize_with = "super::tuning::positive_fraction")]
    pub hand_share: f32,
    #[serde(deserialize_with = "super::tuning::positive_fraction")]
    pub hand_shown: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub hand_top: f32,
}

/// The camera and the regions and limits of the table's containers.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub camera: CameraData,
    pub creatures: Row,
    pub lands: Row,
    pub others: Row,
    pub bands: Option<Bands>,
    pub banded: Option<Banded>,
    pub anchored: Option<Anchored>,
    #[serde(deserialize_with = "positive")]
    pub strip: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub gap: f32,
    /// Centre-to-centre spacing for blockers of the same attacker, in card widths.
    #[serde(deserialize_with = "positive")]
    pub blocker_spacing: f32,
    pub cloth: Cloth,
    pub pile: PileGeometry,
    pub inspector: Option<Inspector>,
    #[serde(deserialize_with = "super::tuning::vector")]
    pub pile_step: Vec2,
    #[serde(deserialize_with = "vector")]
    pub beneath_step: Vec2,
    #[serde(deserialize_with = "super::tuning::positive_fraction")]
    pub attachment_peek: f32,
    pub tray_tuning: TrayTuning,
    /// Dedicated tray geometry for ordering prompts.
    pub order_tray: Option<anchored::Tray>,
}

/// The square of cloth underneath the cards, in table millimetres.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Cloth {
    #[serde(deserialize_with = "positive")]
    pub size: f32,
    /// How far below the cards the cloth lies so that they never share a height.
    #[serde(deserialize_with = "positive")]
    pub depth: f32,
}

/// Table presentation choices independent of container geometry.
#[expect(
    clippy::struct_excessive_bools,
    reason = "the profile can configure these presentation choices independently"
)]
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct TableStyle {
    pub show_optional_piles: bool,
    pub show_pile_sides: bool,
    pub show_copy_labels: bool,
    pub full_card_faces: bool,
    /// The distance below the opening hand's usual position, in points on the reference stage.
    #[serde(deserialize_with = "nonnegative")]
    pub hand_away: f32,
    /// Whether overlaps lift successive nonland permanents away from the viewer.
    pub tuck_rise: bool,
}

/// Where the draw verb holds a card up for the viewer to read.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum HeldDraw {
    Fixed {
        #[serde(deserialize_with = "positive")]
        size: f32,
        #[serde(deserialize_with = "vector")]
        ndc: Vec2,
    },
    OverRest {
        #[serde(deserialize_with = "positive")]
        size: f32,
        #[serde(deserialize_with = "fraction")]
        foot: f32,
    },
}

/// The text style of a life total.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LifeText {
    Title,
    Life,
}

impl LifeText {
    #[must_use]
    pub const fn style(self) -> crate::typography::TypeStyle {
        match self {
            Self::Title => crate::tokens::type_style::TITLE,
            Self::Life => crate::tokens::type_style::LIFE,
        }
    }
}

/// Where animated gains and losses begin relative to the life display.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LifeChange {
    /// A gain above the total and a loss below it.
    AroundTotal,
    BesideOrb,
    /// Above the viewer's total and to the right of the opponent's, whether a gain or a loss,
    /// so that on a short window, whose opponent's total stands at its top edge, the change
    /// stays in the window.
    AwayFromEdge,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Life {
    #[serde(deserialize_with = "positive")]
    pub orb_scale: f32,
    /// The first counter badge relative to each orb, the viewer's first.
    #[serde(default)]
    pub counter_offsets: [[f32; 2]; 2],
    /// Minimum diameter of the life orb's target outline, in logical points.
    pub mark_minimum: Option<f32>,
    pub text: LifeText,
    pub opening_hides_viewer: bool,
    pub change: LifeChange,
}

/// The layout-dependent settings used by playback.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Play {
    pub held_draw: HeldDraw,
    pub life: Life,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Region {
    #[default]
    SafeArea,
    Window,
    PlayerYou,
    PlayerOpponent,
    /// The safe area's full width from the opponent's life total down to the safe area's
    /// bottom, so a slot's top inset is its distance below the opponent's portrait whatever the
    /// window's height. `player_opponent` cannot hold such a slot on the desktop, because the
    /// opponent's portrait sits near the top edge and the box centred on it is only twice the
    /// portrait's distance from that edge.
    BelowPlayerOpponent,
    /// The safe area's full width from the safe area's top down to the top edge of the viewer's
    /// outer pile on an anchored table, so a bottom-aligned slot stays above that pile at every
    /// window height and aspect ratio.
    AboveYourPiles,
    OpponentStrip,
    YourStrip,
    Middle,
    LogArea,
    PromptArea,
    Catalog,
    PlayArea,
    AboveViewerRows,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

/// The portion of a region made available for a feature.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SlotSpec {
    #[serde(default)]
    pub region: Region,
    /// Top, right, bottom and left, in logical points.
    #[serde(default)]
    pub inset: [f32; 4],
    pub max_width: Option<f32>,
    pub max_height: Option<f32>,
    #[serde(default)]
    pub align_x: Align,
    #[serde(default)]
    pub align_y: Align,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Checks {
    #[serde(deserialize_with = "positive")]
    pub target_points: f32,
    /// The smallest text size the profile checks, if it sets one.
    pub text_points: Option<f32>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Matrix {
    safe_area: [f32; 4],
    usual_window: usize,
    windows: Vec<MatrixWindow>,
}

/// One window of a profile's test matrix: its width, height and scale, and optionally a safe
/// area of its own in place of the matrix's `safe_area`, such as the top inset a Mac laptop with a
/// camera notch reports in full screen.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
enum MatrixWindow {
    Plain([f32; 3]),
    Inset {
        window: [f32; 3],
        /// Top, right, bottom and left, in points.
        safe_area: [f32; 4],
    },
}

fn insets([top, right, bottom, left]: [f32; 4]) -> Insets {
    Insets {
        top,
        right,
        bottom,
        left,
    }
}

/// A window and interface font scale percent tested as a font-scale variant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontScaleWindow {
    pub window: Window,
    pub percent: u32,
}

/// Dimensions of manual table controls that replace rows in a compact layout.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ManualControls {
    #[serde(deserialize_with = "positive")]
    pub menu_preview_width: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub label_overlap: f32,
    #[serde(deserialize_with = "nonnegative")]
    pub pool_right: f32,
    #[serde(deserialize_with = "positive")]
    pub pool_width: f32,
    #[serde(deserialize_with = "positive")]
    pub pool_done_width: f32,
    /// Whether the labels of state nudges stand over the permanents they are about. A table as
    /// dense as a phone held sideways has no room for a row of touch-sized buttons above a card
    /// without covering the card above it, so there they are left out.
    #[serde(default = "shown")]
    pub card_labels: bool,
}

fn shown() -> bool {
    true
}

/// The most players a game can seat, and so the most a profile's `seats` may say.
pub const MOST_SEATS: u8 = 6;

/// A layout profile before it is fitted to a window.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ProfileData {
    pub name: String,
    pub size_class: SizeClass,
    /// The most players this profile's table layout can seat, from 2 to [`MOST_SEATS`]. The
    /// interface checks leave out a recording with more players in this profile's windows.
    pub seats: u8,
    /// The strip of opponents' badges that stands in the opponent's strip of a banded table in
    /// a game of more than two players (the phone pager). A profile without it never pages.
    #[serde(default)]
    pub badges: Option<BadgeStrip>,
    /// The profile applies to a window whose shorter side is under this, in points.
    shorter_side_below: Option<f32>,
    /// It applies only to a window turned this way.
    #[serde(default)]
    orientation: Option<Orientation>,
    /// It also applies to portrait touch windows at any size.
    #[serde(default)]
    touch: bool,
    pub table: Table,
    pub table_style: TableStyle,
    pub play: Play,
    pub checks: Checks,
    pub hud: Hud,
    pub slots: BTreeMap<SlotName, SlotSpec>,
    /// Tuning for screens that use a scrolling column.
    pub screen: Option<ScreenMetrics>,
    pub gallery_arrangement: GalleryArrangement,
    pub manual: Option<ManualControls>,
    pub settings_quick_action_min_width: Option<f32>,
    test_matrix: Matrix,
    /// Width, height, scale and font-scale percent tested as font-scale variants.
    #[serde(default)]
    font_scale_windows: Vec<[f32; 4]>,
}

impl ProfileData {
    /// The safe insets used for the profile's test windows.
    #[must_use]
    pub fn test_safe_area(&self) -> Insets {
        insets(self.test_matrix.safe_area)
    }

    /// The safe insets of the test window `size` at `scale`: its own when the matrix gives that
    /// window one, else [`Self::test_safe_area`]. A tool that draws a scene at a matrix size
    /// draws it as the window matrix checks it.
    #[must_use]
    pub fn test_safe_area_for(&self, size: Size, scale: f32) -> Insets {
        self.test_windows()
            .find(|window| window.size == size && (window.scale - scale).abs() < 0.001)
            .map_or_else(|| self.test_safe_area(), |window| window.safe_area)
    }

    /// The windows this profile is tested in, in the order declared in its data.
    pub fn test_windows(&self) -> impl ExactSizeIterator<Item = Window> + '_ {
        self.test_matrix.windows.iter().map(|&entry| match entry {
            MatrixWindow::Plain(points) => self.test_window(points),
            MatrixWindow::Inset { window, safe_area } => Window {
                safe_area: insets(safe_area),
                ..self.test_window(window)
            },
        })
    }

    /// The windows and font-scale percents this profile is tested in as font-scale variants.
    pub fn font_scale_windows(&self) -> impl ExactSizeIterator<Item = FontScaleWindow> + '_ {
        self.font_scale_windows
            .iter()
            .map(|&[width, height, scale, percent]| FontScaleWindow {
                window: self.test_window([width, height, scale]),
                percent: percent as u32,
            })
    }

    /// The window used when inspecting this profile without an explicit size.
    #[must_use]
    pub fn usual_window(&self) -> Window {
        self.test_windows()
            .nth(self.test_matrix.usual_window)
            .expect("validated usual_window")
    }

    fn test_window(&self, [width, height, scale]: [f32; 3]) -> Window {
        Window {
            size: Size { width, height },
            scale,
            safe_area: self.test_safe_area(),
            size_class: Some(self.size_class),
        }
    }

    fn validate_font_scale_windows(&self) -> Result<(), String> {
        for (index, &[width, height, scale, percent]) in self.font_scale_windows.iter().enumerate()
        {
            let window = self.test_window([width, height, scale]);
            let inset = window.safe_area;
            let valid_percent = percent.is_finite()
                && percent.fract() == 0.0
                && matches!(percent as u32, 100 | 115 | 130 | 150);
            if !valid_percent
                || !is_positive(window.scale)
                || !is_positive(window.size.width - inset.left - inset.right)
                || !is_positive(window.size.height - inset.top - inset.bottom)
            {
                return Err(format!("invalid font_scale_windows[{index}]"));
            }
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), String> {
        let checks = [
            ((2..=MOST_SEATS).contains(&self.seats), "seats"),
            (
                self.shorter_side_below.is_none_or(is_positive),
                "shorter_side_below",
            ),
            (
                self.checks.text_points.is_none_or(is_positive),
                "checks.text_points",
            ),
            (
                self.play.life.mark_minimum.is_none_or(is_positive),
                "play.life.mark_minimum",
            ),
            (
                self.settings_quick_action_min_width.is_none_or(is_positive),
                "settings_quick_action_min_width",
            ),
            (
                self.test_matrix.usual_window < self.test_matrix.windows.len(),
                "test_matrix.usual_window",
            ),
            (
                self.test_matrix.safe_area.into_iter().all(is_nonnegative),
                "test_matrix.safe_area",
            ),
            (
                self.test_matrix.windows.iter().all(|entry| match entry {
                    MatrixWindow::Plain(_) => true,
                    MatrixWindow::Inset { safe_area, .. } => {
                        safe_area.iter().copied().all(is_nonnegative)
                    }
                }),
                "test_matrix.windows safe_area",
            ),
        ];
        for (valid, field) in checks {
            if !valid {
                return Err(format!("invalid {field}"));
            }
        }
        for (index, window) in self.test_windows().enumerate() {
            let inset = window.safe_area;
            if !is_positive(window.scale)
                || !is_positive(window.size.width - inset.left - inset.right)
                || !is_positive(window.size.height - inset.top - inset.bottom)
            {
                return Err(format!("invalid test_matrix.windows[{index}]"));
            }
        }
        self.validate_font_scale_windows()?;
        self.table.camera.validate()?;
        for (name, row) in [
            ("creatures", self.table.creatures),
            ("lands", self.table.lands),
            ("others", self.table.others),
        ] {
            if !row.left.is_finite()
                || !row.right.is_finite()
                || !row.y.is_finite()
                || row.left >= row.right
            {
                return Err(format!("invalid table.{name} geometry"));
            }
        }
        if self.table.bands.is_some() != self.table.banded.is_some() {
            return Err("table.bands and table.banded must be supplied together".to_owned());
        }
        match (&self.table.anchored, &self.table.banded) {
            (Some(anchored), None) => {
                if anchored.tray.least > anchored.tray.most {
                    return Err("table.anchored.tray.least exceeds most".to_owned());
                }
                if anchored.stack.foot >= anchored.stack.top {
                    return Err("table.anchored.stack.foot must be below top".to_owned());
                }
            }
            (None, Some(banded)) => {
                if banded.tray.least > banded.tray.most {
                    return Err("table.banded.tray.least exceeds most".to_owned());
                }
            }
            _ => return Err("supply exactly one of table.anchored and table.banded".to_owned()),
        }
        if self
            .table
            .order_tray
            .is_some_and(|tray| tray.least > tray.most)
        {
            return Err("table.order_tray.least exceeds most".to_owned());
        }
        if let Some(inspector) = self.table.inspector
            && (inspector.least_width <= 2.0 * inspector.pad
                || inspector.least_width > inspector.width
                || inspector.width - inspector.narrow_step >= inspector.width)
        {
            return Err("invalid table.inspector width range or narrowing step".to_owned());
        }
        self.validate_slots()
    }

    fn validate_slots(&self) -> Result<(), String> {
        let compact = self.size_class == SizeClass::Compact;
        let floating_prompt = self.hud.floating_prompt.is_some();
        // Whether this profile must place each slot. An exhaustive match, so a new slot name
        // cannot be added without deciding when a profile needs it.
        let required = |name: SlotName| match name {
            SlotName::BugHint
            | SlotName::BugSheet
            | SlotName::BugTools
            | SlotName::ManualLog
            | SlotName::ManualMenu
            | SlotName::ManualNext
            | SlotName::ManualPool
            | SlotName::ManualProposals
            | SlotName::ScreenColumn
            | SlotName::ScreenDock => compact,
            SlotName::DivideEdge
            | SlotName::DivideSide
            | SlotName::ManualProposalsPanel
            | SlotName::ManualProposalsShort
            | SlotName::PromptCatalog
            // `PhaseIcon`: where the phase icon stands as a button of its own, outside the
            // middle band.
            | SlotName::PhaseIcon
            | SlotName::PromptWays
            | SlotName::RevealedPile
            | SlotName::CompanionOpponent
            | SlotName::CompanionYou
            | SlotName::DesignationOpponent
            | SlotName::DesignationYou => false,
            SlotName::FullControl => self.hud.table.contains(&Piece::FullControl),
            SlotName::Gear => self.hud.table.contains(&Piece::Gear),
            SlotName::Inspector => self.table.inspector.is_some(),
            SlotName::LogToggle => self.hud.overlays.contains(&Piece::LogColumn),
            SlotName::Menu => self.hud.table.contains(&Piece::Menu),
            SlotName::Phase => self.hud.table.contains(&Piece::Phase),
            SlotName::PromptAsked
            | SlotName::PromptClearance
            | SlotName::PromptDock
            | SlotName::PromptStacked => floating_prompt,
            SlotName::Log
            | SlotName::ManualConnection
            | SlotName::Opening
            | SlotName::PlayerOpponent
            | SlotName::PlayerYou
            | SlotName::PromptBar
            | SlotName::PromptBrowser
            | SlotName::PromptGraveyards
            | SlotName::PromptWheel
            | SlotName::Result
            | SlotName::ResultDock
            | SlotName::SettingsSheet
            | SlotName::Viewer => true,
        };
        for (name, slot) in &self.slots {
            if slot.region == Region::AboveYourPiles && self.table.anchored.is_none() {
                return Err(format!("slots.{name} requires table.anchored"));
            }
            if !matches!(
                slot.region,
                Region::SafeArea
                    | Region::Window
                    | Region::PlayerYou
                    | Region::PlayerOpponent
                    | Region::BelowPlayerOpponent
                    | Region::AboveYourPiles
            ) && self.table.bands.is_none()
            {
                return Err(format!("slots.{name} requires table.bands"));
            }
            if !slot.inset.into_iter().all(is_nonnegative)
                || !slot.max_width.is_none_or(is_positive)
                || !slot.max_height.is_none_or(is_positive)
            {
                return Err(format!("invalid dimensions for slots.{name}"));
            }
        }
        for name in SlotName::ALL {
            if required(name) && !self.slots.contains_key(&name) {
                return Err(format!("missing slots.{name}"));
            }
        }
        if self.slots.contains_key(&SlotName::ManualMenu) && self.manual.is_none() {
            return Err("slots.manual.menu requires manual controls".to_owned());
        }
        if compact && self.screen.is_none() {
            return Err("missing screen metrics".to_owned());
        }
        let opening = self.hud.opening;
        if opening.single_row.is_some() == opening.wrapped_hand.is_some() {
            return Err("hud.opening requires exactly one hand layout".to_owned());
        }
        if opening.wrapped_hand.is_some() && self.screen.is_none() {
            return Err("hud.opening.wrapped_hand requires screen metrics".to_owned());
        }
        Ok(())
    }
}

fn is_positive(value: f32) -> bool {
    value.is_finite() && value > 0.0
}

fn is_nonnegative(value: f32) -> bool {
    value.is_finite() && value >= 0.0
}

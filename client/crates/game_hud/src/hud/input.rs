//! Inputs to the furniture and overlays shown over a game.

use vellum_protocol::prompt::PromptView;
use vellum_protocol::script::{Subject, Turn};
use vellum_protocol::{PlayerView, StopsSetting};

use super::placement_scene::PlacementScene;
use crate::inspect::Viewed;
use crate::inspect::revealed::RevealedFace;
use crate::navigation::Sheet;
use game_table::faces::FaceList;
use game_table::profiles::Profile;
use game_table::table::{Pager, PerSide, Window};
use game_table::words::Words;
use kit_base::geometry::Rect;
use kit_ui::widgets::Fields;

/// The game view, playback state and UI state that the HUD reads.
#[derive(Clone, Copy, Debug)]
#[allow(clippy::struct_excessive_bools)]
pub struct HudIn<'a> {
    pub data: &'a kit_base::data::Data,
    pub window: Window,
    pub profile: Profile<'a>,
    pub view: Option<&'a PlayerView>,
    pub played: Option<&'a PlayerView>,
    pub turn: Option<Turn>,
    /// The badged designations, such as the monarch, that each player holds as the table shows
    /// them, one bit for each, for each side the table has a region for (`badges::held`).
    pub badges: PerSide<u8>,
    /// The phone pager of a game of more than two players: the opponent whose board the table
    /// shows and where each opponent's badge stands, which take the place of their orbs.
    pub pager: Option<&'a Pager>,
    pub prompt: Option<&'a PromptView>,
    pub browser_hidden: bool,
    /// The stops and full control preferences used to draw the game controls.
    pub stops: StopsSetting,
    /// Whether the player holds the key or button that gives full control while it is down.
    /// Full control's indicator shows while it is held, before the session's view says so.
    pub full_control_held: bool,
    pub sheet: Option<Sheet>,
    pub faces: Option<&'a FaceList>,
    pub viewing: Option<Viewed>,
    pub revealed: &'a [RevealedFace],
    pub carried: Option<Subject>,
    pub spinning: bool,
    pub placement_scene: Option<&'a PlacementScene>,
    /// Bounds of the open desktop game log panel when it has entries, so prompts keep clear of it.
    pub log_panel: Option<Rect>,
    pub fields: &'a Fields,
    /// Interface font-scale multiplier (`1.0` at 100%).
    pub font_scale: f32,
    /// Whether the game log panel is open.
    pub log_open: bool,
    /// Turns the messages in the view into text.
    pub words: &'a Words,
}

impl HudIn<'_> {
    /// Each side the table has a region for, the viewer first, as `badges` lists them.
    pub fn sides(&self) -> impl Iterator<Item = vellum_protocol::protocol::Side> + use<> {
        self.badges.sides()
    }
}

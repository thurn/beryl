//! Screens: what the flat layer shows on each of the web interface's routes, and the sheets
//! that open over them (docs/vellum-3d.md, "The flat layer"). `screen` is one match that calls
//! one function per file, so each screen is built in its own file.

pub mod analytics;
pub mod bug_report;
pub mod gallery;
pub mod settings;
pub mod start;
pub mod testing;
pub mod tools;

pub use game_manual::screens::table_entries::{
    EntryMode, INVITE, NAME, TableEntries, could_not_open,
};

pub use game_hud::hud::steps::steps as game_steps;
pub use game_hud::navigation::{Screen, Sheet};
use game_hud::screens::game;
pub use game_play::sound::Music;
pub use settings::{GEAR_INSET, corner};

use game_hud::inspect::Viewed;
use vellum_protocol::prompt::PromptView;
use vellum_protocol::protocol::{OutcomeView, Side, Status};
use vellum_protocol::script::{Subject, Turn};
use vellum_protocol::{PlayerView, StopsSetting};

use game_hud::hud::HudIn;
use game_hud::hud::placement_scene::PlacementScene;
use game_hud::inspect::revealed::RevealedFace;
use game_table::faces::FaceList;
use game_table::table::Window;
use game_table::words::Words;
use kit_base::geometry::Rect;
use kit_ui::element::{Action, Element};
use kit_ui::widgets::Fields;

/// The level from 0 to 100 shown by the slider whose press is `action`: a sound level on the
/// settings sheet or the AI's effort on the start screen. `None` for any other press.
#[must_use]
pub fn slider_level(action: &Action) -> Option<u8> {
    match settings::slider_setting(action) {
        Some(setting) => setting.level(),
        None => start::effort_level(action),
    }
}

/// The press that moves the slider whose press is `action` to `level`, or `None` if `action`
/// is no slider's press.
#[must_use]
pub fn slider_to(action: &Action, level: u8) -> Option<Action> {
    if let Some(setting) = settings::slider_setting(action) {
        let to = setting.level().map(|_| setting.at_level(level))?;
        return Some(Action::new(settings::Message::Change(to)));
    }
    start::effort_level(action).map(|_| Action::new(start::Message::Effort(level)))
}

/// Everything a screen function reads.
#[derive(Clone, Copy, Debug)]
#[allow(clippy::struct_excessive_bools)] // Each is one independent screen flag.
pub struct ScreenIn<'a> {
    pub data: &'a kit_base::data::Data,
    /// The screen the client is on, which a sheet opens over.
    pub screen: Screen,
    pub window: Window,
    pub profile: game_table::profiles::Profile<'a>,
    /// The latest view of the game, if one has started.
    pub view: Option<&'a PlayerView>,
    /// The latest view whose script has played out, which the table shows at rest. The web
    /// interface draws the screen around its table from this view (`Playback.update` in
    /// `ui/src/stage/playback.ts`), so a screen that must keep in step with the table, as the
    /// opening does while the hands are dealt and mulliganed, reads it rather than `view`.
    pub played: Option<&'a PlayerView>,
    /// The turn and step the table shows now, as the scripts played so far set them
    /// (`Show::turn_at`), which the step row lights; `None` until the table has shown a view.
    pub turn: Option<Turn>,
    /// The badged designations each player holds as the table shows them now
    /// (`game_hud::hud::badges::held`).
    pub badges: game_table::table::PerSide<u8>,
    /// The phone pager of a game of more than two players, if the table shows one.
    pub pager: Option<&'a game_table::table::Pager>,
    /// The open prompt, if any.
    pub prompt: Option<&'a PromptView>,
    /// The player has put the current prompt's card browser aside.
    pub browser_hidden: bool,
    /// Whether full control is enabled.
    pub full_control: bool,
    /// Whether the player holds the key or button that gives full control while it is down
    /// (`HudIn::full_control_held`).
    pub full_control_held: bool,
    /// Where the player stops with the stack empty.
    pub stops: StopsSetting,
    /// The sheet open over the screen, if any.
    pub sheet: Option<Sheet>,
    /// What each text field holds, by its name.
    pub fields: &'a Fields,
    /// Turns the messages in the view into text.
    pub words: &'a Words,
    /// The card the pointer is over that the inspector shows, if any (`inspect::inspector`).
    /// The faces of the match.
    pub faces: Option<&'a FaceList>,
    /// The pile whose viewer is open, if any (`inspect::viewer`).
    pub viewing: Option<Viewed>,
    /// The faces of the Revealed Cards pile, the first revealed first, which its viewer lists.
    pub revealed: &'a [RevealedFace],
    /// The item of an order prompt's row that the pointer carries along it, which a float draws
    /// in its place (`Client::carry_item`).
    pub carried: Option<Subject>,
    /// Whether the opening still shows the coin flip it began with, holding back who starts and
    /// the open decision (`opening::opening`).
    pub spinning: bool,
    /// The scene used to place controls in the phone layout.
    pub placement_scene: Option<&'a PlacementScene>,
    /// Bounds of the open desktop game log panel when it has entries, so prompts keep clear of it.
    pub log_panel: Option<Rect>,
    /// Interface font-scale multiplier (`1.0` at 100%).
    pub font_scale: f32,
    /// Whether the game log panel is open.
    pub log_open: bool,
}

impl<'a> ScreenIn<'a> {
    /// What the game furniture and inspector read from this screen.
    #[must_use]
    pub fn hud(&self) -> HudIn<'a> {
        HudIn {
            data: self.data,
            window: self.window,
            profile: self.profile,
            view: self.view,
            played: self.played,
            turn: self.turn,
            badges: self.badges,
            pager: self.pager,
            prompt: self.prompt,
            browser_hidden: self.browser_hidden,
            stops: StopsSetting {
                full_control: self.full_control || self.full_control_held,
                ..self.stops
            },
            full_control_held: self.full_control_held,
            sheet: self.sheet,
            faces: self.faces,
            viewing: self.viewing,
            revealed: self.revealed,
            carried: self.carried,
            spinning: self.spinning,
            placement_scene: self.placement_scene,
            log_panel: self.log_panel,
            fields: self.fields,
            font_scale: self.font_scale,
            log_open: self.log_open,
            words: self.words,
        }
    }
}

/// Composes the game route.
#[must_use]
pub fn screen(
    input: &ScreenIn,
    furniture: game::Furniture,
    log: Option<Element>,
    result: Option<Element>,
) -> Option<Element> {
    Some(match input.screen {
        Screen::Start | Screen::Testing | Screen::Lobby | Screen::Table | Screen::Gallery => {
            return None;
        }
        Screen::Game => game::game(
            &input.hud(),
            furniture,
            log,
            result,
            Action::new(settings::Message::Open),
        ),
    })
}

/// The music that plays on `screen` with `view` the latest view of the game, as the web
/// interface's `useMusic` call in `ui/src/App.tsx` chooses it: none in the gallery, the menu's
/// music off the game screen, the game's while it goes on, then a win or a loss once it is
/// over. A game with no view yet is going on.
#[must_use]
pub fn music(screen: Screen, view: Option<&PlayerView>) -> Option<Music> {
    Some(match screen {
        Screen::Gallery => return None,
        Screen::Start | Screen::Lobby | Screen::Table | Screen::Testing => Music::Menu,
        Screen::Game => match view.map(|view| &view.status) {
            Some(Status::Over {
                outcome:
                    OutcomeView::Win {
                        winner: Side::YOU, ..
                    },
            }) => Music::Win,
            Some(Status::Over { .. }) => Music::Loss,
            _ => Music::Game,
        },
    })
}

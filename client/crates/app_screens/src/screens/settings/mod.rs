//! The settings sheet's messages and transient state. Saved settings are view inputs.

mod view;

pub(super) use view::CREDITS;
pub use view::{GEAR_INSET, corner, describe_binding};

use std::sync::Arc;

use super::Screen;
use crate::settings::{ScreenSettings, Setting};
use game_hud::hud::log::{GameLog, Message as LogMessage};
use game_table::profiles::Profile;
use game_table::table::Window;
use game_table::words::Words;
use kit_base::data::{Data, profiles::SlotName};
use kit_scene::rebinds::{Device, Overrides};
use kit_scene::{Context, Feature, SizeClass, Slot};
use kit_ui::element::{Action, Element};
use vellum_messages::Msg;

pub struct SettingsSheet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub confirm_concede: bool,
    /// Whether the host's renderer cannot draw Enhanced.
    pub enhanced_unavailable: bool,
    /// The tab whose settings the sheet shows. It is not saved, so the app starts on the first.
    pub tab: Tab,
    /// Whether the list of languages is open under the language row.
    pub languages_open: bool,
    /// Only the menu can open a list over the other settings.
    pub dropdown: Option<Dropdown>,
    /// The expanded group of bindings on the menu page.
    pub input_group: Option<&'static str>,
    pub info: Option<Info>,
    /// The commit the app was built from, which the host supplies, shown at the sheet's foot.
    pub build: Option<&'static str>,
}

/// The menu has one continuous page. The in-game sheet keeps its tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presentation {
    Sheet,
    Menu,
}

/// The field owns the popup even when its choices depend on the window mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dropdown {
    Quality,
    FpsLimit,
    Resolution,
    FontScale,
    ReduceMotion,
    Language,
}

impl State {
    /// About and the settings sheet show the first seven characters when the
    /// host knows the commit from which it built this app.
    #[must_use]
    pub fn short_commit(&self) -> Option<&'static str> {
        self.build.filter(|commit| *commit != "unknown")?.get(..7)
    }
}

/// A setting whose explanation can be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Info {
    AutoTap,
    AutoOrder,
    AutoReplacement,
    Quality,
    Resolution,
    ReduceMotion,
    Colourblind,
    CrashReports,
    GameplayLogs,
}

impl Info {
    pub const ALL: [Self; 9] = [
        Self::AutoTap,
        Self::AutoOrder,
        Self::AutoReplacement,
        Self::Quality,
        Self::Resolution,
        Self::ReduceMotion,
        Self::Colourblind,
        Self::CrashReports,
        Self::GameplayLogs,
    ];
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::AutoTap => "auto-tap",
            Self::AutoOrder => "auto-order",
            Self::AutoReplacement => "auto-replacement",
            Self::Quality => "quality",
            Self::Resolution => "resolution",
            Self::ReduceMotion => "reduce-motion",
            Self::Colourblind => "colourblind",
            Self::CrashReports => "crash-reports",
            Self::GameplayLogs => "gameplay-logs",
        }
    }
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|info| info.name() == name)
    }
    const fn explanation(self) -> &'static str {
        match self {
            Self::AutoTap => "Pays mana costs for you.",
            Self::AutoOrder => "Orders your simultaneous triggers.",
            Self::AutoReplacement => "Applies replacement effects in order.",
            Self::Quality => "Automatic picks what runs well.",
            Self::Resolution => "Lower draws faster and softer.",
            Self::ReduceMotion => "Shortens movement, removes effects.",
            Self::Colourblind => "Adds shapes to colour cues.",
            Self::CrashReports => "Sends anonymous crash details.",
            Self::GameplayLogs => "Sends anonymous play and performance data.",
        }
    }
}

/// The sheet's tabs, each holding a group of settings, in the order the row of tabs shows them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Gameplay,
    Graphics,
    Audio,
    /// The keyboard and controller bindings.
    Input,
}

impl Tab {
    pub const ALL: [Self; 4] = [Self::Gameplay, Self::Graphics, Self::Audio, Self::Input];

    /// The story and settings name of this tab.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Gameplay => "gameplay",
            Self::Graphics => "graphics",
            Self::Audio => "audio",
            Self::Input => "input",
        }
    }

    /// Parses a tab name written by [`Self::name`].
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tab| tab.name() == name)
    }

    /// The words on the tab's button.
    #[must_use]
    pub fn label(self) -> Msg {
        match self {
            Self::Gameplay => Msg::screen_tab_gameplay(),
            Self::Graphics => Msg::screen_tab_graphics(),
            Self::Audio => Msg::screen_tab_audio(),
            Self::Input => Msg::screen_tab_input(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Open,
    Close,
    Change(Setting),
    EnhancedAvailable(bool),
    /// Shows the tab's settings.
    Tab(Tab),
    /// Opens or closes the list of languages.
    Languages,
    Dropdown(Dropdown),
    InputGroup(&'static str),
    Info(Info),
    /// The commit the app was built from.
    Build(&'static str),
    Concede,
    /// Has the AI answer the viewer's open decision ("Choose for me").
    Delegate,
    ShowLog,
    ReportBug,
    /// Starts capturing a new binding for an Input tab cell, or confirms a pending conflict.
    Bind {
        action: String,
        device: Device,
    },
    /// Restores the Input tab's keyboard and controller defaults.
    ResetInput,
    /// Resets the confirmation when navigation replaces or closes the sheet.
    Reset,
}

pub enum Command {
    Concede,
    Delegate,
}

pub enum Request {
    Open,
    Close,
    Change(Setting),
    ReportBug,
    Bind { action: String, device: Device },
    ResetInput,
    ClearInput,
}

/// Transient Input-tab state supplied by the client for rendering.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputTabState {
    /// The cell currently waiting for a key or controller button press.
    pub capture: Option<(String, Device)>,
    /// The cell with a pending conflict that a second press will confirm.
    pub conflict: Option<(String, Device)>,
    /// A conflict prompt or status notice shown at the top of the Input tab.
    pub notice: Option<String>,
    /// The command whose row shows the notice. Reset has no command.
    pub notice_for: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Inputs {
    pub window: Window,
    /// Turns the sheet's messages into text.
    pub words: Words,
    pub screen: Screen,
    pub presentation: Presentation,
    pub settings: ScreenSettings,
    pub game_over: bool,
    /// Whether the viewer has a decision open at a table with an engine, so that the AI can
    /// answer it for them.
    pub can_delegate: bool,
    pub layout: Layout,
    /// Supplies the Input tab's default actions.
    pub data: Arc<Data>,
    /// The player's saved shortcuts.
    pub input: Overrides,
    /// Capture, conflict and notice state for the Input tab.
    pub input_tab: InputTabState,
    /// Whether the keys are written as the Mac writes them.
    pub mac: bool,
}

/// The settings geometry and size-dependent controls for this window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    slot: Slot,
    size_class: SizeClass,
    quick_action_min_width: f32,
    target_points: f32,
}

impl Layout {
    #[must_use]
    pub fn new(profile: Profile<'_>) -> Self {
        Self {
            slot: profile
                .slot(SlotName::SettingsSheet)
                .expect("validated settings slot"),
            size_class: profile.size_class(),
            target_points: profile.data().checks.target_points,
            quick_action_min_width: profile
                .data()
                .settings_quick_action_min_width
                .unwrap_or_default(),
        }
    }
}

impl Feature for SettingsSheet {
    const SOURCE: &'static str = file!();

    type State = State;
    type Message = Message;
    type Inputs<'a> = Inputs;
    type ViewKey = (Inputs, State);
    type Command = Command;
    type Request = Request;

    fn update(
        state: &mut State,
        message: &Message,
        context: &mut Context<'_, Command, Request>,
    ) -> bool {
        match message {
            Message::Open => context.request(Request::Open),
            Message::Close => context.request(Request::Close),
            Message::Change(setting) => {
                context.request(Request::Change(*setting));
                let open = state.dropdown.take().is_some();
                if matches!(setting, Setting::Locale(_)) {
                    return std::mem::take(&mut state.languages_open) || open;
                }
                return open;
            }
            Message::Dropdown(field) => {
                state.dropdown = (state.dropdown != Some(*field)).then_some(*field);
                return true;
            }
            Message::EnhancedAvailable(available) => {
                let unavailable = !*available;
                return std::mem::replace(&mut state.enhanced_unavailable, unavailable)
                    != unavailable;
            }
            Message::Tab(tab) => {
                state.languages_open = false;
                if *tab != Tab::Input {
                    context.request(Request::ClearInput);
                }
                return std::mem::replace(&mut state.tab, *tab) != *tab;
            }
            Message::Info(info) => {
                state.info = (state.info != Some(*info)).then_some(*info);
                return true;
            }
            Message::Languages => {
                state.languages_open = !state.languages_open;
                return true;
            }
            Message::Build(commit) => {
                return state.build.replace(commit) != Some(commit);
            }
            Message::Concede if state.confirm_concede => {
                context.request(Request::Close);
                context.command(Command::Concede);
            }
            Message::Concede => {
                state.confirm_concede = true;
                return true;
            }
            Message::Delegate => {
                context.request(Request::Close);
                context.command(Command::Delegate);
            }
            Message::ShowLog => context.send(GameLog::action(LogMessage::Toggle)),
            Message::ReportBug => context.request(Request::ReportBug),
            Message::InputGroup(group) => {
                state.input_group = (state.input_group != Some(*group)).then_some(*group);
                context.request(Request::ClearInput);
                return true;
            }
            Message::Bind { action, device } => context.request(Request::Bind {
                action: action.clone(),
                device: *device,
            }),
            Message::ResetInput => context.request(Request::ResetInput),
            // The open tab stays, so the sheet opens again where the player left it.
            Message::Reset => {
                let languages = std::mem::take(&mut state.languages_open);
                let dropdown = state.dropdown.take().is_some();
                let group = state.input_group.take().is_some();
                return std::mem::take(&mut state.confirm_concede)
                    || languages
                    || dropdown
                    || group;
            }
        }
        false
    }

    fn view_key(state: &State, inputs: &Inputs) -> (Inputs, State) {
        (inputs.clone(), *state)
    }

    fn view(state: &State, inputs: Inputs) -> Element {
        view::settings(state, &inputs)
    }
}

/// The level carried by a slider action, and the setting its next value changes.
#[must_use]
pub fn slider_setting(action: &Action) -> Option<Setting> {
    let Message::Change(setting) = action.downcast_ref::<Message>()? else {
        return None;
    };
    Some(*setting)
}

//! The keyboard shortcuts of the registered features (docs/vellum-3d-architecture.md, "Toolkit
//! capabilities"). Each feature declares its shortcuts as data on its registry entry, and this
//! router sends a key that no focused element took to the feature that declared it. `Client`
//! matches no chord of its own: the keys the bindings make navigation actions go to the
//! navigation stage first (`client/nav_input.rs`), the focused element's keys (Tab, Return, the
//! arrows and Escape) then belong to the flat layer, and every other key is one a feature
//! declared.

use app_screens::screens::bug_report::{self, BugStage};
use app_screens::screens::{Screen, Sheet, start};
use game_hud::prompts::bar;
use game_manual::features::{lobby, table};
use game_manual::manual::commands::COMMANDS;
use game_manual::manual::link;
use kit_scene::input::KeyResponse;
use kit_scene::rebinds::{Overrides, Rebinds};
use kit_scene::{Keys, Pressed, Reach, Shortcut};
use kit_ui::element::{Action, Chord};
use kit_ui::input::{Key, KeyPhase};
use vellum_messages::MessageId;

use super::{Client, REGISTRY, TestingScreen};
use game_manual::manual::bindings::Bindings;

/// What a press of one of a feature's declared shortcuts sends: an action, the key taken with
/// nothing sent, or `None` where the shortcut does nothing now, which leaves the key to the
/// shortcuts after it.
pub(super) type OnKey = fn(&mut Client, Pressed) -> Option<KeyResponse<Action>>;

/// The response of a feature that declares no shortcut.
pub(super) fn none(_: &mut Client, _: Pressed) -> Option<KeyResponse<Action>> {
    None
}

/// The `bug_report` row (Cmd+B and Ctrl+B, and the Shift forms) opens the bug report on every
/// screen, the manual table included, where moving cards to the bottom of the library uses
/// Cmd+Option+B. The `save_report` row (Cmd+Return) saves the report.
pub(super) const BUG_REPORT_KEYS: [Shortcut; 2] = [
    Shortcut::action_said("bug_report", MessageId::ScreenReportBug).on_every_screen(),
    Shortcut::action_said("save_report", MessageId::ScreenShortcutSaveReport),
];

/// The `settings` row opens the settings sheet, as the gear does. It has no key until the player
/// binds one, and Start on a controller (`Client::pad_app_action`).
pub(super) const SETTINGS_KEYS: [Shortcut; 1] =
    [Shortcut::action_said("settings", MessageId::ScreenSettings).on_every_screen()];

pub(super) fn settings(client: &mut Client, pressed: Pressed) -> Option<KeyResponse<Action>> {
    if !pressed.first {
        return None;
    }
    client.settings_press().map(KeyResponse::Action)
}

impl Client {
    /// The press that opens the settings sheet, unless it is already open.
    fn settings_press(&self) -> Option<Action> {
        (self.features.sheet != Some(Sheet::Settings))
            .then(|| Action::new(app_screens::screens::settings::Message::Open))
    }

    pub(in crate::client) fn tool_press(&self, id: &str) -> Option<Action> {
        let has_recordings = !self
            .features
            .state_of::<TestingScreen>()
            .recordings
            .is_empty();
        start::tool_press(id, has_recordings)
    }

    /// What a controller button does that is an app action rather than navigation: Undo on the
    /// game screen, and opening the settings sheet. `None` for every other button.
    pub(in crate::client) fn pad_app_action(&self, button: &str) -> Option<Action> {
        let rebinds = self.rebinds();
        match rebinds.action_for_button(self.nav_context(), button)? {
            "undo" if self.features.screen == Screen::Game => Some(Action::new(bar::Message::Undo)),
            "settings" => self.settings_press(),
            _ => None,
        }
    }
}

/// The index in `BUG_REPORT_KEYS` of the key that saves the description.
const SAVE: usize = 1;

pub(super) fn bug_report(client: &mut Client, pressed: Pressed) -> Option<KeyResponse<Action>> {
    match pressed.index {
        0 if pressed.first => Some(KeyResponse::Action(Action::new(bug_report::Message::Open))),
        SAVE if client.bug_open()
            && matches!(client.features.bug().stage, BugStage::Describe { .. }) =>
        {
            Some(if pressed.first {
                KeyResponse::Action(Action::new(bug_report::Message::Save))
            } else {
                KeyResponse::Handled
            })
        }
        _ => None,
    }
}

/// The game's undo, and the keys that press the prompt's primary (orange) button: Space and
/// Return, as Space presses it in Arena whatever the prompt asks, whether that is to pass
/// priority, to submit a choice or to confirm a selection. The bindings give Space and Return
/// to the Primary and Confirm navigation actions first (`Client::nav_key`); these rows answer
/// when no binding does.
pub(super) const PROMPT_BAR: [Shortcut; 3] = [
    Shortcut::action_said("undo", MessageId::ScreenUndo).on_every_screen(),
    Shortcut::action_said("primary", MessageId::ScreenShortcutPressOrange),
    Shortcut::action_said("confirm", MessageId::ScreenShortcutPressOrange),
];

/// The index in `PROMPT_BAR` of the Confirm row, whose key is Return.
const RETURN: usize = 2;

pub(super) fn prompt_bar(client: &mut Client, pressed: Pressed) -> Option<KeyResponse<Action>> {
    if !pressed.first || client.features.screen != Screen::Game {
        return None;
    }
    if pressed.index == 0 {
        return Some(KeyResponse::Action(Action::new(bar::Message::Undo)));
    }
    // Return goes to the focused control before it reaches here, and a disabled one keeps it,
    // so that Return never passes priority behind a control the player chose. Space always
    // presses the orange button, focused control or not. A scrolling list that holds the
    // focus after a press on one of its entries is not a control (it has no press), so Return
    // still presses the orange button there.
    let prompts = &client.features.prompts;
    let quiet = client.features.sheet.is_none()
        && client.show.settled()
        && !prompts.waiting_for_reply()
        && prompts.current().is_some();
    if quiet && pressed.index == RETURN && client.layer.focused_control(client.features.layer_open)
    {
        return client
            .layer
            .focused_press(client.features.layer_open)
            .map(KeyResponse::Action);
    }
    client.primary_press().map(KeyResponse::Action)
}

impl Client {
    /// The press of the open prompt's primary (orange) button, when the game screen shows it
    /// enabled with no sheet over it and nothing in motion. Every prompt with an enabled primary
    /// button has one, not only priority: a choice's "Submit 1" is the same orange button as
    /// "Next" or "Resolve".
    pub(in crate::client) fn primary_press(&self) -> Option<Action> {
        let prompts = &self.features.prompts;
        if self.features.screen != Screen::Game
            || self.features.sheet.is_some()
            || !self.show.settled()
            || prompts.waiting_for_reply()
            || prompts.browser_hidden()
        {
            return None;
        }
        let prompt = prompts.current()?;
        if let Some(button) = prompt.buttons.iter().find(|button| button.primary) {
            return button
                .enabled
                .then(|| Action::new(bar::Message::Button(button.id)));
        }
        (prompt.body == vellum_protocol::prompt::ShapeBody::Candidates
            && prompt.buttons.is_empty()
            && prompts.candidate_count() > 0)
            .then(|| {
                Action::new(game_hud::prompts::candidates::Message::Choose(
                    vellum_protocol::protocol::CandidateIndex(0),
                ))
            })
    }
}

/// The manual table's keys: the Cancel row (Escape) clears the selection, and the keys of every table command
/// of `data/table-commands.json` (`table::shortcut`).
pub(super) const TABLE: [Shortcut; 2] = [
    Shortcut::action_said("cancel", MessageId::ScreenShortcutClearSelection),
    Shortcut::commands_said("table", MessageId::ScreenShortcutTableCommand),
];

pub(super) fn table(client: &mut Client, pressed: Pressed) -> Option<KeyResponse<Action>> {
    if pressed.index == 0 {
        return (pressed.first && client.table_escape()).then_some(KeyResponse::Handled);
    }
    // A frozen table answers no key of its own (`manual::link`).
    let frozen = (client.show.latest()).is_some_and(|update| link::frozen(&update.view));
    if !client.screen_shown(Screen::Table) || frozen {
        return None;
    }
    let message = table::shortcut(
        &Bindings::from_input(&client.settings.input),
        pressed.chord,
        pressed.mac,
    )?;
    // While a context menu or an overlay is open, its keys move through its rows. Table
    // commands take each key once even when the host sends repeats.
    if client.features.menu().is_some() || client.features.overlay_open() {
        return None;
    }
    Some(if pressed.first {
        KeyResponse::Action(Action::new(message))
    } else {
        KeyResponse::Handled
    })
}

pub(super) fn lobby(client: &mut Client, pressed: Pressed) -> Option<KeyResponse<Action>> {
    if !client.screen_shown(Screen::Lobby) {
        return None;
    }
    let Keys::Command(id) = lobby::SHORTCUTS.get(pressed.index)?.keys else {
        return None;
    };
    let message = client.lobby_shortcut(id)?;
    Some(KeyResponse::Action(Action::new(message)))
}

pub(super) fn start(client: &mut Client, pressed: Pressed) -> Option<KeyResponse<Action>> {
    let screen = client.features.screen;
    if !client.screen_shown(screen) {
        return None;
    }
    let in_progress = start::in_progress(client.show.latest().map(|update| &update.view));
    let input = start::KeyInputs {
        screen,
        page: client.menu_page(),
        in_progress,
        session: client.session,
        has_recordings: !(client.features)
            .state_of::<TestingScreen>()
            .recordings
            .is_empty(),
        in_column: client.show.table().profile().screen_column().is_some(),
    };
    start::shortcut_press(pressed.index, input).map(KeyResponse::Action)
}

impl Client {
    /// Whether the screen `screen` is shown and takes keys: it is the current screen, and
    /// neither the settings sheet nor the bug report has taken its place, and the Analytics
    /// prompt is not waiting for an answer over it.
    pub(in crate::client) fn screen_shown(&self, screen: Screen) -> bool {
        self.features.screen == screen
            && !matches!(
                self.features.sheet,
                Some(Sheet::Settings | Sheet::Analytics)
            )
            && !self.bug_froze_closed_screen()
    }

    /// Gives `key` to the declared shortcuts of `reach`, in the registry's order, and returns
    /// the response of the first one that `key` presses and that does something now.
    pub(in crate::client) fn declared_shortcut(
        &mut self,
        key: Key,
        reach: Reach,
    ) -> Option<KeyResponse<Action>> {
        REGISTRY.iter().find_map(|entry| {
            self.answer(key, entry.on_key, entry.shortcuts, |shortcut| {
                shortcut.reach == reach
            })
        })
    }

    /// Gives `key` to every declared shortcut of the feature `id`, as the open bug report
    /// takes its keys before anything else.
    pub(in crate::client) fn feature_shortcut(
        &mut self,
        id: &str,
        key: Key,
    ) -> Option<KeyResponse<Action>> {
        let entry = REGISTRY.iter().find(|entry| entry.id == id)?;
        self.answer(key, entry.on_key, entry.shortcuts, |_| true)
    }

    fn answer(
        &mut self,
        key: Key,
        on_key: OnKey,
        shortcuts: &[Shortcut],
        asked: impl Fn(&Shortcut) -> bool,
    ) -> Option<KeyResponse<Action>> {
        let (chord, mac) = (Chord::of(&key), self.mac());
        let first = key.phase == KeyPhase::Down;
        for (index, shortcut) in shortcuts.iter().enumerate() {
            let pressed = Pressed {
                index,
                chord,
                mac,
                first,
            };
            let hit = asked(shortcut)
                && presses(
                    &self.rebinds(),
                    &self.settings.input,
                    shortcut.keys,
                    pressed,
                );
            if hit && let Some(response) = on_key(self, pressed) {
                return Some(response);
            }
        }
        None
    }

    /// Every keyboard shortcut a registered feature declares, in the registry's order, gathered
    /// once, as the settings sheet's Input tab lists them and compares them on every frame.
    #[must_use]
    pub fn shortcuts() -> &'static [Shortcut] {
        static ALL: std::sync::LazyLock<Vec<Shortcut>> = std::sync::LazyLock::new(|| {
            (REGISTRY.iter())
                .flat_map(|entry| entry.shortcuts.iter().copied())
                .collect()
        });
        &ALL
    }
}

/// Whether the key of `pressed` presses `keys`: a binding's chord, one of the keys of an input
/// row in the player's `rebinds`, or one of the keys of a command in their manual bindings. Every
/// key may press a group of commands, which the feature looks up among its commands.
fn presses(rebinds: &Rebinds<'_>, input: &Overrides, keys: Keys, pressed: Pressed) -> bool {
    let chord = Some(pressed.chord);
    match keys {
        Keys::Binding(binding) => Chord::parse(binding, pressed.mac) == chord,
        Keys::Action(id) => rebinds
            .keys(id)
            .any(|key| Chord::parse(key, pressed.mac) == chord),
        Keys::Command(id) => COMMANDS
            .iter()
            .find(|command| command.id == id)
            .is_some_and(|command| {
                Bindings::from_input(input)
                    .keys(command)
                    .any(|key| Chord::parse(key, pressed.mac) == chord)
            }),
        Keys::Commands(_) => true,
    }
}

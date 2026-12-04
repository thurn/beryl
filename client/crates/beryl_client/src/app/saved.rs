//! The settings the player saved, the writer that saves their changes, and the data folders.

use std::path::PathBuf;

use app_client::Failure;

use crate::options::{Options, Window};
use crate::settings::{self, Saver};
use app_client::settings::Settings;

/// The player's saved settings and the writer of their changes, in a live game the viewer
/// plays, with `--tier` in place of the saved graphics setting. It goes in the settings the
/// client holds, so that the settings the client asks to save never carry the other value back
/// to the frame loop. The failure is `SettingsReset` when the saved settings could not be read.
pub(super) fn player_settings(
    options: &Options,
) -> (Option<Settings>, Option<Saver>, Option<Failure>) {
    let (mut settings, saver, failure) = saved_settings(options);
    if let Some(graphics) = options.graphics {
        settings.get_or_insert_default().graphics = graphics;
    }
    (settings, saver, failure)
}

/// The window a run opens: `--window` when it was given, and otherwise the saved Full Screen
/// setting (Windowed is `Foreground`). A run that has no saved settings (`--agent`, `--replay`,
/// no data folder) opens in full screen. An explicit `--window` changes nothing that is saved.
pub fn window_of(options: &Options, settings: Option<&Settings>) -> Window {
    options.window.unwrap_or_else(|| {
        Window::saved(
            settings
                .map(|settings| settings.window_mode)
                .unwrap_or_default(),
        )
    })
}

/// The player's saved settings and the writer of their changes, in a live game the viewer
/// plays. A replayed recording, a resumed replay file and a game `--agent` plays start from
/// the defaults and save nothing, so that a test's or an agent's run never changes the
/// player's settings. Settings that cannot be read are journaled and their backup applies. With
/// no backup that reads, the defaults apply and the failure is `SettingsReset`, which the client
/// shows once it exists.
fn saved_settings(options: &Options) -> (Option<Settings>, Option<Saver>, Option<Failure>) {
    #[cfg(feature = "tools")]
    if options.fixture.is_some() {
        return (None, None, None);
    }
    if options.agent.is_some() || options.replay.is_some() {
        return (None, None, None);
    }
    let Some(dir) =
        beryl_shell::Dirs::for_installed_app(beryl_shell::Profile::current()).map(|dirs| dirs.data)
    else {
        return (None, None, None);
    };
    let (settings, saver, failure) = settings_in(dir);
    (settings, Some(saver), failure)
}

/// The settings saved in the data folder `dir` and the writer of their changes there. Settings
/// that cannot be read are journaled and their backup applies. With no backup that reads, the
/// defaults apply and the failure is `SettingsReset`.
pub(super) fn settings_in(dir: PathBuf) -> (Option<Settings>, Saver, Option<Failure>) {
    let loaded = settings::load(&dir);
    let mut failure = None;
    if let Some(error) = &loaded.problem {
        let what = if loaded.settings.is_some() {
            "the saved settings could not be read, so their backup applies"
        } else {
            failure = Some(Failure::SettingsReset);
            "the saved settings could not be read, so the defaults apply"
        };
        beryl_session::journal::warn("settings", what, serde_json::json!({ "error": error }));
    }
    (
        loaded.settings,
        Saver::start(dir, loaded.unknown, |error| {
            beryl_session::journal::write_failed("settings", &error);
        }),
        failure,
    )
}

/// The web app's folders for the profile `BERYL_PROFILE` names, so that the two apps share
/// replays, the games ledger and bug reports, and a game saved by either resumes in the
/// other. Prints the data folder.
pub(super) fn data_dirs() -> Option<beryl_shell::Dirs> {
    let dirs = beryl_shell::Dirs::for_installed_app(beryl_shell::Profile::current());
    match &dirs {
        Some(dirs) => {
            super::journal::open_player_dirs(dirs);
            eprintln!("beryl: data in {}", dirs.data.display());
        }
        None => eprintln!("beryl: no home folder, so no game is saved"),
    }
    dirs
}

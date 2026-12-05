//! What the app does at startup for a game a person plays, however it is run: as the static
//! `beryl` binary (`app::run`), as the library a desktop host drives through the C functions with
//! `BERYL_MODE_COMPUTER`, or as the library a phone's host drives. Each loads the player's saved
//! settings and starts the writer of their changes, records the commit it was built from, and
//! starts audio at the saved levels. A desktop writes bug reports to the profile's bugs folder
//! and tells the client which platform's keys it has; a phone's host uploads its bug reports.

use std::path::Path;

use kit_ui::input::Input as DeviceInput;

use app_client::settings::Settings;
use app_client::{Client, Failure, Input};

use super::{failures, saved};
use crate::audio::Audio;
use crate::bugs::Bugs;
use crate::options::Options;
use crate::settings::Saver;

/// The player's saved settings and where the desktop app keeps what it saves.
pub(crate) struct Installed {
    /// The saved settings, or `None` for the defaults.
    pub(crate) settings: Option<Settings>,
    /// The writer of the settings the client asks to save, in a game the player plays.
    pub(crate) saver: Option<Saver>,
    /// The failure found while reading the settings, which the client shows once it exists.
    unread: Option<Failure>,
    /// Where bug reports go.
    pub(crate) bugs: Bugs,
}

impl Installed {
    /// The static binary's: the settings of the profile `BERYL_PROFILE` names, unless `options`
    /// say the run saves none (`saved::player_settings`), and that profile's bugs folder.
    pub(super) fn for_run(options: &Options) -> Self {
        record_commit();
        let (settings, saver, unread) = saved::player_settings(options);
        Self {
            settings,
            saver,
            unread,
            bugs: Bugs::for_installed_app(),
        }
    }

    /// The library's, run by a desktop host: the settings saved in `dirs`' data folder, and
    /// its bugs folder.
    pub(crate) fn in_dirs(dirs: &beryl_shell::Dirs) -> Self {
        record_commit();
        let (settings, saver, unread) = saved::settings_in(dirs.data.clone());
        Self {
            settings,
            saver: Some(saver),
            unread,
            bugs: Bugs::new(dirs.bugs.clone()),
        }
    }

    /// A phone's live game, which the library starts for its host: the settings saved in the
    /// data folder `data_dir` the host names, and the bugs folder in it, whose reports the host
    /// uploads.
    pub(crate) fn mobile(data_dir: &Path) -> Self {
        record_commit();
        let (settings, saver, unread) = saved::settings_in(data_dir.to_path_buf());
        Self {
            settings,
            saver: Some(saver),
            unread,
            bugs: Bugs::new(mobile_dirs(data_dir).bugs).uploading(),
        }
    }

    /// The audio thread at the saved levels, which plays nothing when `silent`.
    pub(crate) fn audio(&self, silent: bool) -> Audio {
        Audio::start_with(silent, self.settings.as_ref())
    }

    /// Hands `client` the saved settings, and the notice for a failure to read them.
    pub(crate) fn hand_over(&mut self, client: &mut Client) {
        failures::hand_over(client, self.settings.clone(), self.unread.take());
    }
}

/// A phone's folders, all inside the data folder `data_dir` its host names.
pub(crate) fn mobile_dirs(data_dir: &Path) -> beryl_shell::Dirs {
    beryl_shell::Dirs::new(
        data_dir,
        data_dir.join("logs"),
        beryl_shell::Profile::current(),
    )
}

/// Records the commit this was built from (`BERYL_COMMIT`, from the build script) for the bug
/// reports it writes: an installed app runs from no checkout that git could be asked about.
pub fn record_commit() {
    beryl_session::bugs::set_build_commit(env!("BERYL_COMMIT"));
}

/// The input that tells the client which platform it runs on, so that `Cmd` in a shortcut
/// means the Command key on a Mac and Control elsewhere.
pub(crate) fn platform() -> Input {
    Input::Device(DeviceInput::Platform {
        mac: cfg!(target_os = "macos"),
    })
}

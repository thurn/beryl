//! Swapping to a ready version in the middle of an engine game ([`InGame`]).
//!
//! The new version resumes the game from its save, as it does after a launch, so the swap is
//! safe only where it resumes the game exactly as it was played. Before it asks for the swap,
//! the watch has the new version check that. At the first frame of each new turn at which the
//! player is deciding, it copies the game's save and starts the host as
//! `--check-resume <copy> <data folder> <version folder>`. That child process loads the new
//! library and replays the copy with no rebuild from a turn's beginning
//! (`vellum_session::check_resume`). A check that passes allows the swap at any later frame of
//! the same turn at which the player is deciding and the save is still byte for byte the copy:
//! the new version has then replayed exactly the game on screen. A save that changed waits for
//! the next turn's check.
//!
//! A version whose save format differs from the running one's is never swapped to in a game,
//! so that if it fails, the running version, which the host goes back to, can still resume the
//! game. A version whose check fails or cannot start is not checked again in this run; it
//! still takes over on the start screen or at the next launch.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use kit_frame::frame::Wake;
use serde_json::json;
use vellum_update::Layout;

/// How often the watch looks at a running check, or at the save after a check passed: a
/// second, in nanoseconds.
pub const LOOK_NS: u64 = 1_000_000_000;

/// How long a check may run before it is stopped and counts as failed.
const CHECK_TIMEOUT: Duration = Duration::from_mins(1);

/// The first argument of the host's resume check (`vellum_desktop`'s `check_resume`), which
/// installed hosts of interface minor 9 and later parse.
const CHECK_FLAG: &str = "--check-resume";

/// Runs the resume check of a copied save (the first path) with the version in the folder of the
/// second path, and says why it failed.
pub type Checker = Arc<dyn Fn(&Path, &Path) -> Result<(), String> + Send + Sync>;

/// What the in-game watch knows about the game in progress at a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    /// The game's turns so far, both players' together.
    pub turn: u16,
    /// Whether the game waits for the player's decision, so that the save is not changing.
    pub deciding: bool,
}

/// Decides when a ready version may replace the running one in the middle of a game.
pub struct InGame {
    layout: Layout,
    replays: PathBuf,
    save_format: u32,
    checker: Checker,
    /// The turn the last check started in.
    turn: Option<u16>,
    /// A commit not to swap to in this run: its check failed, or its save format differs.
    refused: Option<String>,
    /// The check in flight: its commit and, once it has ended, its result.
    running: Option<(String, Arc<Mutex<Option<Result<(), String>>>>)>,
    /// The commit whose check passed, for the copy of the save it checked.
    passed: Option<String>,
    /// Host clock (ns) when the watch last looked.
    looked: Option<u64>,
}

impl InGame {
    /// The watch for an app whose update folder is under `base`, whose saves are in `replays`,
    /// and whose running version writes saves of `save_format`, checking with the host at
    /// `host`.
    #[must_use]
    pub fn new(base: &Path, replays: PathBuf, save_format: u32, host: PathBuf) -> InGame {
        let data = base.to_owned();
        let checker: Checker = Arc::new(move |copy: &Path, version: &Path| {
            check_with_host(&host, &data, copy, version)
        });
        InGame::with_checker(base, replays, save_format, checker)
    }

    /// The same watch with `checker` in place of the host.
    #[must_use]
    pub fn with_checker(
        base: &Path,
        replays: PathBuf,
        save_format: u32,
        checker: Checker,
    ) -> InGame {
        InGame {
            layout: Layout::new(base),
            replays,
            save_format,
            checker,
            turn: None,
            refused: None,
            running: None,
            passed: None,
            looked: None,
        }
    }

    /// Where the copy of the save under check is kept.
    fn copy(&self) -> PathBuf {
        self.layout.root().join("check").join("save.json")
    }

    /// At a frame at host clock `clock` (ns) of a game at `moment`, with `commit` ready: the
    /// commit when the host may swap to it now, and when the watch next wants a frame.
    pub fn step(&mut self, commit: &str, moment: Moment, clock: u64) -> (Option<String>, Wake) {
        if self.refused.as_deref() == Some(commit) {
            return (None, Wake::Never);
        }
        if let Some(looked) = self.looked
            && clock < looked.saturating_add(LOOK_NS)
            && (self.running.is_some() || self.passed.is_some())
        {
            return (None, Wake::At(looked.saturating_add(LOOK_NS)));
        }
        self.looked = Some(clock);
        let later = Wake::At(clock.saturating_add(LOOK_NS));
        if let Some((checking, result)) = &self.running {
            let Some(result) = result.lock().unwrap_or_else(PoisonError::into_inner).take() else {
                return (None, later);
            };
            let checking = checking.clone();
            self.running = None;
            match result {
                Ok(()) => {
                    journal(
                        "the new version resumes the game as played",
                        &checking,
                        None,
                    );
                    self.passed = Some(checking);
                }
                Err(error) => {
                    self.refuse(
                        &checking,
                        "the new version does not resume the game",
                        &error,
                    );
                    return (None, Wake::Never);
                }
            }
        }
        if self.passed.as_deref() == Some(commit) {
            if moment.deciding && self.save_unchanged() {
                self.passed = None;
                return (Some(commit.to_owned()), Wake::Never);
            }
            if self.turn == Some(moment.turn) && !moment.deciding {
                return (None, later);
            }
            // The game went on past the save that was checked.
            self.passed = None;
        }
        if !moment.deciding || self.turn == Some(moment.turn) {
            return (None, Wake::Never);
        }
        self.turn = Some(moment.turn);
        if let Err(error) = self.start(commit) {
            self.refuse(commit, "the resume check did not start", &error);
            return (None, Wake::Never);
        }
        (None, later)
    }

    /// Copies the newest save and starts its check with the version of `commit`.
    fn start(&mut self, commit: &str) -> Result<(), String> {
        let format = self.save_format_of(commit)?;
        if format != self.save_format {
            return Err(format!(
                "its save format is {format}, the running version's {}",
                self.save_format
            ));
        }
        let save = vellum_session::newest_save(&self.replays).ok_or("there is no saved game")?;
        let copy = self.copy();
        if let Some(folder) = copy.parent() {
            std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        }
        std::fs::copy(&save, &copy).map_err(|error| error.to_string())?;
        let result = Arc::new(Mutex::new(None));
        let (checker, version, written) = (
            Arc::clone(&self.checker),
            self.layout.version(commit),
            Arc::clone(&result),
        );
        std::thread::Builder::new()
            .name("resume check".into())
            .spawn(move || {
                vellum_host::utility_thread();
                let checked = checker(&copy, &version);
                *written.lock().unwrap_or_else(PoisonError::into_inner) = Some(checked);
            })
            .map_err(|error| error.to_string())?;
        self.running = Some((commit.to_owned(), result));
        Ok(())
    }

    /// The save format the manifest of the downloaded version `commit` names.
    fn save_format_of(&self, commit: &str) -> Result<u32, String> {
        let bytes =
            std::fs::read(self.layout.manifest(commit)).map_err(|error| error.to_string())?;
        vellum_update::manifest::parse(&bytes)
            .map(|manifest| manifest.save_format)
            .map_err(|error| error.to_string())
    }

    /// Whether the newest save is still byte for byte the copy that was checked.
    fn save_unchanged(&self) -> bool {
        let read = |path: Option<PathBuf>| path.and_then(|path| std::fs::read(path).ok());
        let copy = read(Some(self.copy()));
        copy.is_some() && copy == read(vellum_session::newest_save(&self.replays))
    }

    fn refuse(&mut self, commit: &str, what: &str, error: &str) {
        journal(what, commit, Some(error));
        self.refused = Some(commit.to_owned());
    }
}

fn journal(what: &str, commit: &str, error: Option<&str>) {
    let data = json!({ "to": commit, "error": error });
    match error {
        None => vellum_session::journal::info("update", what, data),
        Some(_) => vellum_session::journal::warn("update", what, data),
    }
}

/// Starts the host at `host` to check `copy` with the version in `version`, under the data
/// folder `base`, and waits for it, for at most [`CHECK_TIMEOUT`]. The child's standard error,
/// beside the copy, says why it failed.
fn check_with_host(host: &Path, base: &Path, copy: &Path, version: &Path) -> Result<(), String> {
    let errors = copy.with_extension("log");
    let mut command = Command::new(host);
    command
        .arg(CHECK_FLAG)
        .arg(copy)
        .arg(base)
        .arg(version)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(File::create(&errors).map_err(|error| error.to_string())?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        /// `CREATE_NO_WINDOW`: the child opens no console window.
        const NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if started.elapsed() > CHECK_TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err("the check did not finish within a minute".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if status.success() {
        return Ok(());
    }
    let said = std::fs::read_to_string(&errors).unwrap_or_default();
    Err(format!("{status}: {}", said.trim()))
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;

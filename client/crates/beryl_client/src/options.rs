//! The app's command line (docs/beryl-3d.md, "Driving the running app"). `just client app` passes
//! it on, choosing the window for an agent's run and for a person's.

use std::path::PathBuf;
use std::time::Duration;

use app_client::settings::Graphics;
use beryl_host::{Class, ImageOrigin};

use crate::tier::Verdict;

/// What the app opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    /// No window: the windowless host draws into an offscreen target on a timer.
    None,
    /// A window that never takes focus and opens behind the others.
    Background,
    /// An ordinary window.
    Foreground,
    /// The whole display: what a person gets (decision C15).
    Fullscreen,
}

impl Window {
    /// The window a run without `--window` opens, given the saved Full Screen setting:
    /// `Fullscreen`, or `Foreground` for Windowed. `Background` and `None` are never saved.
    #[must_use]
    pub fn saved(mode: app_client::settings::WindowMode) -> Self {
        match mode {
            app_client::settings::WindowMode::Fullscreen => Self::Fullscreen,
            app_client::settings::WindowMode::Windowed => Self::Foreground,
        }
    }

    /// The word the command line and the frame log use for it.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Background => "background",
            Self::Foreground => "foreground",
            Self::Fullscreen => "fullscreen",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        [
            Self::None,
            Self::Background,
            Self::Foreground,
            Self::Fullscreen,
        ]
        .into_iter()
        .find(|window| window.word() == word)
    }
}

/// The app's options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// The recording to replay instead of a game.
    pub fixture: Option<String>,
    /// A replay file whose game to resume at its latest decision instead of the newest game,
    /// such as a bug report's `replay.json` (`--replay`). The game saves nothing.
    pub replay: Option<PathBuf>,
    /// A solo manual table save whose table to reopen instead of the newest game, such as a bug
    /// report's `table.jsonl` (`--table`).
    pub table: Option<PathBuf>,
    /// Where the clock stops: a moment as `just client` writes one (`1500ms`, `prompt:1`).
    pub pause_at: Option<String>,
    /// How long the run lasts before the app ends it.
    pub run_for: Option<Duration>,
    /// What `--window` asked to open, or `None` when it was not given, so that a person's run
    /// opens in the saved Full Screen mode (`Window::saved`).
    pub window: Option<Window>,
    /// Physical pixels to a logical point in a run with no window (`--scale`): 2 on macOS, the
    /// scale of a Retina display, so that an agent's run draws text as the desktop app does
    /// there, and 1 elsewhere. A window takes its display's scale instead.
    pub scale: u8,
    /// The drive script to play: a name in `client/drive`, or a path.
    pub drive: Option<String>,
    /// Use the checkout tuning and reload it when it changes (`--watch`).
    pub watch: bool,
    /// Busy threads to start, and their class (`--load`).
    pub load: Option<(usize, Class)>,
    /// How long each finished frame is held back before it is shown (`--slow-gpu`).
    pub slow_gpu: Option<Duration>,
    /// The rate the macOS display link is asked for from the start, which the host then never
    /// steps (`--fixed-hz`), for measuring late frames at one rate.
    pub fixed_hz: Option<u16>,
    /// With `fixture`, write that recording to this file as JSON and exit, for a phone's app to
    /// replay.
    pub write_fixture: Option<String>,
    /// Build a data folder from this build, store it in this folder of frozen folders and exit
    /// (`--freeze-install`).
    pub freeze_install: Option<PathBuf>,
    /// A fresh game in which this agent answers for the viewer, so that a run with no person
    /// plays a whole game and the AI searches (`--agent`).
    pub agent: Option<String>,
    /// With `agent`, the agent in the other seat.
    pub opponent: String,
    /// With `agent`, the deck's key (`beryl_protocol::DECKS`).
    pub deck: String,
    /// With `agent`, the game's seed.
    pub seed: u64,
    /// The scheduling class the session thread, and through it the AI's search threads, run
    /// in (`--search-class`): default, as in the web app, unless a run compares another.
    pub search_class: Class,
    /// Agents the start screen offers before the session's own, by name (`--offer`, given once
    /// for each). Its games are played against the first in place of the champion: a retired
    /// agent such as `expert`, which `just client stand-in` plays.
    pub offer: Vec<String>,
    /// How the tier is chosen for this run, in place of the saved setting (`--tier`).
    pub graphics: Option<Graphics>,
    /// The measurement's verdict at startup, in place of the one it measures (`--probe`).
    pub probe: Option<Verdict>,
    /// Crash on purpose, as this says, once the monitor of native crashes has started
    /// (`--crash-test`).
    #[cfg(feature = "tools")]
    pub crash_test: Option<crate::crash_test::Fault>,
    /// Where card images the cache lacks download from (`--images`, or else `BERYL_IMAGES`):
    /// Scryfall unless a tools build names a stub server or nowhere.
    pub images: ImageOrigin,
    /// Play a whole game of `deck` with seeded random input through the client, with no window,
    /// checking every frame, and print how it ended (`--autoplay`, `crate::autoplay`): the
    /// seed.
    pub autoplay: Option<u64>,
    /// With `autoplay`, the seat whose decisions the client answers (`--seat`, 0 or 1).
    pub seat: beryl_session::Seat,
    /// With `autoplay`, the window in logical points (`--size <width>x<height>`): the desktop's
    /// usual window unless given.
    pub size: (u16, u16),
    /// With `autoplay`, whether the interface checks run (`--checks all|none`): none for a run
    /// that fails only when the client or the session does, such as a panic that a fault on an
    /// earlier frame would otherwise hide.
    pub check: bool,
}

/// The agent across the table in a game `--agent` starts: the searching agent the prototype
/// measured, with the budget the web app gives it.
pub const OPPONENT: &str = "mcts-hidden";
/// The deck of a game `--agent` starts, unless `--deck` gives another.
pub const DECK: &str = beryl_protocol::DECKS[0].key;
/// The seed of a game `--agent` starts, unless `--seed` gives another: the prototype's.
pub const SEED: u64 = 20_261_114;

/// The window of an `--autoplay` run unless `--size` gives another: the desktop's usual window.
pub const AUTOPLAY_SIZE: (u16, u16) = (1440, 900);

/// The scale of a run with no window unless `--scale` gives another.
pub const WINDOWLESS_SCALE: u8 = if cfg!(target_os = "macos") { 2 } else { 1 };

/// Whether this build has the options only a debug build has (`--fixture`, `--replay`,
/// `--pause-at`, `--drive`, `--watch`, `--load`, `--slow-gpu`, `--fixed-hz`, `--agent`, `--opponent`, `--deck`, `--seed`,
/// `--search-class`, `--offer`, `--tier`, `--probe`, `--images`, `--crash-test`, `--autoplay`,
/// `--seat`, `--size` and `--checks`, and the
/// `BERYL_IMAGES` and `BERYL_SENTRY_DSN` environment variables).
pub const TOOLS: bool = cfg!(feature = "tools");

impl Options {
    /// Reads `arguments`, the command line after the program's name. With `tools` false, as in
    /// a release build, the options of `TOOLS` are not options and `BERYL_IMAGES` is ignored.
    ///
    /// # Errors
    ///
    /// When an argument is not an option, or an option's value is missing or malformed.
    pub fn parse(arguments: &[String], tools: bool) -> Result<Self, String> {
        let mut options = Self::defaults();
        let mut images = None;
        let mut rest = arguments.iter();
        while let Some(option) = rest.next() {
            let mut value = || {
                rest.next()
                    .cloned()
                    .ok_or_else(|| format!("{option} needs a value"))
            };
            match option.as_str() {
                "--fixture" if tools => options.fixture = Some(value()?),
                "--replay" if tools => options.replay = Some(existing_file("--replay", &value()?)?),
                "--table" if tools => options.table = Some(existing_file("--table", &value()?)?),
                "--pause-at" if tools => options.pause_at = Some(value()?),
                "--drive" if tools => options.drive = Some(value()?),
                "--watch" if tools => options.watch = true,
                "--load" if tools => options.load = Some(crate::load::parse(&value()?)?),
                "--slow-gpu" if tools => options.slow_gpu = Some(duration(&value()?)?),
                "--fixed-hz" if tools => options.fixed_hz = Some(rate(&value()?)?),
                "--write-fixture" if tools => options.write_fixture = Some(value()?),
                "--freeze-install" if tools => {
                    options.freeze_install = Some(PathBuf::from(value()?));
                }
                "--agent" if tools => options.agent = Some(value()?),
                "--opponent" if tools => options.opponent = value()?,
                "--deck" if tools => options.deck = deck(&value()?)?,
                "--seed" if tools => options.seed = seed(&value()?)?,
                "--search-class" if tools => {
                    let word = value()?;
                    options.search_class = Class::from_word(&word).ok_or_else(|| {
                        format!("--search-class {word}: a class is utility, default, initiated or interactive")
                    })?;
                }
                "--offer" if tools => options.offer.push(offered(value()?)?),
                "--tier" if tools => {
                    let word = value()?;
                    options.graphics = Some(crate::tier::graphics(&word).ok_or_else(|| {
                        format!("--tier {word}: a tier is automatic, baseline or enhanced")
                    })?);
                }
                "--probe" if tools => options.probe = Some(verdict(&value()?)?),
                "--images" if tools => images = Some(value()?),
                "--autoplay" | "--seat" | "--size" | "--checks" if tools => {
                    options.autoplay(option, &value()?)?;
                }
                #[cfg(feature = "tools")]
                "--crash-test" if tools => {
                    options.crash_test = Some(crate::crash_test::Fault::parse(&value()?)?);
                }
                "--for" => {
                    let text = value()?;
                    options.run_for = Some(match text.parse::<u64>() {
                        Ok(ms) => Duration::from_millis(ms),
                        Err(_) => duration(&text)?,
                    });
                }
                "--scale" => options.scale = scale(&value()?)?,
                "--window" => {
                    let word = value()?;
                    options.window = Some(Window::from_word(&word).ok_or_else(|| {
                        format!(
                            "--window {word}: a window is none, background, foreground or \
                             fullscreen"
                        )
                    })?);
                }
                _ => return Err(format!("{option} is not an option.\n{}", usage(tools))),
            }
        }
        if tools {
            options.images = crate::images::chosen(images, crate::images::from_environment())?;
        }
        options.validate()?;
        Ok(options)
    }

    /// The options of a run with none given.
    fn defaults() -> Self {
        Self {
            fixture: None,
            replay: None,
            table: None,
            pause_at: None,
            run_for: None,
            window: None,
            scale: WINDOWLESS_SCALE,
            drive: None,
            watch: false,
            load: None,
            slow_gpu: None,
            fixed_hz: None,
            write_fixture: None,
            freeze_install: None,
            agent: None,
            opponent: OPPONENT.to_owned(),
            deck: DECK.to_owned(),
            seed: SEED,
            search_class: Class::Default,
            offer: Vec::new(),
            graphics: None,
            probe: None,
            images: ImageOrigin::Live,
            autoplay: None,
            seat: beryl_session::Seat::P0,
            size: AUTOPLAY_SIZE,
            check: true,
            #[cfg(feature = "tools")]
            crash_test: None,
        }
    }

    /// Reads `value` as the value of `option`, one of the options of an `--autoplay` run.
    fn autoplay(&mut self, option: &str, value: &str) -> Result<(), String> {
        match option {
            "--autoplay" => self.autoplay = Some(seed(value)?),
            "--seat" => {
                self.seat = (value.parse().ok())
                    .and_then(beryl_session::Seat::try_new)
                    .ok_or_else(|| format!("--seat {value}: a seat is 0 or 1"))?;
            }
            "--size" => self.size = size(value)?,
            _ => {
                self.check = match value {
                    "all" => true,
                    "none" => false,
                    _ => return Err(format!("--checks {value}: the checks are all or none")),
                };
            }
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), String> {
        if self.replay.is_some()
            && (self.fixture.is_some() || self.agent.is_some() || self.table.is_some())
        {
            return Err(
                "--replay resumes a game, so it takes no --fixture, --agent or --table".to_owned(),
            );
        }
        if self.table.is_some() && (self.fixture.is_some() || self.agent.is_some()) {
            return Err(
                "--table reopens a manual table, so it takes no --fixture or --agent".to_owned(),
            );
        }
        Ok(())
    }
}

/// The startup measurement's verdict (`--probe`).
fn verdict(word: &str) -> Result<Verdict, String> {
    match word {
        "pass" => Ok(Verdict::Pass),
        "fail" => Ok(Verdict::Fail),
        word => Err(format!("--probe {word}: a verdict is pass or fail")),
    }
}

/// An agent the start screen offers (`--offer`): one that has a name.
fn offered(name: String) -> Result<String, String> {
    if beryl_search::agent(&name).is_none() {
        return Err(format!("--offer {name}: no agent has that name"));
    }
    Ok(name)
}

fn existing_file(flag: &str, value: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(value);
    if !path.is_file() {
        return Err(format!("{flag} {}: no such file", path.display()));
    }
    Ok(path)
}

/// The options this build takes, one line each.
#[must_use]
pub fn usage(tools: bool) -> String {
    let mut lines = vec![
        "usage: beryl [options]",
        "  --window none|background|foreground|fullscreen   what to open (the saved mode)",
        "  --for <duration>                                 end after this long (bare milliseconds or a unit)",
        "  --scale <1-4>                                    pixels per point with no window",
    ];
    if tools {
        lines.push("  --fixture <recording>                            replay a recording");
        lines.push(
            "  --replay <replay.json>                           resume that file's game, saving none",
        );
        lines.push(
            "  --table <table.jsonl>                            reopen that file's local manual table",
        );
        lines.push("  --watch                                          reload tuning files when they change");
        lines.push("  --pause-at <moment>                              stop the clock there");
        lines.push(
            "  --drive <script>                                 play a script of actions, then end",
        );
        lines.push(
            "  --load <threads>[:<class>]                       busy threads (class default)",
        );
        lines.push(
            "  --slow-gpu <duration>                            hold each frame back this long",
        );
        lines.push(
            "  --fixed-hz <rate>                                ask the display for this rate only",
        );
        lines.push(
            "  --write-fixture <path>                           write --fixture's recording, exit",
        );
        lines.push(
            "  --freeze-install <folder>                        freeze a data folder in <folder>, exit",
        );
        lines.push(
            "  --agent <name>                                   a new game this agent plays for you",
        );
        lines.push(
            "  --opponent <name>                                --agent's opponent (mcts-hidden)",
        );
        lines
            .push("  --deck <key>                                     --agent's deck (wu-control)");
        lines.push("  --seed <number>                                  --agent's game's seed");
        lines.push(
            "  --search-class <class>                           the AI's threads' class (default)",
        );
        lines.push(
            "  --offer <agent>                                  start screen's opponent (champion)",
        );
        lines.push(
            "  --tier automatic|baseline|enhanced               how the tier is chosen (setting)",
        );
        lines.push(
            "  --probe pass|fail                                the startup measurement's verdict",
        );
        lines.push(
            "  --images live|nowhere|<url>                      where card images download from (live)",
        );
        lines.push(
            "                                                   (or BERYL_IMAGES; nowhere draws no scans)",
        );
        lines.push(
            "  --crash-test null|abort|stack-overflow           crash once native crashes are watched",
        );
        lines.push(
            "  --autoplay <seed>                                play --deck with random input, check frames",
        );
        lines.push("  --seat 0|1                                       --autoplay's seat (0)");
        lines.push(
            "  --size <width>x<height>                          --autoplay's window (1440x900)",
        );
        lines.push(
            "  --checks all|none                                --autoplay's interface checks (all)",
        );
    }
    lines.join("\n")
}

/// The drive script `name` names: a file in `client/drive` named `<name>.drive`, or a
/// path.
#[cfg(feature = "tools")]
pub(crate) fn drive_script(name: &str) -> Result<beryl_host::Drive, String> {
    let scripts = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../drive");
    let path = if name.contains(['/', '\\']) {
        PathBuf::from(name)
    } else {
        scripts.join(format!("{name}.drive"))
    };
    if !path.exists() && !name.contains(['/', '\\']) {
        let known: Vec<String> = std::fs::read_dir(&scripts)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                if path.extension()? != "drive" {
                    return None;
                }
                Some(path.file_stem()?.to_string_lossy().into_owned())
            })
            .collect();
        return Err(format!(
            "--drive {name}: no such script; the scripts are {}",
            known.join(", ")
        ));
    }
    beryl_host::Drive::load(&path)
}

/// A scale of a run with no window: a whole number of physical pixels to a point, 1 to 4.
fn scale(text: &str) -> Result<u8, String> {
    text.parse()
        .ok()
        .filter(|scale| (1..=4).contains(scale))
        .ok_or_else(|| format!("--scale {text}: a scale is a whole number from 1 to 4"))
}

/// A deck key (`--deck`): one of `beryl_protocol::DECKS`.
pub(crate) fn deck(key: &str) -> Result<String, String> {
    if beryl_protocol::DECKS.iter().any(|choice| choice.key == key) {
        return Ok(key.to_owned());
    }
    let keys: Vec<&str> = beryl_protocol::DECKS
        .iter()
        .map(|choice| choice.key)
        .collect();
    Err(format!("--deck {key}: a deck is {}", keys.join(", ")))
}

/// A window in whole logical points (`--size`), written `<width>x<height>`.
fn size(text: &str) -> Result<(u16, u16), String> {
    text.split_once('x')
        .and_then(|(width, height)| Some((width.parse().ok()?, height.parse().ok()?)))
        .filter(|&(width, height): &(u16, u16)| width > 0 && height > 0)
        .ok_or_else(|| format!("--size {text}: a size is <width>x<height> in points, as 393x759"))
}

/// A game's seed (`--seed`).
fn seed(text: &str) -> Result<u64, String> {
    text.parse()
        .map_err(|_| format!("--seed {text}: a seed is a whole number"))
}

/// A rate in whole frames a second (`--fixed-hz`).
fn rate(text: &str) -> Result<u16, String> {
    text.parse()
        .ok()
        .filter(|hz| *hz > 0)
        .ok_or_else(|| format!("--fixed-hz {text}: a rate is whole frames a second"))
}

/// A duration written as `just client` writes one: a number and `ms` or `s` (`850ms`, `1.25s`).
fn duration(text: &str) -> Result<Duration, String> {
    let (number, scale) = if let Some(number) = text.strip_suffix("ms") {
        (number, 1e-3)
    } else if let Some(number) = text.strip_suffix('s') {
        (number, 1.0)
    } else {
        return Err(format!(
            "'{text}' is not a duration: write a number and ms or s, as in 850ms or 1.25s"
        ));
    };
    number
        .parse::<f64>()
        .ok()
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
        .map(|seconds| Duration::from_secs_f64(seconds * scale))
        .ok_or_else(|| format!("'{text}' is not a duration: '{number}' is not a number"))
}

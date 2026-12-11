//! The app's command line (docs/vellum-3d.md, "Driving the running app"). `just client app` passes
//! it on, choosing the window for an agent's run and for a person's.

use std::path::PathBuf;
use std::time::Duration;

use app_client::settings::Graphics;
use vellum_host::{Class, ImageOrigin};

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
#[expect(
    clippy::struct_excessive_bools,
    reason = "each bool is one independent command-line flag"
)]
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
    /// With `agent`, the deck's key (`vellum_protocol::DECKS`).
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
    /// Where card images the cache lacks download from (`--images`, or else `VELLUM_IMAGES`):
    /// Scryfall, unless a tools build names a stub server or nowhere, or runs with `--window
    /// none` (which defaults to nowhere).
    pub images: ImageOrigin,
    /// Play a game by seeded random input with every interface check on each frame, print the
    /// result and exit, with this seed (`--autoplay`, `crate::autoplay`). It plays `deck`, or
    /// starts at `autoplay_scenario`.
    pub autoplay: Option<u64>,
    /// With `autoplay`, the card and the name of its spec moment the run starts at in place of
    /// a deck's game (`--scenario <card>/<scenario>`).
    pub autoplay_scenario: Option<(String, String)>,
    /// With `autoplay_scenario`, the completer first drags an order's first item onto its last
    /// (`--reorder`).
    pub autoplay_reorder: bool,
    /// Print the first decision the viewer faces in each card spec moment, one JSON line per
    /// moment and seat, and exit (`--completion-list`).
    pub completion_list: bool,
    /// With `autoplay`, the human's seat, 0 or 1 (`--seat`).
    pub seat: u8,
    /// With `autoplay`, the window in logical points (`--window <width>x<height>`), in place of
    /// the desktop's 1440 by 900.
    pub autoplay_window: Option<(u16, u16)>,
    /// End the run as soon as the first frame has been shown (`--exit-at-first-frame`), so that
    /// a profiler run covers exactly the work from process start to the first frame.
    pub exit_at_first_frame: bool,
}

/// The agent across the table in a game `--agent` starts: the searching agent the prototype
/// measured, with the budget the web app gives it.
pub const OPPONENT: &str = "mcts-hidden";
/// The deck of a game `--agent` starts, unless `--deck` gives another.
pub const DECK: &str = vellum_protocol::RANDOM_DECK;
/// The seed of a game `--agent` starts, unless `--seed` gives another: the prototype's.
pub const SEED: u64 = 20_261_114;

/// The scale of a run with no window unless `--scale` gives another.
pub const WINDOWLESS_SCALE: u8 = if cfg!(target_os = "macos") { 2 } else { 1 };

/// Whether this build has the options only a debug build has (`--fixture`, `--replay`,
/// `--pause-at`, `--drive`, `--watch`, `--load`, `--slow-gpu`, `--fixed-hz`, `--agent`,
/// `--opponent`, `--deck`, `--seed`, `--search-class`, `--offer`, `--tier`, `--probe`,
/// `--images`, `--crash-test` and `--exit-at-first-frame`, and the `VELLUM_IMAGES`,
/// `VELLUM_SENTRY_DSN`, `VELLUM_POSTHOG_HOST` and `VELLUM_WORKER_BASE` environment variables).
pub const TOOLS: bool = cfg!(feature = "tools");

impl Options {
    /// Reads `arguments`, the command line after the program's name. With `tools` false, as in
    /// a release build, the options of `TOOLS` are not options and `VELLUM_IMAGES` is ignored.
    ///
    /// # Errors
    ///
    /// When an argument is not an option, or an option's value is missing or malformed.
    #[expect(
        clippy::too_many_lines,
        reason = "one match arm per command-line option, which a helper per arm would only scatter"
    )]
    pub fn parse(arguments: &[String], tools: bool) -> Result<Self, String> {
        let mut options = Self {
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
            autoplay_scenario: None,
            autoplay_reorder: false,
            completion_list: false,
            seat: 0,
            autoplay_window: None,
            exit_at_first_frame: false,
            #[cfg(feature = "tools")]
            crash_test: None,
        };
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
                "--autoplay" if tools => options.autoplay = Some(seed(&value()?)?),
                "--scenario" if tools => options.autoplay_scenario = Some(scenario(&value()?)?),
                "--reorder" if tools => options.autoplay_reorder = true,
                "--completion-list" if tools => options.completion_list = true,
                "--seat" if tools => options.seat = seat(&value()?)?,
                "--exit-at-first-frame" if tools => options.exit_at_first_frame = true,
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
                "--window" => options.set_window(&value()?, tools)?,
                _ => return Err(format!("{option} is not an option.\n{}", usage(tools))),
            }
        }
        if tools {
            options.set_images(images)?;
        }
        options.validate()?;
        Ok(options)
    }

    /// Reads `--window`: what to open, or with `tools` an `--autoplay` run's size.
    fn set_window(&mut self, word: &str, tools: bool) -> Result<(), String> {
        if tools && let Some(size) = window_size(word) {
            self.autoplay_window = Some(size);
            return Ok(());
        }
        self.window = Some(Window::from_word(word).ok_or_else(|| {
            format!(
                "--window {word}: a window is none, background, foreground or fullscreen, or \
                 <width>x<height> with --autoplay"
            )
        })?);
        Ok(())
    }

    /// Chooses `--images`, `VELLUM_IMAGES`, or the default for the parsed window.
    fn set_images(&mut self, images: Option<String>) -> Result<(), String> {
        let default = if self.window == Some(Window::None) {
            ImageOrigin::Nowhere
        } else {
            ImageOrigin::Live
        };
        self.images = crate::images::chosen(images, crate::images::from_environment(), default)?;
        Ok(())
    }

    fn validate(&self) -> Result<(), String> {
        if self.autoplay.is_some()
            && (self.fixture.is_some()
                || self.agent.is_some()
                || self.replay.is_some()
                || self.table.is_some())
        {
            return Err(
                "--autoplay plays a game of its own, so it takes no --fixture, --agent, --replay \
                 or --table"
                    .to_owned(),
            );
        }
        if self.autoplay.is_none() && self.autoplay_scenario.is_some() {
            return Err("--scenario starts an --autoplay run at a card's scenario".to_owned());
        }
        if self.autoplay_reorder && self.autoplay_scenario.is_none() {
            return Err("--reorder applies to an --autoplay run's --scenario".to_owned());
        }
        if self.autoplay.is_none() && self.autoplay_window.is_some() {
            return Err("--window <width>x<height> sizes an --autoplay run's window".to_owned());
        }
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
    if vellum_search::agent(&name).is_none() {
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
        "usage: vellum [options]",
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
        lines.push("  --deck <key>                                     --agent's deck (random)");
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
            "  --images live|nowhere|<url>                      where card images download from",
        );
        lines.push(
            "                                                   (nowhere with --window none, else live; or VELLUM_IMAGES)",
        );
        lines.push(
            "  --autoplay <seed>                                play --deck by random input, check, exit",
        );
        lines.push(
            "  --scenario <card>/<scenario>                     --autoplay from a spec moment, not --deck",
        );
        lines.push(
            "  --reorder                                        --scenario: drag an order's first item last",
        );
        lines.push(
            "  --completion-list                                print each spec moment's first decision as JSON",
        );
        lines.push("  --seat 0|1                                       --autoplay's seat (0)");
        lines.push(
            "  --window <width>x<height>                        --autoplay's window (1440x900)",
        );
        lines.push(
            "  --crash-test null|abort|stack-overflow           crash once native crashes are watched",
        );
        lines.push(
            "  --exit-at-first-frame                            end once the first frame is shown",
        );
    }
    lines.join("\n")
}

/// The drive script `name` names: a file in `client/drive` named `<name>.drive`, or a
/// path.
#[cfg(feature = "tools")]
pub(crate) fn drive_script(name: &str) -> Result<vellum_host::Drive, String> {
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
    vellum_host::Drive::load(&path)
}

/// A scale of a run with no window: a whole number of physical pixels to a point, 1 to 4.
fn scale(text: &str) -> Result<u8, String> {
    text.parse()
        .ok()
        .filter(|scale| (1..=4).contains(scale))
        .ok_or_else(|| format!("--scale {text}: a scale is a whole number from 1 to 4"))
}

/// A deck key (`--deck`): one of `vellum_protocol::DECKS`, or `vellum_protocol::RANDOM_DECK`.
pub(crate) fn deck(key: &str) -> Result<String, String> {
    if key == vellum_protocol::RANDOM_DECK
        || vellum_protocol::DECKS
            .iter()
            .any(|choice| choice.key == key)
    {
        return Ok(key.to_owned());
    }
    let keys: Vec<&str> = vellum_protocol::DECKS
        .iter()
        .map(|choice| choice.key)
        .chain([vellum_protocol::RANDOM_DECK])
        .collect();
    Err(format!("--deck {key}: a deck is {}", keys.join(", ")))
}

/// A game's seed (`--seed`).
fn seed(text: &str) -> Result<u64, String> {
    text.parse()
        .map_err(|_| format!("--seed {text}: a seed is a whole number"))
}

/// The card and spec moment an `--autoplay` run starts at (`--scenario <card>/<scenario>`).
fn scenario(text: &str) -> Result<(String, String), String> {
    match text.split_once('/') {
        Some((card, moment)) if !card.is_empty() && !moment.is_empty() => {
            Ok((card.to_owned(), moment.to_owned()))
        }
        _ => Err(format!(
            "--scenario {text}: a scenario is <card>/<scenario>"
        )),
    }
}

/// The human's seat in an `--autoplay` run (`--seat`): 0 or 1.
fn seat(text: &str) -> Result<u8, String> {
    match text {
        "0" => Ok(0),
        "1" => Ok(1),
        _ => Err(format!("--seat {text}: a seat is 0 or 1")),
    }
}

/// A window's size in whole logical points, `<width>x<height>`, if `word` writes one.
fn window_size(word: &str) -> Option<(u16, u16)> {
    let (width, height) = word.split_once('x')?;
    let size = (width.parse().ok()?, height.parse().ok()?);
    (size.0 > 0 && size.1 > 0).then_some(size)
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

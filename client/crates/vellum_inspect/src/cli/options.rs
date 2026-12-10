//! The options of every `just client` command that takes a recording (docs/vellum-3d.md, "The agent
//! interface"), read by one parser that the text commands and the picture program share.
//!
//! A recording is named as `just client list` prints it, or by a test's name,
//! `client:<recording>/<seat>/<width>x<height>[@<scale>]`, which also sets the seat, the window and
//! the scale. Common options are `--seat`, `--layout`, `--profile`, `--size`, `--scale`,
//! `--tier`, `--at`, `--do` (repeatable), `--json` and `--no-catch-up`, which plays every script
//! at real time however many updates wait, as the web interface does. A command adds options of
//! its own through [`Spec`], and reads them back with [`Options::value`] and [`Options::switch`].

use std::fmt::Write;

use app_client::driver::{Action, Moment};
use app_client::settings::FontScale;
use kit_base::data::profiles::SizeClass;
use kit_ui::input::Size;
use vellum_protocol::Seat;
use vellum_protocol::protocol::Side;

use crate::locale::Locale;
use crate::{recordings, stories};

/// Why a command line cannot be run. Its message says what was expected; the program exits
/// with status 2.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usage(pub String);

impl std::fmt::Display for Usage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The two visual tiers (docs/vellum-3d.md, "Rendering"). Text commands accept the option and
/// print the same tree in either, because the tiers differ only in shading; `png` and `film`
/// draw in the tier given.
pub use kit_ui::input::Tier;

/// A command's own options, beside the common ones.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spec {
    /// Whether the command takes a recording as its first argument.
    pub recording: bool,
    /// Options that take a value, as `--within`.
    pub values: &'static [&'static str],
    /// Options that take none, as `--full`.
    pub switches: &'static [&'static str],
}

/// A command line, read.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// The command's name, as `tree`.
    pub command: String,
    /// The recording's name as `list` prints it, if the command takes one.
    pub recording: Option<String>,
    /// The arguments that are not options, after the recording.
    pub rest: Vec<String>,
    pub seat: Side,
    pub size_class: SizeClass,
    /// A shipped profile explicitly requested by the command or saved in a story.
    pub(super) size_class_override: Option<SizeClass>,
    /// The logical size of the recording window. A story or profile supplies the default.
    pub size: Size,
    pub scale: f32,
    pub tier: Tier,
    pub locale: Locale,
    pub font_scale: FontScale,
    pub at: Moment,
    pub actions: Vec<Action>,
    /// Each action as it was written, for the printed command and a story's `action` lines.
    pub action_lines: Vec<String>,
    pub json: bool,
    /// Whether scripts play faster while many updates wait; real time with `--no-catch-up`.
    pub pace: Pace,
    /// The command's own options, in the order given, each with its value if it takes one.
    pub own: Vec<(String, Option<String>)>,
    /// Which options were given explicitly, so that the printed command can leave out the
    /// rest.
    sized: bool,
    at_given: bool,
}

/// How fast a recording's scripts play while many updates wait to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// Faster, as the app catches up (`data/client/catch-up.json`).
    CatchUp,
    /// At real time, as the web interface plays every script.
    RealTime,
}

pub(super) const PROFILE: &str = "--profile";

/// The common options and the form of their values.
const COMMON: [(&str, &str); 12] = [
    ("--seat", "you|opponent"),
    ("--layout", "desktop|phone"),
    (PROFILE, "<name>"),
    ("--size", "<width>x<height>"),
    ("--scale", "<number>"),
    ("--tier", "baseline|enhanced"),
    ("--locale", "en-US|doubled|japanese"),
    ("--font-scale", "100|115|130|150"),
    ("--at", "<moment>"),
    ("--do", "<action>"),
    ("--json", ""),
    ("--no-catch-up", ""),
];

impl Options {
    /// Reads `args`, the arguments after the command's name.
    ///
    /// # Errors
    ///
    /// When an option is unknown or its value cannot be read, or the recording is missing or
    /// named twice. Each message names what would have been accepted.
    fn defaults(command: &str) -> Self {
        Self {
            command: command.to_owned(),
            recording: None,
            rest: Vec::new(),
            seat: Side::YOU,
            size_class: SizeClass::Regular,
            size_class_override: None,
            size: Size::default(),
            scale: 1.0,
            tier: Tier::Baseline,
            locale: Locale::English,
            font_scale: FontScale::Normal,
            at: Moment::Named {
                name: app_client::driver::Name::Start,
                offset: app_client::driver::Offset::default(),
            },
            actions: Vec::new(),
            action_lines: Vec::new(),
            json: false,
            pace: Pace::CatchUp,
            own: Vec::new(),
            sized: false,
            at_given: false,
        }
    }

    pub fn parse(command: &str, args: &[String], spec: Spec) -> Result<Self, Usage> {
        let mut options = Self::defaults(command);
        let mut positional = Vec::new();
        let mut at = 0;
        let mut scale_given = false;
        while at < args.len() {
            let arg = &args[at];
            at += 1;
            if !arg.starts_with("--") {
                positional.push(arg.clone());
                continue;
            }
            // `--at=1500ms` is read as `--at 1500ms`.
            let (flag, inline) = match arg.split_once('=') {
                Some((flag, value)) => (flag, Some(value.to_owned())),
                None => (arg.as_str(), None),
            };
            let takes_value = COMMON.iter().any(|&(name, form)| {
                name == flag && !form.is_empty() && (name != PROFILE || spec.recording)
            }) || spec.values.contains(&flag);
            let is_switch = COMMON
                .iter()
                .any(|&(name, form)| name == flag && form.is_empty())
                || spec.switches.contains(&flag);
            if !takes_value && !is_switch {
                return Err(unknown_option(command, flag, spec));
            }
            let value = if takes_value {
                if let Some(value) = inline {
                    value
                } else {
                    let Some(value) = args.get(at) else {
                        return Err(Usage(format!("{flag} needs a value: {}", form(flag))));
                    };
                    at += 1;
                    value.clone()
                }
            } else {
                String::new()
            };
            options.set(flag, value, takes_value)?;
            scale_given |= flag == "--scale";
        }
        let mut positional = positional.into_iter();
        if spec.recording {
            let Some(name) = positional.next() else {
                if spec.switches.contains(&"--all") && options.switch("--all") {
                    return Ok(options);
                }
                return Err(Usage(format!(
                    "{command} needs a recording's name; `just client list` lists them"
                )));
            };
            let scene = options.test_name(&name)?;
            if !options.sized {
                options.size = crate::pages::usual_size(options.size_class).map_err(Usage)?;
            }
            if stories::is_story(&scene) && !name.starts_with("client:") {
                let story = stories::open(&scene).map_err(Usage)?;
                let header = story.header();
                if options.size_class_override.is_none() {
                    if !options.sized {
                        options.size = header.window;
                    }
                    options.size_class_override = Some(header.size_class);
                }
                if !scale_given {
                    options.scale = story.scale();
                }
            }
            options.recording = Some(scene);
            options.size_class = if let Some(class) = options.size_class_override {
                class
            } else {
                let data = crate::data::checkout_ref().map_err(Usage)?;
                data.profiles.for_size(options.size).size_class
            };
            options.apply_profile(&name, scale_given)?;
        }
        options.rest = positional.collect();
        Ok(options)
    }

    fn apply_profile(&mut self, recording: &str, scale_given: bool) -> Result<(), Usage> {
        let Some(name) = self.value(PROFILE) else {
            return Ok(());
        };
        if stories::is_story(self.name()) && !stories::is_recording_story(self.name()) {
            return Err(Usage("--profile takes a recording".to_owned()));
        }
        let definition = crate::pages::inspection_profile(name)
            .map_err(Usage)?
            .definition();
        self.size_class = definition.size_class;
        if !recording.starts_with("client:") {
            let window = definition.usual_window();
            if !self.sized {
                self.size = window.size;
            }
            if !scale_given {
                self.scale = window.scale;
            }
        }
        Ok(())
    }

    /// The value of the command's own option `flag`, the last if it was given several times.
    #[must_use]
    pub fn value(&self, flag: &str) -> Option<&str> {
        self.own
            .iter()
            .rev()
            .find(|(name, _)| name == flag)
            .and_then(|(_, value)| value.as_deref())
    }

    /// Whether the command's own switch `flag` was given.
    #[must_use]
    pub fn switch(&self, flag: &str) -> bool {
        self.own.iter().any(|(name, _)| name == flag)
    }

    /// The recording's name, for a command that takes one.
    #[must_use]
    pub fn name(&self) -> &str {
        self.recording.as_deref().unwrap_or_default()
    }

    /// The seat the recording is played for.
    #[must_use]
    pub fn seat_word(&self) -> &'static str {
        seat_word(self.seat)
    }

    /// The command line that prints this output again: every option that sets where and what
    /// is shown, the seat and window always, so that it can be pasted into another command.
    #[must_use]
    pub fn command_line(&self) -> String {
        let mut out = self.recording_command(&self.command);
        if self.recording.is_some() && self.at_given {
            let _ = write!(out, " --at {}", self.at);
        }
        for arg in &self.rest {
            let _ = write!(out, " {}", quote(arg));
        }
        if self.recording.is_none() && self.locale != Locale::English {
            let _ = write!(out, " --locale {}", self.locale.name());
        }
        if self.recording.is_none() && self.font_scale != FontScale::Normal {
            let _ = write!(out, " --font-scale {}", self.font_scale.percent());
        }
        for (flag, value) in &self.own {
            if flag == PROFILE && self.recording.is_some() {
                continue;
            }
            out.push(' ');
            out.push_str(flag);
            if let Some(value) = value {
                let _ = write!(out, " {}", quote(value));
            }
        }
        for line in &self.action_lines {
            let _ = write!(out, " --do {}", quote(line));
        }
        if self.json {
            out.push_str(" --json");
        }
        out
    }

    /// The command and the options that determine how the recording plays.
    pub(super) fn recording_command(&self, command: &str) -> String {
        let mut out = format!("just client {command}");
        let Some(name) = &self.recording else {
            return out;
        };
        let _ = write!(out, " {} --seat {}", quote(name), self.seat_word());
        let profile = self.value(PROFILE);
        if let Some(profile) = profile {
            let _ = write!(out, " --profile {}", quote(profile));
        } else if self.size_class == SizeClass::Compact
            || self.size_class_override.is_some()
            || stories::is_story(name)
        {
            let _ = write!(out, " --layout {}", self.size_class.legacy_layout());
        }
        let _ = write!(out, " --size {}", size_text(self.size));
        if profile.is_some() || (self.scale - 1.0).abs() > f32::EPSILON {
            let _ = write!(out, " --scale {}", self.scale);
        }
        if self.tier == Tier::Enhanced {
            out.push_str(" --tier enhanced");
        }
        if self.locale != Locale::English {
            let _ = write!(out, " --locale {}", self.locale.name());
        }
        if self.font_scale != FontScale::Normal {
            let _ = write!(out, " --font-scale {}", self.font_scale.percent());
        }
        if self.pace == Pace::RealTime {
            out.push_str(" --no-catch-up");
        }
        out
    }

    fn set(&mut self, flag: &str, value: String, takes_value: bool) -> Result<(), Usage> {
        let bad = |why: &str| Usage(format!("{flag} {value}: {why}; expected {}", form(flag)));
        match flag {
            "--seat" => self.seat = parse_seat(&value).ok_or_else(|| bad("not a seat"))?,
            "--layout" => {
                self.size_class =
                    SizeClass::from_legacy_layout(&value).ok_or_else(|| bad("not a layout"))?;
                self.size_class_override = Some(self.size_class);
            }
            "--size" => {
                self.size = parse_size(&value).ok_or_else(|| bad("not a size"))?;
                self.sized = true;
            }
            "--scale" => {
                self.scale = value
                    .parse::<f32>()
                    .ok()
                    .filter(|scale| scale.is_finite() && *scale > 0.0)
                    .ok_or_else(|| bad("not a positive number"))?;
            }
            "--tier" => {
                self.tier = match value.as_str() {
                    "baseline" => Tier::Baseline,
                    "enhanced" => Tier::Enhanced,
                    _ => return Err(bad("not a tier")),
                };
            }
            "--locale" => {
                self.locale = Locale::parse(&value).map_err(Usage)?;
            }
            "--font-scale" => {
                self.font_scale = crate::font_scale::parse(&value).map_err(Usage)?;
            }
            "--at" => {
                self.at = value
                    .parse()
                    .map_err(|error| Usage(format!("--at {value}: {error}")))?;
                self.at_given = true;
            }
            "--do" => {
                let action = value
                    .parse()
                    .map_err(|error| Usage(format!("--do {value}: {error}")))?;
                self.actions.push(action);
                self.action_lines.push(value);
            }
            "--json" => self.json = true,
            "--no-catch-up" => self.pace = Pace::RealTime,
            _ => self
                .own
                .push((flag.to_owned(), takes_value.then_some(value))),
        }
        Ok(())
    }

    /// The recording's name from `name`, which is either a name or a test's name, setting the
    /// seat and window from a test's name.
    fn test_name(&mut self, name: &str) -> Result<String, Usage> {
        let Some(test) = name.strip_prefix("client:") else {
            return Ok(name.to_owned());
        };
        let (test, font_scale) = crate::font_scale::from_test_name(test);
        if font_scale != FontScale::Normal {
            self.font_scale = font_scale;
        }
        let (test, locale) = Locale::from_test_name(test);
        if locale != Locale::English {
            self.locale = locale;
        }
        // A card spec moment's name has a slash of its own, so the seat and window are read from
        // the end.
        let mut parts = test.rsplitn(3, '/');
        let (Some(size), Some(seat), Some(recording)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(Usage(format!(
                "'{name}' is not a test's name: write client:<recording>/<seat>/<width>x<height>, as \
                 in client:verbs-zones/you/1600x900"
            )));
        };
        self.seat = parse_seat(seat).ok_or_else(|| {
            Usage(format!(
                "'{name}': '{seat}' is not a seat; expected you or opponent"
            ))
        })?;
        let (size, scale) = match size.split_once('@') {
            Some((size, scale)) => (size, Some(scale)),
            None => (size, None),
        };
        self.size = parse_size(size).ok_or_else(|| {
            Usage(format!(
                "'{name}': '{size}' is not a size; expected <width>x<height>, as in 1600x900"
            ))
        })?;
        if let Some(scale) = scale {
            self.scale = scale
                .parse()
                .ok()
                .filter(|scale: &f32| scale.is_finite() && *scale > 0.0)
                .ok_or_else(|| {
                    Usage(format!(
                        "'{name}': '{scale}' is not a scale; expected a positive number, as in \
                         1600x900@2"
                    ))
                })?;
        }
        self.sized = true;
        Ok(recording.to_owned())
    }
}

/// Checks that the recording `name` exists for `seat`.
///
/// # Errors
///
/// When it does not: the message names the seats it has, or the five nearest names.
pub fn known(name: &str, seat: Side) -> Result<(), Usage> {
    let names = recordings::names().map_err(Usage)?;
    let wanted = match seat {
        Side::YOU => Seat::P0,
        Side::OPPONENT => Seat::P1,
        _ => unreachable!("two seats"),
    };
    if names.iter().any(|(n, s)| n == name && *s == wanted) {
        return Ok(());
    }
    let seats: Vec<&str> = names
        .iter()
        .filter(|(n, _)| n == name)
        .map(|(_, s)| seat_word(side_of(*s)))
        .collect();
    if !seats.is_empty() {
        return Err(Usage(format!(
            "the recording '{name}' is not recorded for --seat {}, only for --seat {}",
            seat_word(seat),
            seats.join(" and --seat ")
        )));
    }
    let mut unique: Vec<&str> = names.iter().map(|(n, _)| n.as_str()).collect();
    unique.dedup();
    Err(Usage(format!(
        "no recording is named '{name}'. The nearest names are:\n{}\n`just client list` lists \
         every recording.",
        nearest(name, &unique)
            .iter()
            .map(|n| format!("  {n}"))
            .collect::<Vec<_>>()
            .join("\n")
    )))
}

/// The five of `names` nearest to `name`: those that start with it or contain it first, then by
/// edit distance to the whole name or to its start, whichever is nearer. The start counts so
/// that a misspelt prefix of a long name (`winds-of-abandn/exiles`) finds that name rather
/// than the short names a few edits away from it.
#[must_use]
pub fn nearest<'a>(name: &str, names: &[&'a str]) -> Vec<&'a str> {
    let length = name.chars().count();
    let mut sorted = names.to_vec();
    sorted.sort_by_key(|candidate| {
        let contains = candidate.contains(name) || name.contains(*candidate);
        let start: String = candidate.chars().take(length).collect();
        let distance =
            recordings::distance(candidate, name).min(recordings::distance(&start, name));
        (!contains, distance)
    });
    sorted.truncate(5);
    sorted
}

/// The seat a recording's messages are sent to, as the options name it.
#[must_use]
pub fn side_of(seat: Seat) -> Side {
    if seat == Seat::P0 {
        Side::YOU
    } else {
        Side::OPPONENT
    }
}

/// `you` or `opponent`.
#[must_use]
pub fn seat_word(seat: Side) -> &'static str {
    match seat {
        Side::YOU => "you",
        Side::OPPONENT => "opponent",
        _ => unreachable!("two seats"),
    }
}

/// A window's size as the options write it: `1600x900`.
#[must_use]
pub fn size_text(size: Size) -> String {
    format!("{}x{}", size.width, size.height)
}

/// `text` as one shell word: as it is when it needs no quoting, else in single quotes.
#[must_use]
pub fn quote(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:,+=@%".contains(c));
    if plain {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// The help text's list of common options.
#[must_use]
pub fn common_help() -> String {
    let mut out = String::new();
    for (flag, form) in COMMON {
        let _ = writeln!(out, "  {}", format!("{flag} {form}").trim_end());
    }
    out.push_str("  --profile selects a preview and takes precedence over --layout.\n");
    out.push_str("  With neither flag, the window's shorter side selects the profile.\n");
    out
}

fn parse_seat(word: &str) -> Option<Side> {
    match word {
        "you" => Some(Side::YOU),
        "opponent" => Some(Side::OPPONENT),
        _ => None,
    }
}

fn parse_size(text: &str) -> Option<Size> {
    let (width, height) = text.split_once('x')?;
    let width: f32 = width.parse().ok()?;
    let height: f32 = height.parse().ok()?;
    (width >= 1.0 && height >= 1.0 && width.is_finite() && height.is_finite())
        .then_some(Size { width, height })
}

fn form(flag: &str) -> String {
    let form = COMMON
        .iter()
        .find(|(name, _)| *name == flag)
        .map_or("a value", |(_, form)| form);
    format!("{flag} {form}")
}

fn unknown_option(command: &str, flag: &str, spec: Spec) -> Usage {
    let mut known: Vec<&str> = COMMON.iter().map(|(name, _)| *name).collect();
    known.extend(spec.values);
    known.extend(spec.switches);
    let near = nearest(flag, &known);
    Usage(format!(
        "{command} has no option {flag}; the nearest are {}. `just client {command} --help` lists \
         them.",
        near.join(", ")
    ))
}

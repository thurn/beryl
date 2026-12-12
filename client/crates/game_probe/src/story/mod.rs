//! Table and feature stories share a header with the toolkit's stories. Authored tables build
//! protocol views; captured moments keep the messages needed to reconstruct the client state.

mod capture;
mod records;
mod source;
mod table;

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Arc;

use kit_base::geometry::Insets;
use kit_probe::story::{Header, parse_header};
use kit_scene::rebinds::Overrides;
use vellum_protocol::ipc::FixtureMessage;
use vellum_protocol::protocol::Side;

pub use records::placeholder_records;
pub use source::Source;
#[cfg(feature = "stories")]
pub use table::TableStory;

/// Inputs for a settings sheet story, with omitted controls taking the app defaults.
#[derive(Clone, Debug, Default, PartialEq)]
#[allow(clippy::struct_excessive_bools)] // Each is one independent switch the story sets.
pub struct SettingsStory {
    pub scale: Option<f32>,
    pub screen: Option<String>,
    pub tab: Option<String>,
    pub confirm_concede: bool,
    pub game_over: bool,
    /// Whether the viewer has a decision open, which shows Choose for me.
    pub deciding: bool,
    pub languages_open: bool,
    pub info: Option<String>,
    pub music: Option<u8>,
    pub effects: Option<u8>,
    pub muted: Option<bool>,
    pub full_control: Option<bool>,
    pub graphics: Option<String>,
    pub enhanced_available: Option<bool>,
    pub fps_monitor: Option<bool>,
    pub master: Option<u8>,
    pub mute_in_background: Option<bool>,
    pub auto_tap: Option<bool>,
    pub auto_order: Option<bool>,
    pub auto_replacement: Option<bool>,
    pub collect_crash_reports: Option<bool>,
    pub collect_gameplay_logs: Option<bool>,
    pub colourblind: Option<bool>,
    /// The saved input overrides. A binding of `none` represents an explicitly unbound cell.
    pub input: Overrides,
    /// The settings that take one of a few values, by key, each written as the settings
    /// file writes it, such as `fps-limit 60` or `window-size 1600x900`.
    pub choices: Vec<(String, String)>,
}

/// The settings story keys whose value is one of a few words, with those words. A key with no
/// words, `window-size`, takes `<width>x<height>`.
pub const SETTINGS_CHOICES: &[(&str, &[&str])] = &[
    ("graphics", &["automatic", "baseline", "enhanced"]),
    (
        "locale",
        &[
            "english", "japanese", "french", "italian", "german", "spanish",
        ],
    ),
    ("fps-limit", &["display", "60", "30"]),
    ("window-mode", &["fullscreen", "windowed"]),
    ("render-scale", &["100", "85", "70", "50"]),
    ("window-size", &[]),
    ("font-scale", &["100", "115", "130", "150"]),
    ("reduce-motion", &["system", "on", "off"]),
    // `shown` makes the sheet's foot show a sample commit, as a host's build supplies.
    ("build", &["shown"]),
    // Transient Input-tab capture and conflict states.
    (
        "input-state",
        &["capture-key", "capture-button", "conflict"],
    ),
];

/// Whether `value` is `<width>x<height>`, each a whole number above zero.
fn is_size(value: &str) -> bool {
    value.split_once('x').is_some_and(|(width, height)| {
        [width, height]
            .into_iter()
            .all(|n| n.parse::<u32>().is_ok_and(|n| n > 0))
    })
}

/// A moment played from its own stream of protocol messages, without the recordings pack.
#[derive(Clone, Debug, PartialEq)]
pub struct Capture {
    /// Used to reproduce built-in driver cues on stress boards.
    pub source: String,
    pub at: u64,
    pub seat: Side,
    pub scale: f32,
    pub catch_up: bool,
    pub messages: Vec<FixtureMessage>,
    /// The story sources supplied by the host. Older captures omit this input.
    pub story_catalog: Option<Arc<[Source]>>,
    /// The fixture control pressed after the last recorded view comes to rest.
    pub end_press: Option<String>,
    /// Driver actions taken at the captured moment before drawing the story.
    pub actions: Vec<String>,
}

/// The game and app story forms.
#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    #[cfg(feature = "stories")]
    Table(TableStory),
    Settings(SettingsStory),
    /// A feature exercised through the full client over a sequence of recorded inputs.
    Replay(Vec<FixtureMessage>),
    Capture {
        feature: Option<String>,
        capture: Capture,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Story {
    pub header: Header,
    pub profile: Option<String>,
    /// The safe area each window the story is shown in leaves at its edges, from a line
    /// `safe <top> <right> <bottom> <left>` in logical points, such as a notched laptop's top
    /// inset. Without one, the window takes its profile's test inset.
    pub safe_area: Option<Insets>,
    /// The interface font scale percent carried into the client's settings for the run, from a
    /// line `font-scale <percent>` (`100`, `115`, `130` or `150`).
    pub font_scale: Option<u32>,
    pub body: Body,
}

impl Story {
    /// Reads a table or feature story, reporting errors with their source line.
    ///
    /// # Errors
    ///
    /// When the header or any input line is invalid.
    pub fn parse(source: &str) -> Result<Self, String> {
        let mut lines = source.lines();
        let (kind, header) = parse_header(lines.next().unwrap_or_default())
            .ok_or("line 1: write story <table|feature> <width>x<height> <desktop|phone>")?;
        let lines: Vec<_> = lines
            .enumerate()
            .map(|(index, line)| (index + 2, line.trim()))
            .filter(|(_, line)| !line.is_empty() && !line.starts_with("//"))
            .collect();
        let profile = lines
            .first()
            .and_then(|(_, line)| line.strip_prefix("profile "))
            .map(str::to_owned);
        let lines = &lines[usize::from(profile.is_some())..];
        let safe_area = match lines.first() {
            Some(&(index, line)) if line.starts_with("safe ") => {
                Some(parse_safe(&line["safe ".len()..]).ok_or_else(|| {
                    format!("line {index}: write safe <top> <right> <bottom> <left>")
                })?)
            }
            _ => None,
        };
        let lines = &lines[usize::from(safe_area.is_some())..];
        let colourblind = match lines.first() {
            Some(&(index, line)) if line.starts_with("colourblind ") => Some(
                parse_colourblind(&line["colourblind ".len()..])
                    .ok_or_else(|| format!("line {index}: write colourblind <on|off>"))?,
            ),
            _ => None,
        };
        let lines = &lines[usize::from(colourblind.is_some())..];
        let font_scale = match lines.first() {
            Some(&(index, line)) if line.starts_with("font-scale ") => Some(
                parse_font_scale(&line["font-scale ".len()..])
                    .ok_or_else(|| format!("line {index}: write font-scale <100|115|130|150>"))?,
            ),
            _ => None,
        };
        let lines = &lines[usize::from(font_scale.is_some())..];
        let (feature, inputs) = match kind {
            "table" => (None, lines),
            "feature" => {
                let Some(((index, line), inputs)) = lines.split_first() else {
                    return Err("line 2: write feature <id>".to_owned());
                };
                let id = line
                    .strip_prefix("feature ")
                    .filter(|id| !id.is_empty() && !id.contains(char::is_whitespace))
                    .ok_or_else(|| format!("line {index}: write feature <id>"))?;
                (Some(id), inputs)
            }
            _ => return Err(format!("line 1: unknown story kind {kind:?}")),
        };
        let mut body = if inputs
            .first()
            .is_some_and(|(_, line)| line.starts_with("capture "))
        {
            Body::Capture {
                feature: feature.map(str::to_owned),
                capture: Capture::parse(inputs)?,
            }
        } else {
            match feature {
                #[cfg(feature = "stories")]
                None => Body::Table(TableStory::parse(inputs, None)?),
                #[cfg(not(feature = "stories"))]
                None => return Err("authored tables must be compiled to a recording".to_owned()),
                Some(_) if inputs.first().is_some_and(|(_, line)| *line == "replay") => {
                    Body::Replay(capture::read_replay(&inputs[1..])?)
                }
                Some("settings") => Body::Settings(SettingsStory::parse(inputs)?),
                #[cfg(feature = "stories")]
                Some(id) if inputs.first().is_some_and(|(_, line)| *line == "manual") => {
                    Body::Table(TableStory::parse(inputs, Some(id))?)
                }
                Some(id) => return Err(format!("no authored inputs for feature {id:?}")),
            }
        };
        if let Some(on) = colourblind {
            let event = FixtureMessage::Event {
                event: crate::driver::COLOURBLIND.to_owned(),
                payload: serde_json::Value::Bool(on),
            };
            match &mut body {
                #[cfg(feature = "stories")]
                Body::Table(table) => table.extra.push(event),
                Body::Capture { capture, .. } => capture.messages.push(event),
                Body::Replay(messages) => messages.push(event),
                Body::Settings(settings) => {
                    settings.colourblind.get_or_insert(on);
                }
            }
        }
        Ok(Self {
            header,
            profile,
            safe_area,
            font_scale,
            body,
        })
    }
}

/// A colourblind setting in a story header (`on`, `off`, `true` or `false`).
fn parse_colourblind(word: &str) -> Option<bool> {
    match word.trim() {
        "on" | "true" => Some(true),
        "off" | "false" => Some(false),
        _ => None,
    }
}

/// An interface font scale percent in a story header (`100`, `115`, `130` or `150`).
fn parse_font_scale(word: &str) -> Option<u32> {
    match word.trim() {
        "100" => Some(100),
        "115" => Some(115),
        "130" => Some(130),
        "150" => Some(150),
        _ => None,
    }
}

/// Four insets in logical points, top, right, bottom and left, none negative.
fn parse_safe(words: &str) -> Option<Insets> {
    let values: Vec<f32> = words
        .split_whitespace()
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let &[top, right, bottom, left] = values.as_slice() else {
        return None;
    };
    values
        .iter()
        .all(|value| value.is_finite() && *value >= 0.0)
        .then_some(Insets {
            top,
            right,
            bottom,
            left,
        })
}

fn header_text(header: Header, kind: &str, profile: Option<&str>) -> String {
    let mut text = header.line(kind);
    if let Some(profile) = profile {
        let _ = writeln!(text, "profile {profile}");
    }
    text
}

impl Capture {
    fn parse(lines: &[(usize, &str)]) -> Result<Self, String> {
        let (index, line) = lines[0];
        let mut words = line.split_whitespace();
        let _ = words.next();
        let values = (|| {
            let source = words.next()?.to_owned();
            let at = words.next()?.parse().ok()?;
            let seat = match words.next()? {
                "you" => Side::YOU,
                "opponent" => Side::OPPONENT,
                _ => return None,
            };
            let scale: f32 = words.next()?.parse().ok()?;
            let catch_up = match words.next()? {
                "catch-up" => true,
                "real-time" => false,
                _ => return None,
            };
            (scale.is_finite() && scale > 0.0 && words.next().is_none())
                .then_some((source, at, seat, scale, catch_up))
        })();
        let Some((source, at, seat, scale, catch_up)) = values else {
            return Err(format!(
                "line {index}: write capture <source> <nanoseconds> <seat> <scale> <catch-up|real-time>"
            ));
        };
        let mut inputs = &lines[1..];
        let story_catalog = if let Some((&(index, line), rest)) = inputs.split_first()
            && let Some(json) = line.strip_prefix("story-catalog ")
        {
            inputs = rest;
            let sources: Vec<Source> =
                serde_json::from_str(json).map_err(|error| format!("line {index}: {error}"))?;
            Some(sources.into())
        } else {
            None
        };
        let end_press = if let Some((&(_, line), rest)) = inputs.split_first()
            && let Some(locator) = line.strip_prefix("end-press ")
        {
            inputs = rest;
            Some(locator.to_owned())
        } else {
            None
        };
        let (actions, messages) = inputs.split_at(
            inputs
                .iter()
                .take_while(|(_, line)| line.starts_with("action "))
                .count(),
        );
        let actions = actions
            .iter()
            .map(|(_, line)| line["action ".len()..].to_owned())
            .collect();
        let messages = capture::read(messages)?;
        Ok(Self {
            source,
            at,
            seat,
            scale,
            catch_up,
            messages,
            story_catalog,
            end_press,
            actions,
        })
    }

    /// Writes a complete table or feature story. Keep protocol messages because the exact
    /// frame can depend on earlier transitions, prompt replies and effects still on screen.
    ///
    /// # Errors
    ///
    /// When the catalog or a recorded message cannot be written as JSON.
    pub fn write(
        &self,
        header: Header,
        feature: Option<&str>,
        profile: Option<&str>,
    ) -> Result<String, serde_json::Error> {
        let kind = if feature.is_some() {
            "feature"
        } else {
            "table"
        };
        let mut text = header_text(header, kind, profile);
        if let Some(id) = feature {
            let _ = writeln!(text, "feature {id}");
        }
        let seat = match self.seat {
            Side::YOU => "you",
            Side::OPPONENT => "opponent",
            _ => unreachable!("two seats"),
        };
        let pace = if self.catch_up {
            "catch-up"
        } else {
            "real-time"
        };
        let _ = writeln!(
            text,
            "capture {} {} {seat} {} {pace}",
            self.source, self.at, self.scale
        );
        if let Some(sources) = &self.story_catalog {
            let _ = writeln!(
                text,
                "story-catalog {}",
                serde_json::to_string(sources.as_ref())?
            );
        }
        if let Some(locator) = &self.end_press {
            let _ = writeln!(text, "end-press {locator}");
        }
        for action in &self.actions {
            let _ = writeln!(text, "action {action}");
        }
        for message in &self.messages {
            capture::write(&mut text, message)?;
        }
        Ok(text)
    }
}

impl SettingsStory {
    /// The value the story gives the one-of-a-few-words setting `key`, such as `fps-limit`.
    #[must_use]
    pub fn choice(&self, key: &str) -> Option<&str> {
        if key == "graphics" {
            return self.graphics.as_deref();
        }
        self.choices
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.as_str())
    }

    /// Writes editable state and view inputs for a settings sheet.
    #[must_use]
    pub fn write(&self, header: Header, profile: Option<&str>) -> String {
        let mut text = header_text(header, "feature", profile);
        let _ = writeln!(text, "feature settings");
        if let Some(scale) = self.scale {
            let _ = writeln!(text, "scale {scale}");
        }
        if let Some(screen) = &self.screen {
            let _ = writeln!(text, "screen {screen}");
        }
        if let Some(tab) = &self.tab {
            let _ = writeln!(text, "tab {tab}");
        }
        let _ = writeln!(
            text,
            "confirm-concede {}\ngame-over {}",
            self.confirm_concede, self.game_over
        );
        if self.deciding {
            text.push_str("deciding true\n");
        }
        if let Some(info) = &self.info {
            let _ = writeln!(text, "info {info}");
        }
        if self.languages_open {
            let _ = writeln!(text, "languages-open true");
        }
        for (key, level) in [
            ("master", self.master),
            ("music", self.music),
            ("effects", self.effects),
        ] {
            if let Some(level) = level {
                let _ = writeln!(text, "{key} {level}");
            }
        }
        for (key, value) in [
            ("muted", self.muted),
            ("mute-in-background", self.mute_in_background),
            ("full-control", self.full_control),
            ("auto-tap", self.auto_tap),
            ("auto-order", self.auto_order),
            ("auto-replacement", self.auto_replacement),
            ("collect-crash-reports", self.collect_crash_reports),
            ("collect-gameplay-logs", self.collect_gameplay_logs),
            ("colourblind", self.colourblind),
            ("fps-monitor", self.fps_monitor),
            ("enhanced-available", self.enhanced_available),
        ] {
            if let Some(value) = value {
                let _ = writeln!(text, "{key} {value}");
            }
        }
        if let Some(graphics) = &self.graphics {
            let _ = writeln!(text, "graphics {graphics}");
        }
        for (key, value) in &self.choices {
            let _ = writeln!(text, "{key} {value}");
        }
        for (key, bindings) in [
            ("key-binding", &self.input.keyboard),
            ("button-binding", &self.input.controller),
        ] {
            for (action, binding) in bindings {
                let value = binding.as_deref().unwrap_or("none");
                let _ = writeln!(text, "{key} {action} {value}");
            }
        }
        text
    }

    fn parse(lines: &[(usize, &str)]) -> Result<Self, String> {
        let mut settings = Self::default();
        for &(index, line) in lines {
            settings
                .set(line)
                .map_err(|error| format!("line {index}: {error}"))?;
        }
        Ok(settings)
    }

    fn set(&mut self, line: &str) -> Result<(), String> {
        let (key, value) = line
            .split_once(' ')
            .ok_or("write a settings key followed by a value")?;
        let boolean = || {
            value
                .parse()
                .map_err(|_| format!("{key} takes true or false"))
        };
        let level = || {
            value
                .parse::<u8>()
                .ok()
                .filter(|&n| n <= 100)
                .ok_or_else(|| format!("{key} takes a level from 0 to 100"))
        };
        match key {
            "scale" => {
                self.scale = Some(
                    value
                        .parse::<f32>()
                        .ok()
                        .filter(|scale| scale.is_finite() && *scale > 0.0)
                        .ok_or("scale takes a positive number")?,
                );
            }
            "screen"
                if matches!(
                    value,
                    "start" | "game" | "lobby" | "table" | "gallery" | "testing"
                ) =>
            {
                self.screen = Some(value.to_owned());
            }
            "screen" => {
                return Err("screen takes start, game, lobby, table, gallery or testing".to_owned());
            }
            "tab" if matches!(value, "gameplay" | "graphics" | "audio" | "input") => {
                self.tab = Some(value.to_owned());
            }
            "tab" => return Err("tab takes gameplay, graphics, audio or input".to_owned()),
            "confirm-concede" => self.confirm_concede = boolean()?,
            "game-over" => self.game_over = boolean()?,
            "deciding" => self.deciding = boolean()?,
            "languages-open" => self.languages_open = boolean()?,
            "info"
                if matches!(
                    value,
                    "auto-tap"
                        | "auto-order"
                        | "auto-replacement"
                        | "quality"
                        | "resolution"
                        | "reduce-motion"
                        | "colourblind"
                        | "crash-reports"
                        | "gameplay-logs"
                ) =>
            {
                self.info = Some(value.to_owned());
            }
            "info" => return Err("unknown settings explanation".to_owned()),
            "music" => self.music = Some(level()?),
            "effects" => self.effects = Some(level()?),
            "muted" => self.muted = Some(boolean()?),
            "full-control" => self.full_control = Some(boolean()?),
            "fps-monitor" => self.fps_monitor = Some(boolean()?),
            "enhanced-available" => self.enhanced_available = Some(boolean()?),
            "master" => self.master = Some(level()?),
            "mute-in-background" => self.mute_in_background = Some(boolean()?),
            "auto-tap" => self.auto_tap = Some(boolean()?),
            "auto-order" => self.auto_order = Some(boolean()?),
            "auto-replacement" => self.auto_replacement = Some(boolean()?),
            "collect-crash-reports" => self.collect_crash_reports = Some(boolean()?),
            "collect-gameplay-logs" => self.collect_gameplay_logs = Some(boolean()?),
            "colourblind" => self.colourblind = Some(boolean()?),
            "key-binding" => set_binding(&mut self.input.keyboard, key, value)?,
            "button-binding" => set_binding(&mut self.input.controller, key, value)?,
            _ => {
                let Some(&(_, words)) = SETTINGS_CHOICES.iter().find(|(name, _)| *name == key)
                else {
                    return Err(format!("unknown settings input {key:?}"));
                };
                if words.is_empty() && !is_size(value) {
                    return Err(format!("{key} takes <width>x<height>"));
                }
                if !words.is_empty() && !words.contains(&value) {
                    return Err(format!("{key} takes one of {}", words.join(", ")));
                }
                if key == "graphics" {
                    self.graphics = Some(value.to_owned());
                } else {
                    self.choices.retain(|(name, _)| name != key);
                    self.choices.push((key.to_owned(), value.to_owned()));
                }
            }
        }
        Ok(())
    }
}

fn set_binding(
    bindings: &mut BTreeMap<String, Option<String>>,
    key: &str,
    value: &str,
) -> Result<(), String> {
    let (action, binding) = value
        .split_once(' ')
        .filter(|(action, binding)| !action.is_empty() && !binding.is_empty())
        .ok_or_else(|| format!("{key} takes an action id and a binding or none"))?;
    bindings.insert(
        action.to_owned(),
        (binding != "none").then(|| binding.to_owned()),
    );
    Ok(())
}

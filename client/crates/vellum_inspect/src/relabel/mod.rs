//! `just client relabel`: rewrites the English text that stories and fixture files recorded
//! before the protocol carried message ids as those ids, by looking the text up in the English
//! Fluent files rather than recording it again.
//!
//! A string is rewritten only where the protocol type holds a `Msg`. Rather than walk each
//! protocol type, the rewriter puts the message's JSON form in place of the string and keeps it
//! only if the whole view or message still reads as its protocol type: a `String` field refuses
//! a map. Text that is data, such as a card's or a player's name, matches no message and stays
//! a bare string.

mod matcher;
mod patterns;

use std::fmt::Write;

use serde::de::DeserializeOwned;
use serde_json::Value;
use vellum_messages::{MessageId, Msg};
use vellum_protocol::card_records::CardRecords;
use vellum_protocol::ipc::{
    self, FixtureMessage, LobbyUpdate, SavedTable, TableActReply, TableConnectionError,
};
use vellum_protocol::prompt::ClickReply;
use vellum_protocol::{AgentView, GameUpdate};

pub use matcher::{Candidate, Matcher};

/// What a rewrite found that a person may want to know.
#[derive(Debug, Default)]
pub struct Report {
    /// Strings rewritten as message ids.
    pub rewritten: usize,
    /// Strings where more than one message formats to the text: where it is, the text, the id
    /// taken, and every id that matched.
    pub chosen: Vec<(String, String, String, Vec<String>)>,
    /// Strings in a `Msg` field that no message formats to: where each is, and its text.
    pub literal: Vec<(String, String)>,
    /// Messages whose type the rewriter does not know, so whose strings it left alone, each with
    /// the strings in it that some message formats to.
    pub unknown: Vec<(String, Vec<String>)>,
}

impl Report {
    /// The report as lines of text, each beginning with `where` and the line it is about.
    #[must_use]
    pub fn text(&self, place: &str) -> String {
        let mut out = String::new();
        for (path, text, taken, all) in &self.chosen {
            let _ = writeln!(
                out,
                "{place} chose {taken} for {text:?} at {path} (of {})",
                all.join(", ")
            );
        }
        for (path, text) in &self.literal {
            let _ = writeln!(out, "{place} left {text:?} literal at {path}: no message");
        }
        for (what, texts) in &self.unknown {
            let _ = writeln!(out, "{place} skipped {what}, which holds {texts:?}");
        }
        out
    }
}

/// The protocol type a recorded value reads as.
#[derive(Clone, Copy)]
enum Kind {
    /// A story's `view` line: a game update without its objects, which follow as card lines.
    StoryView,
    /// A recorded message.
    Message,
}

/// `text`, a story, with the recorded text in its `view` and `message` lines rewritten as
/// message ids. Every other line is kept as it is.
///
/// # Errors
///
/// When a `view` or `message` line is not JSON.
pub fn story(matcher: &Matcher, text: &str, report: &mut Report) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let (body, end) = match line.strip_suffix('\n') {
            Some(body) => (body, "\n"),
            None => (line, ""),
        };
        let parts = [("view ", Kind::StoryView), ("message ", Kind::Message)];
        let Some((prefix, kind, json)) = parts
            .iter()
            .find_map(|&(prefix, kind)| body.strip_prefix(prefix).map(|json| (prefix, kind, json)))
        else {
            out.push_str(line);
            continue;
        };
        let mut value: Value =
            serde_json::from_str(json).map_err(|error| format!("line {}: {error}", index + 1))?;
        let place = format!("line {}", index + 1);
        if rewrite(matcher, kind, &mut value, &place, report) {
            out.push_str(prefix);
            out.push_str(&written(kind, value)?);
            out.push_str(end);
        } else {
            out.push_str(line);
        }
    }
    Ok(out)
}

/// `text`, a fixture file (`{"messages": [...]}`), with the recorded text in its messages
/// rewritten as message ids.
///
/// # Errors
///
/// When the file is not JSON with a list of messages.
pub fn fixture(matcher: &Matcher, text: &str, report: &mut Report) -> Result<String, String> {
    let mut value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let messages = value
        .get_mut("messages")
        .and_then(Value::as_array_mut)
        .ok_or("a fixture file holds a list of messages")?;
    let mut changed = false;
    for (index, message) in messages.iter_mut().enumerate() {
        changed |= rewrite(
            matcher,
            Kind::Message,
            message,
            &format!("message {index}"),
            report,
        );
    }
    if !changed {
        return Ok(text.to_owned());
    }
    // Written as a `Fixture`, so that each message's fields keep the order the app writes.
    let fixture: ipc::Fixture = serde_json::from_value(value).map_err(|error| error.to_string())?;
    let mut out = serde_json::to_string(&fixture).map_err(|error| error.to_string())?;
    if text.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}

/// `value` as a line writes it. A message goes through `FixtureMessage`, so that its fields keep
/// the order the app writes them in (`kind` first); a view is a JSON object, as it was recorded.
fn written(kind: Kind, value: Value) -> Result<String, String> {
    match kind {
        Kind::StoryView => serde_json::to_string(&value),
        Kind::Message => serde_json::from_value::<FixtureMessage>(value)
            .and_then(|message| serde_json::to_string(&message)),
    }
    .map_err(|error| error.to_string())
}

/// Rewrites each string in `value` that a message formats to and that sits in a `Msg` field.
/// Returns whether anything changed.
fn rewrite(
    matcher: &Matcher,
    kind: Kind,
    value: &mut Value,
    place: &str,
    report: &mut Report,
) -> bool {
    let Some((field, fits)) = checker(kind, value) else {
        let texts: Vec<String> = strings(value)
            .into_iter()
            .filter_map(|(_, text)| {
                let found = matcher.messages(&text);
                found
                    .iter()
                    .any(|candidate| !candidate.loose)
                    .then_some(text)
            })
            .collect();
        if !texts.is_empty() {
            report
                .unknown
                .push((format!("{place} ({})", describe(value)), texts));
        }
        return false;
    };
    let mut changed = false;
    for (pointer, text) in strings(value) {
        if !pointer.starts_with(field) {
            continue;
        }
        let at = format!("{place} {pointer}");
        let ordered = by_area(&pointer, matcher.messages(&text));
        if ordered.is_empty() {
            if holds_msg(value, &pointer, &fits) {
                report.literal.push((at, text));
            }
            continue;
        }
        let Some(target) = value.pointer_mut(&pointer) else {
            continue;
        };
        // A field that refuses one message refuses every one, so only the first is tried.
        let msg = ordered[0].msg.clone();
        *target = serde_json::to_value(&msg).expect("a message serializes");
        if !fits(value) {
            let target = value
                .pointer_mut(&pointer)
                .expect("the string is still there");
            *target = Value::String(text);
            continue;
        }
        changed = true;
        report.rewritten += 1;
        let ids: Vec<String> = ordered
            .iter()
            .map(|candidate| name(&candidate.msg))
            .collect();
        let distinct: Vec<&String> = ids
            .iter()
            .enumerate()
            .filter(|(index, id)| !ids[..*index].contains(id))
            .map(|(_, id)| id)
            .collect();
        if distinct.len() > 1 {
            report.chosen.push((at, text, name(&msg), ids));
        }
    }
    changed
}

/// Whether a value still reads as its protocol type.
type Check = Box<dyn Fn(&Value) -> bool>;

/// The part of a value that holds its protocol type, as a JSON pointer prefix, and the test that
/// the value still reads as that type; none for a message whose type the rewriter does not know.
fn checker(kind: Kind, value: &Value) -> Option<(&'static str, Check)> {
    match kind {
        Kind::StoryView => Some((
            "",
            Box::new(|value: &Value| {
                let mut update = value.clone();
                if let Some(view) = update.get_mut("view").and_then(Value::as_object_mut) {
                    view.insert("objects".to_owned(), Value::Array(Vec::new()));
                }
                reads::<GameUpdate>(&update)
            }),
        )),
        Kind::Message => {
            let message: FixtureMessage = serde_json::from_value(value.clone()).ok()?;
            let (field, read): (&str, fn(&Value) -> bool) = match &message {
                FixtureMessage::Event { event, .. } => match event.as_str() {
                    ipc::GAME_UPDATE => ("payload", reads::<GameUpdate>),
                    ipc::TABLE_LOBBY => ("payload", reads::<LobbyUpdate>),
                    _ => return None,
                },
                FixtureMessage::Response { command, .. } => match command.as_str() {
                    ipc::LIST_AGENTS => ("value", reads::<Vec<AgentView>>),
                    ipc::CLICK => ("value", reads::<ClickReply>),
                    ipc::TABLE_ACT => ("value", reads::<TableActReply>),
                    ipc::TABLE_SAVED => ("value", reads::<Vec<SavedTable>>),
                    ipc::CARD_RECORDS => ("value", reads::<CardRecords>),
                    ipc::TABLE_HOST | ipc::TABLE_JOIN | ipc::TABLE_RESUME => {
                        ("value", reads::<TableConnectionError>)
                    }
                    _ => return None,
                },
            };
            let check = move |value: &Value| value.get(field).is_some_and(read);
            Some((
                if field == "value" {
                    "/value"
                } else {
                    "/payload"
                },
                Box::new(check),
            ))
        }
    }
}

fn reads<T: DeserializeOwned>(value: &Value) -> bool {
    T::deserialize(value).is_ok()
}

/// Whether the string at `pointer` sits in a `Msg` field: whether a message in its place still
/// reads.
fn holds_msg(value: &Value, pointer: &str, fits: &dyn Fn(&Value) -> bool) -> bool {
    let mut probe = value.clone();
    let Some(target) = probe.pointer_mut(pointer) else {
        return false;
    };
    let any = MessageId::ALL[0];
    *target = serde_json::to_value(Msg::Id(any, Vec::new())).expect("a message serializes");
    fits(&probe)
}

/// Every string in `value` that is not an object's key, with its JSON pointer.
fn strings(value: &Value) -> Vec<(String, String)> {
    fn walk(value: &Value, pointer: &mut String, out: &mut Vec<(String, String)>) {
        match value {
            Value::String(text) => out.push((pointer.clone(), text.clone())),
            Value::Array(items) => {
                for (index, item) in items.iter().enumerate() {
                    let length = pointer.len();
                    let _ = write!(pointer, "/{index}");
                    walk(item, pointer, out);
                    pointer.truncate(length);
                }
            }
            Value::Object(map) => {
                for (key, item) in map {
                    let length = pointer.len();
                    pointer.push('/');
                    pointer.push_str(&key.replace('~', "~0").replace('/', "~1"));
                    walk(item, pointer, out);
                    pointer.truncate(length);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(value, &mut String::new(), &mut out);
    out
}

/// What a message is, for the report: its event or command.
fn describe(value: &Value) -> String {
    value
        .get("event")
        .or_else(|| value.get("command"))
        .and_then(Value::as_str)
        .unwrap_or("message")
        .to_owned()
}

fn name(msg: &Msg) -> String {
    match msg {
        Msg::Id(id, _) => id.as_str().to_owned(),
        Msg::Literal(text) => format!("{text:?}"),
    }
}

/// The messages that may stand at `pointer`, in the order to prefer them: those whose id's
/// area fits the field first, then by `matcher::rank`. A loose message is kept only where its
/// area fits.
fn by_area(pointer: &str, found: Vec<Candidate>) -> Vec<Candidate> {
    let areas = areas(pointer);
    let area = |candidate: &Candidate| {
        let id = name(&candidate.msg);
        areas
            .iter()
            .position(|area| id.starts_with(area))
            .unwrap_or(areas.len())
    };
    let mut found: Vec<Candidate> = found
        .into_iter()
        .filter(|candidate| !candidate.loose || area(candidate) < areas.len())
        .collect();
    found.sort_by_key(|candidate| (area(candidate), matcher::rank(candidate)));
    found
}

/// The id prefixes that fit a field, best first, from the names in its pointer.
fn areas(pointer: &str) -> Vec<&'static str> {
    const AREAS: &[(&str, &[&str])] = &[
        ("/prompt", &["prompt-"]),
        ("/decision", &["prompt-"]),
        ("/log", &["table-log-", "log-"]),
        ("/table", &["table-"]),
        ("/reason", &["error-"]),
        ("/progress", &["hud-progress-"]),
    ];
    let mut out = Vec::new();
    for (part, prefixes) in AREAS {
        if pointer.contains(part) {
            out.extend_from_slice(prefixes);
        }
    }
    out
}

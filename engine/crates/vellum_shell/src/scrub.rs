//! Removes the player's home folder, user name and host name from text before it leaves the
//! machine.
//!
//! Every text that is attached to something sent, or sent itself, must pass through
//! [`Scrubber::scrub`] or [`Scrubber::scrub_json`] first:
//!
//! - journal records (`journal.jsonl`), which name replay, report and journal paths;
//! - panic messages, their `location` and their backtraces, which carry source and binary paths;
//! - a bug report's `report.md`, which prints the journal's path;
//! - the client's element tree and the interface dump (`ui.json`);
//! - the properties of every analytics event and crash event.
//!
//! The scrubber replaces, longest match first: a path under the data folder with the path
//! relative to it, the home folder with `~`, the user name with `USER` and the host name with
//! `HOST`. Paths are matched with either separator, with backslashes doubled as JSON escapes
//! them, and percent-encoded as in a `file://` URL. Paths, user names and host names are
//! matched without regard to ASCII case, because Windows and host names ignore it.
//!
//! The user name and host name are replaced only as whole words, never inside a phrase given to
//! [`Scrubber::keeping`] (card names and built-in deck names), and not at all when they are one
//! or two letters long, because such a name would damage ordinary words. The home folder
//! replacement still removes them from paths.

use std::fmt::Write as _;
use std::path::Path;

use serde_json::Value;

/// What to remove from text, and what to put in its place.
#[derive(Clone, Debug)]
pub struct Scrubber {
    /// Every text to replace and its replacement, longest needle first.
    rules: Vec<Rule>,
    /// Phrases inside which a name is never replaced.
    kept: Vec<String>,
}

#[derive(Clone, Debug)]
struct Rule {
    needle: String,
    replacement: String,
    /// Whether the needle must start at a word boundary. Paths may start anywhere, such as
    /// after `file://`; names must not start inside another word.
    starts_word: bool,
    /// Whether a name inside a kept phrase is left alone.
    yields_to_kept: bool,
}

/// The fewest letters a user or host name needs to be replaced on its own.
const SHORTEST_NAME: usize = 3;

impl Scrubber {
    /// The scrubber for this machine: the home folder from `HOME` or `USERPROFILE`, the user
    /// name from `USER` or `USERNAME` (else the home folder's last component), the host name
    /// from the operating system, and the data folder `data_dir`.
    pub fn for_machine(data_dir: &Path) -> Scrubber {
        let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        let home = var("HOME")
            .or_else(|| var("USERPROFILE"))
            .unwrap_or_default();
        let user = var("USER")
            .or_else(|| var("USERNAME"))
            .or_else(|| {
                Path::new(&home)
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
            })
            .unwrap_or_default();
        let host = host_name().unwrap_or_default();
        Scrubber::new(&home, &user, &host, &data_dir.to_string_lossy())
    }

    /// The scrubber for the home folder `home`, user name `user`, host name `host` and data
    /// folder `data_dir`. An empty value is not looked for.
    pub fn new(home: &str, user: &str, host: &str, data_dir: &str) -> Scrubber {
        let mut rules = Vec::new();
        if let Some(data) = folder(data_dir) {
            for form in path_forms(data) {
                for sep in ["/", "\\", "\\\\", "%2F", "%5C"] {
                    rules.push(Rule::path(format!("{form}{sep}"), ""));
                }
                rules.push(Rule::path(form, "<data>"));
            }
        }
        if let Some(home) = folder(home) {
            for form in path_forms(home) {
                rules.push(Rule::path(form, "~"));
            }
        }
        if user.chars().count() >= SHORTEST_NAME {
            rules.push(Rule::name(user, "USER"));
        }
        // The full host name, and its first label, which is how a machine is usually named in
        // text (`bobs-laptop` of `bobs-laptop.local`).
        let short = host.split('.').next().unwrap_or_default();
        for name in [host, short] {
            if name.chars().count() >= SHORTEST_NAME {
                rules.push(Rule::name(name, "HOST"));
            }
        }
        rules.sort_by_key(|rule| {
            (
                std::cmp::Reverse(rule.needle.len()),
                rule.needle.to_ascii_lowercase(),
            )
        });
        rules.dedup_by(|a, b| a.needle.eq_ignore_ascii_case(&b.needle));
        Scrubber {
            rules,
            kept: Vec::new(),
        }
    }

    /// This scrubber, never replacing a name inside any of `phrases`: the card names and the
    /// built-in deck names.
    #[must_use]
    pub fn keeping<S: Into<String>>(mut self, phrases: impl IntoIterator<Item = S>) -> Scrubber {
        self.kept.extend(
            phrases
                .into_iter()
                .map(Into::into)
                .filter(|p| !p.is_empty()),
        );
        self
    }

    /// `text` with the home folder, user name and host name replaced, and paths under the data
    /// folder made relative to it.
    pub fn scrub(&self, text: &str) -> String {
        if self.rules.is_empty() {
            return text.to_owned();
        }
        let kept = self.kept_spans(text);
        let bytes = text.as_bytes();
        let mut out = String::with_capacity(text.len());
        let mut rest = text.char_indices().peekable();
        while let Some((at, c)) = rest.next() {
            let found = self
                .rules
                .iter()
                .find(|rule| rule.matches(bytes, at, &kept));
            match found {
                Some(rule) => {
                    out.push_str(&rule.replacement);
                    let end = at + rule.needle.len();
                    while rest.next_if(|&(i, _)| i < end).is_some() {}
                }
                None => out.push(c),
            }
        }
        out
    }

    /// Scrubs every string in `value`, both object keys and values, in place.
    pub fn scrub_json(&self, value: &mut Value) {
        match value {
            Value::String(text) => *text = self.scrub(text),
            Value::Array(items) => items.iter_mut().for_each(|item| self.scrub_json(item)),
            Value::Object(map) => {
                let entries = std::mem::take(map);
                for (key, mut item) in entries {
                    self.scrub_json(&mut item);
                    map.insert(self.scrub(&key), item);
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) => {}
        }
    }

    /// The byte ranges of `text` that a kept phrase covers.
    fn kept_spans(&self, text: &str) -> Vec<(usize, usize)> {
        let mut spans = Vec::new();
        for phrase in &self.kept {
            spans.extend(
                text.match_indices(phrase.as_str())
                    .map(|(at, p)| (at, at + p.len())),
            );
        }
        spans
    }
}

impl Rule {
    fn path(needle: String, replacement: &str) -> Rule {
        Rule {
            needle,
            replacement: replacement.to_owned(),
            starts_word: false,
            yields_to_kept: false,
        }
    }

    fn name(needle: &str, replacement: &str) -> Rule {
        Rule {
            needle: needle.to_owned(),
            replacement: replacement.to_owned(),
            starts_word: true,
            yields_to_kept: true,
        }
    }

    /// Whether the rule's needle is at byte `at` of `text`, which is a char boundary.
    fn matches(&self, text: &[u8], at: usize, kept: &[(usize, usize)]) -> bool {
        let needle = self.needle.as_bytes();
        let end = at + needle.len();
        if end > text.len() || !text[at..end].eq_ignore_ascii_case(needle) {
            return false;
        }
        // A needle that ends in a separator already ends a path component; any other must not
        // run on into a longer word (`/home/bob` in `/home/bobby`), and a path must not run on
        // into a longer folder name (`/home/bob` in `/home/bob-old`).
        let ends_component = needle.last().is_some_and(|&b| b == b'/' || b == b'\\')
            || self.needle.ends_with("%2F")
            || self.needle.ends_with("%5C");
        let continues = |b: u8| word_byte(b) || (!self.starts_word && b == b'-');
        if !ends_component && text.get(end).is_some_and(|&b| continues(b)) {
            return false;
        }
        if self.starts_word && at > 0 && word_byte(text[at - 1]) {
            return false;
        }
        !(self.yields_to_kept && kept.iter().any(|&(from, to)| from < end && at < to))
    }
}

/// Whether `b` can be part of a word: a letter, digit or underscore, or any byte of a non-ASCII
/// character.
fn word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || !b.is_ascii()
}

/// `path` without trailing separators, if what is left names a folder below a root: a home
/// folder of `/` or `C:\` would otherwise replace every separator.
fn folder(path: &str) -> Option<&str> {
    let trimmed = path.trim_end_matches(['/', '\\']);
    let below_root = trimmed.trim_start_matches(['/', '\\']);
    let below_drive = match below_root.split_once(':') {
        Some((drive, rest)) if drive.len() == 1 => rest.trim_start_matches(['/', '\\']),
        _ => below_root,
    };
    (!below_drive.is_empty()).then_some(trimmed)
}

/// Every way `path` may be written: with either separator, with backslashes doubled as in
/// JSON, and percent-encoded with and without its separators encoded.
fn path_forms(path: &str) -> Vec<String> {
    let slashes = path.replace('\\', "/");
    let backslashes = path.replace('/', "\\");
    let mut forms = vec![
        path.to_owned(),
        backslashes.replace('\\', "\\\\"),
        encode(&slashes, false),
        encode(&slashes, true),
        encode(&backslashes, true),
    ];
    forms.push(slashes);
    forms.push(backslashes);
    forms.sort();
    forms.dedup();
    forms
}

/// `text` percent-encoded as in a URL, leaving unreserved characters, and `/` unless
/// `separators` is set.
fn encode(text: &str, separators: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) || (b == b'/' && !separators) {
            out.push(char::from(b));
        } else {
            write!(out, "%{b:02X}").expect("writing to a String cannot fail");
        }
    }
    out
}

/// The host name the operating system reports.
#[cfg(unix)]
#[expect(unsafe_code, reason = "reads the host name into a buffer")]
fn host_name() -> Option<String> {
    let mut buffer = [0u8; 256];
    // SAFETY: the pointer and length describe `buffer`, which outlives the call.
    let status = unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len()) };
    if status != 0 {
        return None;
    }
    let len = buffer.iter().position(|&b| b == 0).unwrap_or(buffer.len());
    Some(String::from_utf8_lossy(&buffer[..len]).into_owned()).filter(|h| !h.is_empty())
}

/// The host name the operating system reports.
#[cfg(windows)]
#[expect(
    unsafe_code,
    reason = "reads the computer's DNS host name into a buffer"
)]
fn host_name() -> Option<String> {
    use windows_sys::Win32::System::SystemInformation::{
        ComputerNameDnsHostname, GetComputerNameExW,
    };
    let mut buffer = [0u16; 256];
    let mut len = buffer.len() as u32;
    // SAFETY: the pointer and length describe `buffer`, which outlives the call, and `len` is
    // a valid in-out pointer.
    let ok =
        unsafe { GetComputerNameExW(ComputerNameDnsHostname, buffer.as_mut_ptr(), &raw mut len) };
    if ok == 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buffer[..len as usize])).filter(|h| !h.is_empty())
}

/// No host name on a platform that is neither Unix nor Windows.
#[cfg(not(any(unix, windows)))]
fn host_name() -> Option<String> {
    None
}

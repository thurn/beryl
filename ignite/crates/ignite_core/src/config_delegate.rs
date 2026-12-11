//! `[pool.cloud.delegates.<name>]`: commands a cloud session may have a fleet machine run for it,
//! because they read files that only fleet machines have (see
//! [`crate::protocol::delegation`]).
//!
//! ```toml
//! [pool.cloud.delegates.video]
//! # Only a machine that offers this capability runs the command.
//! capability = "recordings"
//! # The program and its first arguments, run in the machine's main checkout.
//! program = ["just", "video"]
//! # The folder the command's files live in: the variable that names it, else this folder in
//! # the home directory. Files of the command's output that are inside it are sent back, and
//! # saved at the same place under the same folder in the container.
//! root_variable = "RECORDINGS"
//! root_default = "recordings"
//! # The kinds of file sent back.
//! extensions = ["jpg", "png", "txt"]
//! # Each verb a session may give as the first argument, with the options it may take.
//! [pool.cloud.delegates.video.verbs]
//! find = []
//! film = ["--span", "--fps"]
//! ```
//!
//! A delegate may also have a `first_words` table, from a verb to the words its first argument
//! must start with, compared without case. The `efficiency` delegate uses it so that `sql` takes
//! only a query that starts with `select` or `with`.
//!
//! The fleet machine checks a request against this table before it runs anything
//! ([`Delegate::check`]), because a cloud session's arguments come from a model that may have
//! read hostile text. The command is run without a shell, so an argument is never parsed as
//! shell syntax, and an argument that looks like a path outside the checkout is refused.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The most arguments one request may give, counting the verb.
pub const MAX_DELEGATE_ARGS: usize = 24;

/// The longest one argument may be, in bytes.
pub const MAX_DELEGATE_ARG_BYTES: usize = 256;

/// One command a cloud session may have a fleet machine run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delegate {
    /// The capability a machine must offer to run it.
    pub capability: String,
    /// The program and the arguments that come before the session's.
    pub program: Vec<String>,
    /// The environment variable that names the folder the command's files live in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_variable: Option<String>,
    /// The folder in the home directory used when `root_variable` is unset.
    pub root_default: String,
    /// The extensions, without the dot, of the files sent back.
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Each verb the session may give as its first argument, with the options it may take.
    pub verbs: BTreeMap<String, Vec<String>>,
    /// For some verbs, the words the first argument after the verb must start with.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub first_words: BTreeMap<String, Vec<String>>,
}

impl Delegate {
    /// Why `args` may not be run, or `Ok` when they may: the first is one of `verbs`, each
    /// argument that starts with `-` is an option that verb takes (alone or as `--opt=value`),
    /// and no argument looks like a path outside the checkout or holds a control character.
    pub fn check(&self, args: &[String]) -> Result<(), String> {
        let Some(verb) = args.first() else {
            return Err(format!("give a verb first, one of: {}", self.verb_list()));
        };
        let Some(options) = self.verbs.get(verb) else {
            return Err(format!(
                "`{verb}` is not a verb a cloud session may run; use one of: {}",
                self.verb_list()
            ));
        };
        if args.len() > MAX_DELEGATE_ARGS {
            return Err(format!("give at most {MAX_DELEGATE_ARGS} arguments"));
        }
        for arg in &args[1..] {
            check_arg(arg)?;
            if arg.starts_with('-') && !is_number(arg) {
                let name = arg.split_once('=').map_or(arg.as_str(), |(name, _)| name);
                if !options.iter().any(|option| option == name) {
                    return Err(format!(
                        "`{name}` is not an option of `{verb}` a cloud session may give; \
                         it may give: {}",
                        if options.is_empty() {
                            "none".to_owned()
                        } else {
                            options.join(" ")
                        }
                    ));
                }
            }
        }
        if let Some(words) = self.first_words.get(verb) {
            let first = args.get(1).map_or("", |arg| arg.trim_start());
            if !words.iter().any(|word| starts_with_word(first, word)) {
                return Err(format!(
                    "`{verb}` takes an argument that starts with one of: {}",
                    words.join(" ")
                ));
            }
        }
        Ok(())
    }

    fn verb_list(&self) -> String {
        self.verbs.keys().cloned().collect::<Vec<_>>().join(" ")
    }

    /// The folder the command's files live in, from `lookup` (an environment) and `home`.
    pub fn root(&self, lookup: impl Fn(&str) -> Option<String>, home: &Path) -> PathBuf {
        self.root_variable
            .as_deref()
            .and_then(lookup)
            .filter(|value| !value.is_empty())
            .map_or_else(|| home.join(&self.root_default), PathBuf::from)
    }

    /// Whether a file named `name` is of a kind sent back.
    pub fn sends(&self, name: &str) -> bool {
        Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                self.extensions
                    .iter()
                    .any(|allowed| allowed.eq_ignore_ascii_case(ext))
            })
    }
}

/// Why one argument may not be given: it is too long, holds a control character, or looks like
/// a path that leaves the checkout (absolute, from the home directory, a parent folder, or with
/// a backslash, which Windows reads as a separator).
fn check_arg(arg: &str) -> Result<(), String> {
    if arg.len() > MAX_DELEGATE_ARG_BYTES {
        return Err(format!(
            "an argument may be at most {MAX_DELEGATE_ARG_BYTES} bytes"
        ));
    }
    if arg.chars().any(char::is_control) {
        return Err("an argument may not hold a control character".to_owned());
    }
    let value = arg.split_once('=').map_or(arg, |(_, value)| value);
    let leaves = value.starts_with('/')
        || value.starts_with('~')
        || value.contains('\\')
        || value.split('/').any(|part| part == "..")
        || is_drive(value);
    if leaves {
        return Err(format!(
            "`{arg}` looks like a path outside the checkout, which a cloud session may not name"
        ));
    }
    Ok(())
}

/// Whether `text` starts with `word`, compared without case, followed by its end or by a
/// character that cannot continue a word (a space or a bracket, not a letter, digit or `_`).
fn starts_with_word(text: &str, word: &str) -> bool {
    text.get(..word.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(word))
        && text[word.len()..]
            .chars()
            .next()
            .is_none_or(|next| !next.is_alphanumeric() && next != '_')
}

/// Whether `value` starts with a Windows drive letter and a colon, as `C:x` does. A clock time
/// such as `8:30` or `1:02:03.5`, which `film` and `measure` take, starts with a digit and is not.
fn is_drive(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.first().is_some_and(u8::is_ascii_alphabetic) && bytes.get(1) == Some(&b':')
}

/// Whether `arg` is a number such as `-3` or `-0.5`, which is a value and not an option.
fn is_number(arg: &str) -> bool {
    arg.len() > 1 && arg[1..].parse::<f64>().is_ok()
}

/// Checks `[pool.cloud.delegates]` against the declared capabilities.
pub(super) fn validate(
    delegates: &BTreeMap<String, Delegate>,
    declares: impl Fn(&str) -> bool,
) -> Result<(), (String, String)> {
    let fail = |key: String, message: &str| Err((key, message.to_owned()));
    for (name, delegate) in delegates {
        let key = |field: &str| format!("pool.cloud.delegates.{name}.{field}");
        if !is_name(name) {
            return fail(
                format!("pool.cloud.delegates.{name}"),
                "delegate names use lowercase ASCII letters, digits and hyphens",
            );
        }
        if !declares(&delegate.capability) {
            return fail(key("capability"), "names an undeclared capability");
        }
        if delegate
            .program
            .first()
            .is_none_or(|program| program.trim().is_empty())
        {
            return fail(key("program"), "must name a program");
        }
        if delegate.root_default.trim().is_empty() {
            return fail(key("root_default"), "must not be empty");
        }
        if delegate.verbs.is_empty() {
            return fail(key("verbs"), "must name at least one verb");
        }
        if let Some(verb) = delegate.verbs.keys().find(|verb| !is_verb(verb)) {
            return fail(
                key("verbs"),
                &format!("`{verb}` must be a word that does not start with `-`"),
            );
        }
        for (verb, words) in &delegate.first_words {
            if !delegate.verbs.contains_key(verb) {
                return fail(key("first_words"), &format!("`{verb}` is not in `verbs`"));
            }
            if words.is_empty() || words.iter().any(|word| !is_verb(word)) {
                return fail(
                    key("first_words"),
                    &format!("`{verb}` must list words that do not start with `-`"),
                );
            }
        }
    }
    Ok(())
}

/// Whether `name` is a delegate's name: lowercase ASCII letters, digits and hyphens.
pub fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn is_verb(verb: &str) -> bool {
    !verb.is_empty() && !verb.starts_with('-') && check_arg(verb).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video() -> Delegate {
        Delegate {
            capability: "recordings".to_owned(),
            program: vec!["just".to_owned(), "video".to_owned()],
            root_variable: Some("RECORDINGS".to_owned()),
            root_default: "recordings".to_owned(),
            extensions: vec!["jpg".to_owned(), "txt".to_owned()],
            verbs: BTreeMap::from([
                ("find".to_owned(), Vec::new()),
                (
                    "film".to_owned(),
                    vec!["--span".to_owned(), "--crop".to_owned()],
                ),
            ]),
            first_words: BTreeMap::new(),
        }
    }

    fn args(text: &[&str]) -> Vec<String> {
        text.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_listed_verb_with_its_own_options_may_run() {
        let delegate = video();
        assert_eq!(
            delegate.check(&args(&["find", "abc", "choose attackers"])),
            Ok(())
        );
        assert_eq!(
            delegate.check(&args(&[
                "film",
                "abc",
                "33:28",
                "--span",
                "12",
                "--crop=1,2,3,4"
            ])),
            Ok(())
        );
        assert_eq!(
            delegate.check(&args(&["find", "abc", "Fire // Ice", "-3"])),
            Ok(()),
            "a split card's name and a negative number are values"
        );
    }

    #[test]
    fn verbs_options_and_paths_outside_the_allowlist_are_refused() {
        let delegate = video();
        for refused in [
            &[][..],
            &["index", "abc"],
            &["film", "abc", "--force"],
            &["find", "abc", "--span", "1"],
            &["find", "/etc/passwd", "x"],
            &["find", "~/.ssh", "x"],
            &["find", "../secrets", "x"],
            &["find", "a/../../b", "x"],
            &["find", "C:x", "y"],
            &["find", "a\\b", "y"],
            &["film", "abc", "--crop=/etc"],
            &["find", "abc", "line\nbreak"],
        ] {
            assert!(delegate.check(&args(refused)).is_err(), "{refused:?}");
        }
        let long = "x".repeat(MAX_DELEGATE_ARG_BYTES + 1);
        assert!(delegate.check(&args(&["find", &long])).is_err());
        let many = vec!["find"; MAX_DELEGATE_ARGS + 1];
        assert!(delegate.check(&args(&many)).is_err());
    }

    #[test]
    fn clock_times_under_ten_minutes_are_values_not_drives() {
        let delegate = video();
        for time in ["8:30", "1:02:03.5", "0:07.25"] {
            assert_eq!(
                delegate.check(&args(&["film", "abc", time])),
                Ok(()),
                "{time}"
            );
        }
        assert!(delegate.check(&args(&["find", "C:x", "y"])).is_err());
    }

    /// Every `vl video` verb and option the `arena-video` skill uses, run against the delegate
    /// that `ignite.toml` really declares, so a verb or option dropped from its allowlist (or a
    /// value its arguments' checks refuse) fails here and not in a cloud session.
    #[test]
    fn the_declared_video_delegate_allows_every_verb_the_arena_skill_uses() {
        let text = crate::test_files::read_to_string("ignite.toml").unwrap();
        let config = crate::config::Config::parse("ignite.toml", &text).unwrap();
        let delegate = config
            .pool
            .cloud
            .unwrap()
            .delegates
            .remove("video")
            .unwrap();
        for command in [
            &["list"][..],
            &["find", "SswBO8aOOgc", "search your library"],
            &["fetch", "SswBO8aOOgc/timeline.txt"],
            &["fetch", "SswBO8aOOgc/events.jsonl"],
            &["fetch", "SswBO8aOOgc/shots/0123.jpg"],
            &["film", "SswBO8aOOgc", "3:28", "--span", "12", "--fps", "2"],
            &[
                "film",
                "SswBO8aOOgc",
                "33:28",
                "--cols",
                "5",
                "--width",
                "640",
            ],
            &[
                "film",
                "SswBO8aOOgc",
                "33:32.3",
                "--crop",
                "1250,200,670,880",
            ],
            &["card", "Teferi, Time Raveler", "--sheet"],
            &["card", "Fire // Ice"],
            &["cards"],
            &["cards", "--top", "40"],
            &[
                "measure",
                "SswBO8aOOgc",
                "20:29.15",
                "--span",
                "1",
                "--crop",
                "1250,200,670,880",
            ],
            &[
                "measure",
                "SswBO8aOOgc",
                "8:09",
                "--since",
                "8:09.5",
                "--cards",
                "2",
                "--json",
            ],
            &[
                "measure",
                "frames",
                "--glob",
                "*-yours.jpg",
                "--threshold",
                "12",
                "--width",
                "640",
            ],
        ] {
            assert_eq!(delegate.check(&args(command)), Ok(()), "{command:?}");
        }
        // The files a verb prints come back when they are of a kind the delegate sends.
        for name in [
            "a/timeline.txt",
            "a/events.jsonl",
            "a/shots/1.jpg",
            "a/film/x.png",
            "a/m.json",
        ] {
            assert!(delegate.sends(name), "{name}");
        }
        assert!(delegate.check(&args(&["index", "abc"])).is_err());
    }

    /// The verbs a CPU ticket runs through the `efficiency` delegate that `ignite.toml` declares
    /// may run, and its `sql` takes only a query that starts with `select` or `with`. The
    /// efficiency tool refuses anything else again, and opens its store read-only.
    #[test]
    fn the_declared_efficiency_delegate_allows_reads_and_refuses_writes() {
        let text = crate::test_files::read_to_string("ignite.toml").unwrap();
        let config = crate::config::Config::parse("ignite.toml", &text).unwrap();
        let delegate = config
            .pool
            .cloud
            .unwrap()
            .delegates
            .remove("efficiency")
            .unwrap();
        assert_eq!(delegate.capability, "fleet");
        for command in [
            &["sql", "select count(*) from ignite_records"][..],
            &["sql", "SELECT 1"],
            &["sql", "with t as (select 1) select * from t", "--json"],
            &["cpu"],
            &["cpu", "--since", "24h", "--json", "--no-ingest"],
            &["cpu", "--since=7d", "--host", "cygnus"],
            &["ticket", "TXJKJ"],
            &["bead", "TXJKJ", "--json"],
            &["session", "abc", "--ticket", "TXJKJ"],
        ] {
            assert_eq!(delegate.check(&args(command)), Ok(()), "{command:?}");
        }
        for refused in [
            &["sql", "delete from ignite_records"][..],
            &["sql", "drop table ignite_records"],
            &["sql", "attach database 'x' as y"],
            &["sql", "selected"],
            &["sql"],
            &["ingest"],
            &["export"],
            &["import", "x"],
            &["spend"],
            &["cpu", "--out", "x"],
        ] {
            assert!(delegate.check(&args(refused)).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn the_root_comes_from_its_variable_or_the_home_directory() {
        let delegate = video();
        let home = Path::new("/home/user");
        assert_eq!(
            delegate.root(|_| None, home),
            PathBuf::from("/home/user/recordings")
        );
        assert_eq!(
            delegate.root(
                |name| (name == "RECORDINGS").then(|| "/data/r".to_owned()),
                home
            ),
            PathBuf::from("/data/r")
        );
        assert!(delegate.sends("a/b.JPG"));
        assert!(!delegate.sends("a/b.mp4"));
    }
}

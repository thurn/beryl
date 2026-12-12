//! Resolves the file paths named by tickets for dispatch and admission.

use std::collections::BTreeSet;

use rusqlite::Connection;

use ignite_core::admission;
use ignite_core::ids::TicketId;
use ignite_store::Result;

use super::landed_files;

/// The paths a ticket names, in order and without repeats:
///
/// - backquoted paths with a `/` and a file extension, including a group such as
///   `src/{first.rs, nested/second.rs}`.
/// - on a line that starts with `Files:` (after any list marker or emphasis), each word that
///   contains a `/` and ends in such a file name, backquoted or not, such as
///   `Files: game_scene/src/a.rs, tools/b.py (the parser)`. Tickets imported from the old
///   service list their files this way.
///
/// A path may be short, relative to a directory below the repository's root;
/// [`resolve_named_file`] finds the file it means.
pub fn named_files(text: &str) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    let mut add = |word: &str| {
        if is_named_path(word) && !files.iter().any(|f| f == word) {
            files.push(word.to_owned());
        }
    };
    for word in text.split('`').skip(1).step_by(2) {
        if let Some((prefix, group)) = word.split_once('{')
            && let Some((choices, suffix)) = group.split_once('}')
        {
            for choice in choices
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
            {
                add(&format!("{prefix}{choice}{suffix}"));
            }
        } else {
            add(word);
        }
    }
    for rest in field_lines(text, "Files:") {
        for word in rest
            .split('`')
            .step_by(2)
            .flat_map(|part| part.split(|c: char| c.is_whitespace() || c == ',' || c == ';'))
        {
            let word = word.trim_start_matches(|c: char| "`'\"([*_".contains(c));
            add(word.trim_end_matches(|c: char| "`'\")]*_.:".contains(c)));
        }
    }
    files
}

fn field_lines<'a>(text: &'a str, label: &'a str) -> impl Iterator<Item = &'a str> {
    text.lines().filter_map(move |line| {
        let line = line.trim_start_matches(|c: char| c.is_whitespace() || "-*+>_".contains(c));
        let (head, rest) = line.split_at_checked(label.len())?;
        head.eq_ignore_ascii_case(label)
            .then(|| rest.trim_start_matches(['*', '_']))
    })
}

/// The bare crate names a ticket explicitly declares as implementation scope.
pub fn edit_crates(text: &str) -> BTreeSet<&str> {
    field_lines(text, "Edit crates:")
        .flat_map(|line| line.split(|c: char| c.is_whitespace() || c == ','))
        .map(|name| name.trim_matches('`'))
        .filter(|name| {
            !name.is_empty()
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        })
        .collect()
}

/// The directories that could hold a crate of this name. A manifest identifies a crate outside
/// the usual workspace layout. Under `crates/<name>/`, any file is evidence, since the hub's
/// landing history may include a source file from the crate and have no record of its manifest.
pub fn crate_directories<'a>(name: &str, known: &'a [String]) -> BTreeSet<&'a str> {
    let component = format!("/{name}/");
    let mut dirs = BTreeSet::new();
    for file in known {
        if let Some((dir, "Cargo.toml")) = file.rsplit_once('/')
            && dir.rsplit('/').next() == Some(name)
        {
            dirs.insert(dir);
        }
        for (offset, _) in file.match_indices(&component) {
            let parent = &file[..offset];
            if parent == "crates" || parent.ends_with("/crates") {
                dirs.insert(&file[..offset + component.len() - 1]);
            }
        }
    }
    dirs
}

/// The paths a ticket names ([`named_files`]), followed by each repository-relative path that
/// its ordinary prose names without backquotes, such as client/crates/a/src/main.rs written
/// in plain text.
///
/// A prose word counts only when its first directory is also the first directory of a file in
/// `known` (paths relative to the repository's root, such as the files past landings changed).
/// That is the evidence that the word names a repository file: a short path such as
/// `a/src/main.rs`, a URL or a phrase such as "and/or" adds nothing. Seen on 2026-12-08: a brief
/// named `client/crates/app/src/main.rs` in prose, the reader ignored it, so the cloud
/// took the ticket despite `[pool.cloud] refuse_paths = ["client/**"]` and handed it back after
/// 36 minutes because Linux could not run the macOS app's checks.
pub fn named_files_in_repository(text: &str, known: &[String]) -> Vec<String> {
    let mut files = named_files(text);
    let rooted = |word: &str| {
        word.split_once('/').is_some_and(|(root, _)| {
            !root.is_empty()
                && known.iter().any(|file| {
                    file.split_once('/')
                        .is_some_and(|(known_root, _)| known_root == root)
                })
        })
    };
    for word in text.split(|c: char| c.is_whitespace() || "`,;".contains(c)) {
        let word = word.trim_start_matches(|c: char| "'\"([*_<".contains(c));
        let word = word.trim_end_matches(|c: char| "'\")]*_.:!?>".contains(c));
        let word = word.trim_start_matches("./");
        if is_named_path(word)
            && !word.contains("..")
            && word
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "/._-".contains(c))
            && rooted(word)
            && !files.iter().any(|file| file == word)
        {
            files.push(word.to_owned());
        }
    }
    files
}

/// Adds known files of crates declared for edits to the ordinary named paths. A bare name
/// shared by two workspaces needs a file path to establish which workspace the ticket changes.
pub(super) fn named_implementation_files(text: &str, known: &[String]) -> Vec<String> {
    let mut files = named_files_in_repository(text, known);
    let dirs: Vec<String> = edit_crates(text)
        .into_iter()
        .filter_map(|name| {
            let dirs = crate_directories(name, known);
            dirs.first()
                .filter(|_| dirs.len() == 1)
                .map(|dir| format!("{dir}/"))
        })
        .collect();
    if !dirs.is_empty() {
        let named: BTreeSet<&str> = files.iter().map(String::as_str).collect();
        let crate_files: Vec<String> = known
            .iter()
            .filter(|file| {
                !named.contains(file.as_str()) && dirs.iter().any(|dir| file.starts_with(dir))
            })
            .cloned()
            .collect();
        files.extend(crate_files);
    }
    files
}

/// Adds to `files` the test file that each of `checks` identifies, such as
/// `tools/tests/test_x.py` for `pytest:tools/tests/test_x.py::test_y`: the part after the
/// family and before any `::` when it names a file. Check names whose cases are not paths, such
/// as `rust:rules::tests::x` or `client-autoplay:1/legacy-lands/0`, add nothing.
///
/// A regression ticket bundles every check that failed in its run, but its text names only the
/// first one, so without this the cloud saw no path for the others.
pub(super) fn add_check_files<'a>(files: &mut Vec<String>, checks: impl Iterator<Item = &'a str>) {
    for check in checks {
        let Some((_, case)) = check.split_once(':') else {
            continue;
        };
        let path = case.split_once("::").map_or(case, |(path, _)| path);
        if is_named_path(path) && !files.iter().any(|file| file == path) {
            files.push(path.to_owned());
        }
    }
}

/// Whether a word names a file: it contains a `/`, no space and no URL scheme, and its last
/// part has an extension and is not a dotfile.
fn is_named_path(word: &str) -> bool {
    let name = word.rsplit('/').next().unwrap_or("");
    word.contains('/')
        && !word.contains(char::is_whitespace)
        && !word.contains("://")
        && !word.contains(['{', '}'])
        && name.contains('.')
        && !name.starts_with('.')
        && !name.ends_with('.')
}

/// The tracked file a named path means: the path itself when `tracked` (paths relative to the
/// repository's root) holds it, or else the one tracked file that ends in `/<path>`, such as
/// `rust/client/crates/game_scene/src/a.rs` for `game_scene/src/a.rs`. `None` when no
/// tracked file matches or several do.
pub fn resolve_named_file(path: &str, tracked: &[String]) -> Option<String> {
    let path = path.trim_start_matches("./");
    if tracked.iter().any(|t| t == path) {
        return Some(path.to_owned());
    }
    let suffix = format!("/{path}");
    let mut matching = tracked.iter().filter(|t| t.ends_with(&suffix));
    let first = matching.next()?;
    matching.next().is_none().then(|| first.clone())
}

/// The text of a ticket that dispatch reads for the files and commands it names: its body and
/// its acceptance.
pub(super) fn ticket_text(ticket: &ignite_core::protocol::tickets::Ticket) -> String {
    format!("{}\n{}", ticket.body, ticket.acceptance)
}

/// Resolve short paths against the files named by past landings, keeping new files as written.
pub(super) fn resolved_files(files: &[String], known: &[String]) -> Vec<String> {
    files
        .iter()
        .map(|file| {
            resolve_named_file(file, known)
                .unwrap_or_else(|| file.trim_start_matches("./").to_owned())
        })
        .collect()
}

/// The areas of the resolved paths a ticket names.
pub(super) fn areas(files: &[String]) -> Vec<String> {
    let mut areas: Vec<String> = files
        .iter()
        .map(|file| admission::area_of(file, &[]))
        .collect();
    areas.sort();
    areas.dedup();
    areas
}

#[cfg(test)]
#[path = "dispatch_named_file_tests.rs"]
mod named_file_tests;

/// The capabilities the ticket `id` needs, each with its source, worked out as dispatch does:
/// from its labels, its ancestors' labels, and the files and commands its body or acceptance
/// names.
pub fn ticket_needs(conn: &Connection, id: &TicketId) -> Result<Vec<ignite_core::needs::Need>> {
    let routing = super::super::families::routing::Routing::load(conn)?;
    if routing.capabilities.names.is_empty() {
        return Ok(Vec::new());
    }
    let text: Option<String> = rusqlite::OptionalExtension::optional(conn.query_row(
        "SELECT body || char(10) || acceptance FROM tickets WHERE id = ?1",
        [id.as_str()],
        |row| row.get(0),
    ))?;
    let text = text.unwrap_or_default();
    let landed = landed_files(conn)?;
    let files = named_implementation_files(&text, &landed);
    let resolved = resolved_files(&files, &landed);
    routing.needs(conn, id, &resolved, &text)
}

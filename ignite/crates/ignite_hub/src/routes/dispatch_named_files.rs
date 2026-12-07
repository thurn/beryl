//! Resolves the file paths named by tickets for dispatch and admission.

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
    for line in text.lines() {
        let line = line.trim_start_matches(|c: char| c.is_whitespace() || "-*+>_".contains(c));
        let Some(rest) = line
            .get(..6)
            .filter(|head| head.eq_ignore_ascii_case("files:"))
            .map(|_| &line[6..])
        else {
            continue;
        };
        let rest = rest.trim_start_matches(['*', '_']);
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

/// Adds to `files` the test file that each of `checks` identifies, such as
/// `tools/tests/test_x.py` for `pytest:tools/tests/test_x.py::test_y`: the part after the
/// family and before any `::` when it names a file. Check names whose cases are not paths, such
/// as `rust:rules::tests::x` or `client-autoplay:1/wu-control/0`, add nothing.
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
/// from its labels, its ancestors' labels and the files its body or acceptance names.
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
    let files = named_files(&text.unwrap_or_default());
    let resolved = resolved_files(&files, &landed_files(conn)?);
    routing.needs(conn, id, &resolved)
}

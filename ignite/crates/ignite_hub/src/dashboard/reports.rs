//! The `reports` page: players' bug reports. The inbox lists the reports nobody has triaged yet
//! (`pending_approval` tickets labelled `bug-report`), newest first, each with what the player
//! wrote, the screenshot and the full window, the build, the platform, when it was written and
//! whether the owner or a member of the public sent it. Below it are the reports already
//! triaged, with their status and landing.
//!
//! The page only shows evidence: it has no controls. The owner triages and opens reports with
//! the `bugfix` skill, which keeps each report's `B` ID.
// Pages are built from many small fragments; building them with `format!` reads better than
// the allocation-free forms these lints suggest.
#![allow(clippy::format_collect, clippy::format_push_string)]

use rusqlite::Connection;
use serde_json::Value;

use ignite_core::protocol::attachments::Attachment;
use ignite_core::protocol::tickets::Status;
use ignite_core::time::Timestamp;
use ignite_store::hub::attachments;

use super::attention::{age, frame};
use super::common::status_dot;
use super::components::{self as c, PageOptions, Tone, esc};
use super::data::ReadError;
use super::markdown::render_with_images;
use super::references::{display_id, ticket_url};

/// The page's address under the dashboard's root.
pub const PATH: &str = "reports";

/// The label on every ticket filed from a bug report.
const LABEL: &str = "bug-report";

/// The label on a report that a member of the public sent, whose words are untrusted.
const PUBLIC_LABEL: &str = "bug-report:public";

/// The metadata key under which the filer records the report's facts (`written`, `commit` and
/// `platform`), each already checked and formatted by the filer.
const FACTS_KEY: &str = "bug_report";

/// The heading in a filed report's body above the player's words.
const WORDS_HEADING: &str = "## What the player said";

/// The images a report carries, in the order the page shows them.
const IMAGES: [(&str, &str); 2] = [("screenshot.png", "Screenshot"), ("window.png", "Window")];

/// How many triaged reports the page lists.
const TRIAGED_SHOWN: i64 = 50;

/// One report in the inbox.
struct Report {
    id: String,
    title: String,
    body: String,
    labels: Vec<String>,
    metadata: serde_json::Map<String, Value>,
    created_at: String,
}

/// One fact of a report: from the filer's metadata, else from the body's list line that starts
/// with one of `prefixes` (reports filed before the metadata existed), else "unknown".
fn fact(report: &Report, key: &str, prefixes: &[&str]) -> String {
    if let Some(value) = report
        .metadata
        .get(FACTS_KEY)
        .and_then(|facts| facts.get(key))
        .and_then(Value::as_str)
    {
        return value.to_owned();
    }
    report
        .body
        .lines()
        .find_map(|line| prefixes.iter().find_map(|prefix| line.strip_prefix(prefix)))
        .map_or_else(|| "unknown".to_owned(), |value| value.trim().to_owned())
}

/// What the player wrote: the body under [`WORDS_HEADING`], or the whole body when it has
/// none, without the image lines, which the page shows on their own.
fn words(body: &str) -> String {
    let text = body
        .split_once(WORDS_HEADING)
        .map_or(body, |(_, words)| words);
    text.lines()
        .filter(|line| !line.trim_start().starts_with("!["))
        .collect::<Vec<_>>()
        .join("\n")
}

/// One inbox report as the page shows it.
fn report_html(root: &str, report: &Report, files: &[Attachment], private: bool) -> String {
    let public = report.labels.iter().any(|label| label == PUBLIC_LABEL);
    let origin = if public {
        c::chip(
            "Public",
            Tone::Orange,
            Some("Sent by a member of the public"),
        )
    } else {
        c::chip("Owner", Tone::Blue, Some("Sent by the owner"))
    };
    let heading = c::link(
        &ticket_url(root, &report.id),
        &esc(&format!("{} {}", display_id(&report.id), report.title)),
        None,
        "",
    );
    let facts = c::meta(&[
        (
            "Written".to_owned(),
            esc(&fact(report, "written", &["- Written: "])),
        ),
        (
            "Build".to_owned(),
            c::mono(&fact(
                report,
                "commit",
                &["- Build commit: ", "- Built from: "],
            )),
        ),
        (
            "Platform".to_owned(),
            esc(&fact(report, "platform", &["- Platform: "])),
        ),
        ("Filed".to_owned(), c::time(Some(&report.created_at), "")),
    ]);
    let identity = |text: &str| text.to_owned();
    let image = |alt: &str, name: &str| super::attachments::embedded(files, name, alt, private);
    let said = render_with_images(&words(&report.body), &identity, &identity, &image);
    let pictures: String = IMAGES
        .iter()
        .filter(|(name, _)| files.iter().any(|file| file.name == *name))
        .map(|(name, caption)| {
            format!(
                "<figure>{}<figcaption class=\"c-muted\">{caption}</figcaption></figure>",
                super::attachments::embedded(files, name, caption, private)
            )
        })
        .collect();
    let pictures = if pictures.is_empty() {
        c::muted("No screenshot was attached.")
    } else {
        format!("<div class=\"c-attachments\">{pictures}</div>")
    };
    format!(
        "<div class=\"c-subsection\"><h4 class=\"c-subsection-title\">{heading} {origin}</h4>\
         {facts}{}{pictures}</div>",
        c::prose(&said)
    )
}

/// The reports in the inbox, newest first.
fn inbox(conn: &Connection) -> Result<Vec<Report>, ReadError> {
    let mut statement = conn.prepare(
        "SELECT id, title, body, labels, metadata, created_at FROM tickets
         WHERE status = 'pending_approval'
           AND EXISTS (SELECT 1 FROM json_each(labels) WHERE value = ?1)
         ORDER BY created_at DESC, id",
    )?;
    let rows = statement.query_map([LABEL], |row| {
        let labels: String = row.get(3)?;
        let metadata: Option<String> = row.get(4)?;
        Ok(Report {
            id: row.get(0)?,
            title: row.get(1)?,
            body: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
            labels: serde_json::from_str(&labels).unwrap_or_default(),
            metadata: metadata
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default(),
            created_at: row.get(5)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// The rows of the reports already triaged, newest first: status, ticket and landing.
fn triaged(conn: &Connection, root: &str, now: Timestamp) -> Result<Vec<String>, ReadError> {
    let mut statement = conn.prepare(
        "SELECT id, title, status, landed_at, landed FROM tickets
         WHERE status != 'pending_approval'
           AND EXISTS (SELECT 1 FROM json_each(labels) WHERE value = ?1)
         ORDER BY created_at DESC, id LIMIT ?2",
    )?;
    let rows = statement.query_map(rusqlite::params![LABEL, TRIAGED_SHOWN], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<String>>(4)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, title, status, landed_at, landed) = row?;
        let status: Status = serde_json::from_value(Value::String(status)).unwrap_or(Status::Open);
        let commit = landed
            .as_deref()
            .and_then(|text| serde_json::from_str::<Value>(text).ok())
            .and_then(|value| {
                value["commits"][0]
                    .as_str()
                    .map(|sha| sha.chars().take(9).collect::<String>())
            });
        let landing = match (commit, landed_at.as_deref()) {
            (Some(commit), at) => {
                format!("landed {} · {} ago", c::mono(&commit), esc(&age(now, at)))
            }
            (None, Some(at)) => format!("landed {} ago", esc(&age(now, Some(at)))),
            (None, None) => c::muted("not landed"),
        };
        let label = c::link(
            &ticket_url(root, &id),
            &esc(&format!("{} {title}", display_id(&id))),
            None,
            "",
        );
        out.push(c::row(
            &(status_dot(status, true) + " " + &label),
            &landing,
            None,
        ));
    }
    Ok(out)
}

/// The `reports` page. Images show only on the `private` listener, as on a ticket's page.
pub(crate) fn options(
    conn: &Connection,
    root: &str,
    seq: &str,
    private: bool,
    now: Timestamp,
) -> Result<PageOptions, ReadError> {
    let waiting = inbox(conn)?;
    let mut shown = Vec::with_capacity(waiting.len());
    for report in &waiting {
        let files = attachments::list(conn, &report.id)?;
        shown.push(report_html(root, report, &files, private));
    }
    let inbox_body = if shown.is_empty() {
        c::empty("No reports are waiting for triage.")
    } else {
        shown.concat()
    };
    let done = triaged(conn, root, now)?;
    let done_body = if done.is_empty() {
        c::empty("No report has been triaged yet.")
    } else {
        c::rows(done)
    };
    let body = c::section("Inbox", &inbox_body, Some(waiting.len()), None, 3)
        + &c::section("Triaged", &done_body, None, None, 3);
    Ok(frame(
        root,
        seq,
        PATH,
        "Bug reports from the app. The owner triages the inbox with /bugfix.",
        &body,
    ))
}

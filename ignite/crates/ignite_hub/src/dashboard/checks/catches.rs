//! The list behind a "Bugs caught" count on the Checks pages: clicking the count opens a
//! scrollable popover with each landing that fixed one of those bugs, the commit that fixed it
//! and the commit that broke the checks, linked to GitHub.
//!
//! The count is one bug per check, so one landing that broke forty phone layouts counts forty.
//! The list groups those rows by the fixing landing, so a reader sees how many distinct fixes
//! the count stands for and can open each one. The popover is the HTML `popover` attribute:
//! the browser opens it from its button and closes it on Escape or a click outside, with no
//! script.

use std::collections::HashMap;

use rusqlite::{Connection, params};

use crate::dashboard::components::{self as c, esc};
use crate::dashboard::data::ReadError;
use crate::dashboard::references::{dashboard_root, ticket_url};

/// What a count is a count of: a family's checks, on the Checks page, or one check, on a
/// family's page.
#[derive(Clone, Copy)]
pub enum Key {
    Family,
    Check,
}

/// One landing's catches: the product outcomes recorded with the same fixing commit and ticket.
pub struct Catch {
    fixing_commit: Option<String>,
    ticket: String,
    at: String,
    /// The distinct first bad commits of the checks it fixed, which are empty for a flaky check.
    first_bad: Vec<String>,
    checks: Vec<String>,
}

/// The catches from `since` on, newest first, under each family or check name as `key` says.
/// `family` keeps only that family's checks.
pub fn by(
    conn: &Connection,
    key: Key,
    family: Option<&str>,
    since: &str,
) -> Result<HashMap<String, Vec<Catch>>, ReadError> {
    let column = match key {
        Key::Family => "c.family",
        Key::Check => "o.check_name",
    };
    let mut select = conn.prepare_cached(&format!(
        "SELECT {column}, o.fixing_commit, o.ticket, MAX(o.at),
                group_concat(DISTINCT o.first_bad), group_concat(DISTINCT o.check_name)
         FROM check_fix_outcomes o JOIN checks c ON c.name = o.check_name
         WHERE o.at >= ?1 AND o.outcome = 'product' AND (?2 IS NULL OR c.family = ?2)
         GROUP BY {column}, o.fixing_commit, o.ticket
         ORDER BY MAX(o.at) DESC, o.ticket"
    ))?;
    let split = |list: Option<String>| -> Vec<String> {
        let mut items: Vec<String> = list
            .unwrap_or_default()
            .split(',')
            .filter(|item| !item.is_empty())
            .map(str::to_owned)
            .collect();
        items.sort();
        items
    };
    let rows = select.query_map(params![since, family], |row| {
        Ok((
            row.get::<_, String>(0)?,
            Catch {
                fixing_commit: row.get(1)?,
                ticket: row.get(2)?,
                at: row.get(3)?,
                first_bad: split(row.get(4)?),
                checks: split(row.get(5)?),
            },
        ))
    })?;
    let mut all: HashMap<String, Vec<Catch>> = HashMap::new();
    for row in rows {
        let (name, catch) = row?;
        all.entry(name).or_default().push(catch);
    }
    Ok(all)
}

/// A commit as a link to its page in `github`, the repository that receives landings, or as
/// plain text when the hub found no GitHub repository.
fn commit(hash: &str, github: Option<&str>) -> String {
    let short = &hash[..hash.len().min(10)];
    github.map_or_else(
        || c::mono(short),
        |repo| c::link(&format!("{repo}/commit/{hash}"), &c::mono(short), None, ""),
    )
}

/// One landing in the list of `owner`'s catches. The checks it fixed are named unless `owner`
/// is the one check.
fn item(catch: &Catch, owner: &str, github: Option<&str>) -> String {
    let fix = catch
        .fixing_commit
        .as_deref()
        .map_or_else(|| c::muted("not recorded"), |hash| commit(hash, github));
    let broke = if catch.first_bad.is_empty() {
        c::muted("flaky")
    } else {
        catch
            .first_bad
            .iter()
            .map(|hash| commit(hash, github))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let ticket = c::link(
        &ticket_url(&dashboard_root(), &catch.ticket),
        &esc(&catch.ticket),
        None,
        "",
    );
    let checks = match catch.checks.as_slice() {
        [] => String::new(),
        [one] if one == owner => String::new(),
        [one] => esc(one),
        [first, rest @ ..] => format!(
            "{} {}",
            esc(first),
            c::muted(&format!("and {} more", rest.len()))
        ),
    };
    let checks = if checks.is_empty() {
        checks
    } else {
        format!("<span class=\"c-checks-catch-checks\">{checks}</span>")
    };
    format!(
        "<li><span class=\"c-checks-catch-when\">{}</span>\
         <span>Fix {fix}</span><span>Broken by {broke}</span><span>{ticket}</span>{checks}</li>",
        c::time(Some(&catch.at), ""),
    )
}

/// A "Bugs caught" cell: the count `n` for `owner`, a family or a check. With catches on
/// record the count is a button that opens their list in a popover whose element is `id`,
/// which is unique on the page.
pub fn cell(
    n: u64,
    owner: &str,
    id: &str,
    catches: Option<&Vec<Catch>>,
    github: Option<&str>,
) -> String {
    let Some(catches) = catches.filter(|catches| n > 0 && !catches.is_empty()) else {
        return if n == 0 {
            "–".to_owned()
        } else {
            n.to_string()
        };
    };
    let fixes = catches.len();
    let title = format!(
        "{n} {} caught by {owner}, in {fixes} {}",
        if n == 1 { "bug" } else { "bugs" },
        if fixes == 1 { "fix" } else { "fixes" }
    );
    let items: String = catches
        .iter()
        .map(|catch| item(catch, owner, github))
        .collect();
    let id = esc(id);
    format!(
        "<button type=\"button\" class=\"c-checks-catches-open\" popovertarget=\"{id}\">{n}</button>\
         <div popover id=\"{id}\" class=\"c-checks-catches\">\
         <div class=\"c-checks-catches-head\"><h3>{}</h3>\
         <button type=\"button\" popovertarget=\"{id}\" popovertargetaction=\"hide\">Close</button>\
         </div><ol>{items}</ol></div>",
        esc(&title)
    )
}

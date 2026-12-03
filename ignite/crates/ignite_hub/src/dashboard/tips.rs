//! The `tips` page: the newest `staging` commit, the last verified one, where the last rounds'
//! time went, the batches each machine holds, open regressions, the checks tip verification
//! missed in the last seven days by family, and the checks switched off as flaky. On the private
//! listener it also shows the newest release candidate: each platform's verdict with its failing
//! checks, and the size of the release build.
// Pages are built from many small fragments; building them with `format!` reads better than
// the allocation-free forms these lints suggest.
#![allow(clippy::format_collect, clippy::format_push_string)]

use rusqlite::Connection;

use ignite_core::ids::CheckName;
use ignite_core::protocol::hub::CandidateOutcome;
use ignite_core::time::Timestamp;
use ignite_store::hub::{candidates, tip_misses, tip_rounds};

use super::attention::{age, frame};
use super::components::{self as c, PageOptions, Tone, esc};
use super::data::ReadError;
use super::references::{display_id, ticket_url};

fn short(commit: &str) -> String {
    commit.chars().take(9).collect()
}

fn tip_tone(state: &str) -> Tone {
    match state {
        "verified" => Tone::Green,
        "failed" => Tone::Red,
        "verifying" => Tone::Blue,
        _ => Tone::Muted,
    }
}

/// The batches machines hold, and how many there are.
fn claims_section(conn: &Connection, now: Timestamp) -> Result<(String, usize), ReadError> {
    let mut claims = conn.prepare(
        "SELECT c.machine, COALESCE(m.name, c.machine), c.commit_sha, c.family, c.batch, c.expires_at
         FROM tip_claims c LEFT JOIN machines m ON m.id = c.machine
         WHERE c.expires_at > ?1 ORDER BY 2, c.family, c.batch",
    )?;
    let claims = claims
        .query_map([now.to_string()], |row| {
            Ok((
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, i64>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let running = if claims.is_empty() {
        c::empty("No machine holds a batch.")
    } else {
        c::rows(claims.iter().map(|(machine, commit, family, batch)| {
            c::row(
                &(esc(machine)
                    + &c::muted(" · ")
                    + &esc(family)
                    + &c::muted(&format!(" batch {batch}"))),
                &c::mono(&short(commit)),
                None,
            )
        }))
    };

    Ok((running, claims.len()))
}

/// The newest release candidate commit (`ignite candidate`): a row per platform with its
/// verdict, the checks that failed or had no result, and the release build's total size raw and
/// compressed. `None` when no candidate has run.
fn candidate_section(conn: &Connection, now: Timestamp) -> Result<Option<String>, ReadError> {
    let Some(commit) = candidates::newest_commit(conn)? else {
        return Ok(None);
    };
    let records = candidates::for_commit(conn, &commit)?;
    let rows = c::rows(records.iter().map(|record| {
        let verdict = &record.verdict;
        let (tone, label) = match verdict.outcome {
            CandidateOutcome::Pass => (Tone::Green, "pass"),
            CandidateOutcome::Fail => (Tone::Red, "fail"),
            CandidateOutcome::Incomplete => (Tone::Amber, "incomplete"),
        };
        let mut main = c::dot(tone, label, None) + " " + &esc(verdict.platform.as_str());
        if !verdict.failing.is_empty() {
            let failing: Vec<&str> = verdict.failing.iter().map(CheckName::as_str).collect();
            main += &(c::muted(" · failed ") + &esc(&failing.join(", ")));
        }
        if !verdict.missing.is_empty() {
            main += &(c::muted(" · no result ") + &esc(&verdict.missing.join(", ")));
        }
        if let Some(size) = &record.size {
            let (raw, compressed) = size.totals();
            main += &c::muted(&format!(
                " · {} raw, {} compressed",
                megabytes(raw),
                megabytes(compressed)
            ));
        }
        let at = verdict.at.to_string();
        c::row(&main, &format!("{} ago", esc(&age(now, Some(&at)))), None)
    }));
    Ok(Some(c::mono(&short(&commit)) + &rows))
}

/// Bytes as megabytes with one decimal, such as `31.5 MB`.
#[allow(clippy::cast_precision_loss)]
fn megabytes(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1_000_000.0;
    format!("{megabytes:.1} MB")
}

/// How many recent rounds the page shows.
const ROUNDS_SHOWN: u32 = 5;

/// The newest rounds with where their time went, and how many are shown.
fn rounds_section(conn: &Connection, now: Timestamp) -> Result<(String, usize), ReadError> {
    let rounds = tip_rounds::recent(conn, ROUNDS_SHOWN)?;
    let shown = if rounds.is_empty() {
        c::empty("No round has been recorded.")
    } else {
        c::rows(rounds.iter().map(|round| {
            let (tone, label) = if round.overhead().is_some() {
                (Tone::Red, "slow")
            } else {
                (Tone::Green, "ok")
            };
            let at = round.at.to_string();
            c::row(
                &(c::dot(tone, label, None)
                    + " "
                    + &c::mono(&short(round.commit.as_str()))
                    + &c::muted(" · ")
                    + &esc(&round.summary())),
                &format!("{} ago", esc(&age(now, Some(&at)))),
                None,
            )
        }))
    };
    Ok((shown, rounds.len()))
}

/// The open regressions, and how many there are.
fn regressions_section(conn: &Connection, root: &str) -> Result<(String, usize), ReadError> {
    let mut regressions = conn.prepare(
        "SELECT check_name, ticket, first_bad, last_good, state FROM regressions
         WHERE state IN ('open', 'reopened') ORDER BY check_name",
    )?;
    let regressions = regressions
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let open = if regressions.is_empty() {
        c::empty("No regression is open.")
    } else {
        c::rows(regressions.iter().map(|(check, ticket, bad, good, state)| {
            c::row(
                &(c::dot(Tone::Red, state, None)
                    + " "
                    + &esc(check)
                    + &c::muted(" · ")
                    + &c::link(
                        &ticket_url(root, ticket),
                        &esc(&display_id(ticket)),
                        None,
                        "",
                    )),
                &format!("good {}, bad {}", esc(&short(good)), esc(&short(bad))),
                None,
            )
        }))
    };

    Ok((open, regressions.len()))
}

/// How many checks tip verification missed in the last seven days, by family, most first, and
/// how many misses there were. A miss is a check a landing found failing at the tip it was
/// rebased onto before tip verification reported it (`crate::upkeep::missed`).
fn misses_section(conn: &Connection, now: Timestamp) -> Result<(String, usize), ReadError> {
    let misses = tip_misses::since(conn, None, now.plus_seconds(-WEEK_SECONDS))?;
    let mut families: Vec<(String, usize, String)> = Vec::new();
    for miss in &misses {
        match families
            .iter_mut()
            .find(|(family, _, _)| *family == miss.family)
        {
            Some((_, count, last)) => {
                *count += 1;
                last.clone_from(&miss.reason);
            }
            None => families.push((miss.family.clone(), 1, miss.reason.clone())),
        }
    }
    families.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let shown = if families.is_empty() {
        c::empty("Tip verification missed no check this week.")
    } else {
        c::rows(families.iter().map(|(family, count, last)| {
            let label = if *count == 1 { "miss" } else { "misses" };
            c::row(
                &(esc(family) + &c::muted(&format!(" · {count} {label} · last: ")) + &esc(last)),
                "",
                None,
            )
        }))
    };
    Ok((shown, misses.len()))
}

/// The window the missed checks are counted over.
const WEEK_SECONDS: f64 = 7.0 * 86_400.0;

/// The checks switched off as flaky, and how many there are.
fn flaky_section(conn: &Connection) -> Result<(String, usize), ReadError> {
    let mut flaky =
        conn.prepare("SELECT name, family FROM checks WHERE state = 'off' ORDER BY name")?;
    let flaky = flaky
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let off = if flaky.is_empty() {
        c::empty("No check is switched off.")
    } else {
        c::rows(
            flaky
                .iter()
                .map(|(name, family)| c::row(&esc(name), &esc(family), None)),
        )
    };

    Ok((off, flaky.len()))
}

/// The `tips` page.
pub(crate) fn options(
    conn: &Connection,
    root: &str,
    seq: &str,
    private: bool,
    now: Timestamp,
) -> Result<PageOptions, ReadError> {
    let mut statement =
        conn.prepare("SELECT commit_sha, seen, verified, state FROM tips ORDER BY seen DESC, commit_sha LIMIT 10")?;
    let tips = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let last_verified: Option<(String, String)> = conn
        .query_row(
            "SELECT commit_sha, verified FROM tips WHERE state = 'verified' ORDER BY verified DESC LIMIT 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .ok();
    let summary = {
        let tip = tips
            .first()
            .map_or_else(|| c::muted("none yet"), |tip| c::mono(&short(&tip.0)));
        let verified = last_verified.as_ref().map_or_else(
            || c::muted("none yet"),
            |(commit, at)| {
                c::mono(&short(commit)) + &c::muted(&format!(" {} ago", esc(&age(now, Some(at)))))
            },
        );
        c::meta(&[("Tip".to_owned(), tip), ("Verified".to_owned(), verified)])
    };
    let recent = if tips.is_empty() {
        c::empty("No tip has been seen.")
    } else {
        c::rows(tips.iter().map(|(commit, seen, _, state)| {
            c::row(
                &(c::dot(tip_tone(state), state, None) + " " + &c::mono(&short(commit))),
                &format!("seen {} ago", esc(&age(now, Some(seen)))),
                None,
            )
        }))
    };

    let (rounds, round_count) = rounds_section(conn, now)?;
    let (running, held) = claims_section(conn, now)?;
    let (open, regression_count) = regressions_section(conn, root)?;
    let (off, flaky_count) = flaky_section(conn)?;
    let (missed, miss_count) = misses_section(conn, now)?;
    let candidate = if private {
        candidate_section(conn, now)?
            .map(|rows| c::section("Release candidate", &rows, None, None, 3))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let body = summary
        + &candidate
        + &c::section("Recent tips", &recent, Some(tips.len()), None, 3)
        + &c::section("Recent rounds", &rounds, Some(round_count), None, 3)
        + &c::section("Batches machines hold", &running, Some(held), None, 3)
        + &c::section("Open regressions", &open, Some(regression_count), None, 3)
        + &c::section(
            "Missed by tip verification (7 days)",
            &missed,
            Some(miss_count),
            None,
            3,
        )
        + &c::section("Switched off as flaky", &off, Some(flaky_count), None, 3);
    Ok(frame(
        root,
        seq,
        "tips",
        "Tip verification, regressions and flaky checks.",
        &body,
    ))
}

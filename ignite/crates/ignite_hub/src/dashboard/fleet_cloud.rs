//! The Cloud section of the Fleet page: whether cloud sessions start and the most open at once
//! (the fleet's cloud policy), the sessions open now, the latest reason dispatch started none,
//! and how often cloud work turned out to need a capability the cloud lacks.

use ignite_core::fleet::{CloudPolicy, FleetView, MAX_CLOUD_SESSIONS};
use ignite_core::protocol::cloud::{CloudProvider, CloudStatus, MISROUTE_DAYS, session_url};
use ignite_core::time::Timestamp;

use super::attention::age;
use super::components::{self as c, esc};
use super::references::{display_id, ticket_url};

/// The section, or nothing when the hub has no `[pool.cloud]`.
pub(super) fn section(root: &str, view: &FleetView, editable: bool, now: Timestamp) -> String {
    let Some(status) = &view.cloud else {
        return String::new();
    };
    let policy = view.settings.cloud();
    let body = format!(
        r#"<div class="c-fleet-cloud" data-fleet-cloud>{}</div>{}{}{}"#,
        controls(policy, status, editable),
        sessions(root, status, now),
        waiting_launches(root, status, now),
        c::meta(&[
            ("Latest refusal".to_owned(), refusal(status, now)),
            (
                format!("Misroutes, {MISROUTE_DAYS} days"),
                misroutes(status)
            ),
        ]),
    );
    c::section("Cloud", &body, None, Some("cloud"), 2)
}

fn controls(policy: CloudPolicy, status: &CloudStatus, editable: bool) -> String {
    let CloudPolicy {
        enabled,
        max_sessions,
        codex_sessions,
    } = policy;
    let state = if enabled { "On" } else { "Off" };
    let (state, cap, codex) = if editable {
        let checked = if enabled { " checked" } else { "" };
        (
            format!(
                r#"<label class="c-fleet-switch"><input type="checkbox" role="switch" autocomplete="off" data-fleet-field="enabled" aria-label="Cloud enabled"{checked}>{state}</label>"#
            ),
            format!(
                r#"<div class="c-edit-form"><input type="number" autocomplete="off" data-fleet-field="max_sessions" aria-label="Cloud session cap" min="0" max="{MAX_CLOUD_SESSIONS}" step="1" required value="{max_sessions}"></div>"#
            ),
            format!(
                r#"<div class="c-edit-form"><input type="number" autocomplete="off" data-fleet-field="codex_sessions" aria-label="Codex cloud sessions" min="0" max="{MAX_CLOUD_SESSIONS}" step="1" required value="{codex_sessions}"></div>"#
            ),
        )
    } else {
        (
            state.to_owned(),
            max_sessions.to_string(),
            codex_sessions.to_string(),
        )
    };
    let open_claude = status
        .sessions
        .iter()
        .filter(|session| session.provider == CloudProvider::Claude)
        .count();
    let open_codex = status
        .sessions
        .iter()
        .filter(|session| session.provider == CloudProvider::Codex)
        .count();
    c::meta(&[
        ("State".to_owned(), state),
        ("Session cap".to_owned(), cap),
        (
            "Open now".to_owned(),
            format!("{open_claude} of {max_sessions}"),
        ),
        ("Codex sessions".to_owned(), codex),
        (
            "Codex open".to_owned(),
            format!("{open_codex} of {codex_sessions}"),
        ),
    ])
}

fn sessions(root: &str, status: &CloudStatus, now: Timestamp) -> String {
    let body = if status.sessions.is_empty() {
        c::empty("No cloud session is open.")
    } else {
        c::rows(status.sessions.iter().map(|session| {
            let ticket = session.ticket.as_str();
            let label = c::link(
                &ticket_url(root, ticket),
                &esc(&display_id(ticket)),
                None,
                "",
            );
            let link = session.session.as_deref().map_or_else(
                || c::muted("Starting"),
                |id| c::link(&esc(&session_url(id)), &c::mono(id), None, ""),
            );
            let since = session.since.to_string();
            let post = session.last_post.map_or_else(
                || "no post yet".to_owned(),
                |at| format!("last post {} ago", age(now, Some(&at.to_string()))),
            );
            c::row(
                &(label + &c::muted(" · ") + &link),
                &esc(&format!("{} old, {post}", age(now, Some(&since)))),
                None,
            )
        }))
    };
    c::subsection("Open sessions", &body, Some(status.sessions.len()), 3)
}

fn waiting_launches(root: &str, status: &CloudStatus, now: Timestamp) -> String {
    if status.waiting.is_empty() {
        return String::new();
    }
    let body = c::rows(status.waiting.iter().enumerate().map(|(index, launch)| {
        let ticket = launch.ticket.as_str();
        let label = c::link(
            &ticket_url(root, ticket),
            &esc(&display_id(ticket)),
            None,
            "",
        );
        let since = launch.since.to_string();
        c::row(
            &(c::muted(&format!("#{} · ", index + 1))
                + &label
                + &c::muted(&format!(" · {}", esc(launch.provider.as_str())))),
            &esc(&format!("waiting {}", age(now, Some(&since)))),
            None,
        )
    }));
    c::subsection("Waiting launches", &body, Some(status.waiting.len()), 3)
}

fn refusal(status: &CloudStatus, now: Timestamp) -> String {
    status.refusal.as_ref().map_or_else(
        || c::muted("None reported"),
        |(at, reason)| {
            format!(
                "{} (asked {} ago)",
                esc(reason),
                age(now, Some(&at.to_string()))
            )
        },
    )
}

fn misroutes(status: &CloudStatus) -> String {
    let misroutes = status.misroutes;
    misroutes.per_hundred().map_or_else(
        || c::muted("No cloud claims"),
        |rate| {
            format!(
                "{rate:.0} per 100 claims ({} of {} released with --needs)",
                misroutes.releases, misroutes.claims
            )
        },
    )
}

use super::*;

/// Puts `ticket` in progress for the cloud session `session`, as its claim does, and gives the
/// session a work token, marked as having pushed a bundle when `pushed`.
fn claimed_by(conn: &mut Connection, ticket: &TicketId, session: &str, pushed: bool) {
    conn.execute(
        "UPDATE tickets SET status = 'in_progress', assignee = ?2,
                session = ?2, machine = ?3, claimed_at = ?4 WHERE id = ?1",
        rusqlite::params![
            ticket.as_str(),
            session,
            format!("cloud-{session}"),
            start().to_string()
        ],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO cloud_tokens (hash, scope, ticket, session, created_at, expires_at, used_at)
         VALUES ('work-hash', 'work', ?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![
            ticket.as_str(),
            session,
            start().to_string(),
            at(86_400.0).to_string(),
            pushed.then(|| at(0.5).to_string())
        ],
    )
    .unwrap();
}

/// What the ticket records as its saved work, and the text of its last comment.
fn saved_and_note(conn: &Connection, ticket: &TicketId) -> (Option<Value>, String) {
    let loaded = hub::tickets::load(conn, ticket.as_str()).unwrap().unwrap();
    let comments = hub::tickets::comments(conn, ticket.as_str()).unwrap();
    (
        loaded.metadata.get("saved_branch").cloned(),
        comments.last().map(|c| c.text.clone()).unwrap_or_default(),
    )
}

/// A silent session that sent its committed work to the hub before it went silent is given
/// back with that work recorded as the ticket's saved work, and the note says where it is.
#[test]
fn a_give_back_names_the_work_a_silent_session_saved() {
    let mut conn = hub_with_cloud();
    let engine = ticket(&mut conn, "engine work", &[], "engine/src/rules.rs");
    let session = "cse_01AbCdEfGhIjKlMnOpQrStUv";
    claimed_by(&mut conn, &engine, session, true);
    let saved = format!("refs/ignite/tickets/{engine}");
    let release = json!({"ticket": engine, "session": session,
                         "reason": "silent for 60 minutes.", "saved": saved});
    let path = "/cloud/sessions/release";
    let (status, reply) = launcher_call(&mut conn, "m-1", "POST", path, &release, at(1.0));
    assert_eq!(
        (status, &reply),
        (200, &json!({"released": true})),
        "{reply}"
    );
    let (recorded, note) = saved_and_note(&conn, &engine);
    assert_eq!(recorded, Some(json!(saved)));
    assert!(
        note.starts_with("Released: silent for 60 minutes. "),
        "{note}"
    );
    assert!(note.contains(&saved), "{note}");
}

/// A session that never sent a bundle leaves no saved work, whatever ref the launcher names.
#[test]
fn a_give_back_of_a_session_that_saved_nothing_records_no_saved_work() {
    let mut conn = hub_with_cloud();
    let engine = ticket(&mut conn, "engine work", &[], "engine/src/rules.rs");
    let session = "cse_01AbCdEfGhIjKlMnOpQrStUv";
    claimed_by(&mut conn, &engine, session, false);
    let saved = format!("refs/ignite/tickets/{engine}");
    let release = json!({"ticket": engine, "session": session, "reason": "stalled",
                         "saved": saved});
    let path = "/cloud/sessions/release";
    let (status, reply) = launcher_call(&mut conn, "m-1", "POST", path, &release, at(1.0));
    assert_eq!(status, 200, "{reply}");
    let (recorded, note) = saved_and_note(&conn, &engine);
    assert_eq!(recorded, None);
    assert_eq!(note, "Released: stalled");
}

/// The launcher reads a claimed session's last progress report from its own work token: a
/// report on another session's token for the same ticket is not this session's activity.
#[test]
fn an_open_session_shows_the_progress_reported_with_its_own_work_token() {
    let mut conn = hub_with_cloud();
    let engine = ticket(&mut conn, "engine work", &[], "engine/src/rules.rs");
    let session = "cse_01AbCdEfGhIjKlMnOpQrStUv";
    claimed_by(&mut conn, &engine, session, false);
    let shown = |conn: &Connection| {
        crate::routes::dispatch::machines::cloud::open_sessions(conn, at(2.0))
            .unwrap()
            .into_iter()
            .find(|open| open.ticket == engine)
            .and_then(|open| open.last_progress)
    };
    assert_eq!(shown(&conn), None);
    conn.execute(
        "INSERT INTO cloud_tokens (hash, scope, ticket, session, created_at, expires_at,
                                   progress_at, progress_verb)
         VALUES ('other-hash', 'work', ?1, 'cse_99AbCdEfGhIjKlMnOpQrStUv', ?2, ?3, ?4, 'land')",
        rusqlite::params![
            engine.as_str(),
            start().to_string(),
            at(86_400.0).to_string(),
            at(1.5).to_string()
        ],
    )
    .unwrap();
    assert_eq!(shown(&conn), None);
    conn.execute(
        "UPDATE cloud_tokens SET progress_at = ?1, progress_verb = 'check'
          WHERE hash = 'work-hash'",
        [at(1.0).to_string()],
    )
    .unwrap();
    assert_eq!(shown(&conn), Some(at(1.0)));
}

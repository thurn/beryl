use super::*;
use crate::routes::dispatch::{CloudWorker, release_for_cloud};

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

/// A landings freeze declared at `at(0.0)` on a ticket other than the one under test.
fn landings_freeze(conn: &Connection) -> ignite_core::protocol::emergency::Emergency {
    use ignite_core::protocol::emergency::{Emergency, EmergencyScope};
    let freeze = Emergency {
        ticket: TicketId::new("J9FRZ").unwrap(),
        session: "ignite-upkeep".parse().unwrap(),
        machine: "hub".parse().unwrap(),
        declared_at: at(0.0),
        renewed_at: at(0.0),
        scope: EmergencyScope::Landings,
        allowed: Vec::new(),
        until_master_holds: None,
    };
    hub::emergency::impose(conn, &freeze).unwrap();
    freeze
}

/// A cloud session releases its ticket as `ignite release` does, with the saved branch of its
/// bundle, and the hub's answer is returned.
fn cloud_release(
    conn: &mut Connection,
    ticket: &TicketId,
    session: &str,
    cause: ignite_core::protocol::hub::ReleaseCause,
    hold: Option<ignite_core::protocol::hub::ReleaseHold>,
) -> u16 {
    let worker = CloudWorker {
        ticket: ticket.clone(),
        machine: format!("cloud-{session}").parse().unwrap(),
        session: session.parse().unwrap(),
    };
    let saved = Some(format!("refs/ignite/tickets/{ticket}"));
    let given = ignite_core::protocol::cloud::CloudRelease {
        reason: "Held until the freeze ends.".to_owned(),
        needs: None,
        files: Vec::new(),
        cause,
        hold,
    };
    let reply = release_for_cloud(conn, &worker, given, saved, at(1.0));
    reply.status
}

/// Whether cloud dispatch lists the ticket as ready at `now`.
fn cloud_ready(conn: &Connection, ticket: &TicketId, now: Timestamp) -> bool {
    super::super::queue::ready_for_cloud(conn, crate::routes::dispatch::CLOUD_MACHINE, now)
        .unwrap()
        .iter()
        .any(|ready| &ready.id == ticket)
}

/// Several cloud sessions released one ticket after `ignite land` was refused by a landings
/// freeze, and the hub counted two of those releases as give-ups. A release that says the
/// freeze caused it is not counted, and the ticket is not offered to cloud dispatch while the
/// freeze refuses its landing.
#[test]
fn a_cloud_release_after_a_freeze_refusal_is_not_counted_and_waits_for_the_freeze() {
    use ignite_core::protocol::hub::ReleaseCause;
    let mut conn = hub_with_cloud();
    let engine = ticket(&mut conn, "engine work", &[], "engine/src/rules.rs");
    landings_freeze(&conn);
    for n in 0..3 {
        let session = format!("cse_0{n}AbCdEfGhIjKlMnOpQrStUv");
        conn.execute("DELETE FROM cloud_tokens", []).unwrap();
        claimed_by(&mut conn, &engine, &session, true);
        let status = cloud_release(
            &mut conn,
            &engine,
            &session,
            ReleaseCause::LandingFreeze,
            None,
        );
        assert_eq!(status, 200);
        let loaded = hub::tickets::load(&conn, engine.as_str()).unwrap().unwrap();
        assert_eq!(
            loaded.metadata.get("landing_retry"),
            Some(&Value::Bool(true))
        );
        assert!(!cloud_ready(&conn, &engine, at(2.0)));
    }
    assert!(
        hub::tickets::comments(&conn, engine.as_str())
            .unwrap()
            .iter()
            .all(|comment| !comment.text.contains("held back")),
        "a freeze refusal was counted"
    );
    hub::emergency::clear(&conn).unwrap();
    assert!(cloud_ready(&conn, &engine, at(3.0)));
}

/// `ignite release --hold-until freeze` in a cloud session reaches the hub, which defers the
/// ticket until the freeze ends. Before, the cloud CLI dropped the hold.
#[test]
fn a_cloud_hold_until_the_freeze_defers_the_ticket() {
    use ignite_core::protocol::hub::{ReleaseCause, ReleaseHold};
    let mut conn = hub_with_cloud();
    let engine = ticket(&mut conn, "engine work", &[], "engine/src/rules.rs");
    let freeze = landings_freeze(&conn);
    let session = "cse_01AbCdEfGhIjKlMnOpQrStUv";
    claimed_by(&mut conn, &engine, session, true);
    let hold = Some(ReleaseHold::Freeze);
    assert_eq!(
        cloud_release(&mut conn, &engine, session, ReleaseCause::GaveUp, hold),
        200
    );
    let loaded = hub::tickets::load(&conn, engine.as_str()).unwrap().unwrap();
    assert_eq!(loaded.defer_until, Some(freeze.expires_at()));
}

/// A cloud session told to release after a freeze refused its landing sends both the freeze
/// cause and `--hold-until freeze`. No cloud session is offered the ticket while the freeze is
/// in force, and once it ends and the hold is lifted, cloud dispatch offers it again.
#[test]
fn a_cloud_release_held_for_a_refused_landing_returns_when_the_freeze_ends() {
    use ignite_core::protocol::hub::{ReleaseCause, ReleaseHold};
    let mut conn = hub_with_cloud();
    let engine = ticket(&mut conn, "engine work", &[], "engine/src/rules.rs");
    landings_freeze(&conn);
    let session = "cse_01AbCdEfGhIjKlMnOpQrStUv";
    claimed_by(&mut conn, &engine, session, true);
    let status = cloud_release(
        &mut conn,
        &engine,
        session,
        ReleaseCause::LandingFreeze,
        Some(ReleaseHold::Freeze),
    );
    assert_eq!(status, 200);
    assert!(!cloud_ready(&conn, &engine, at(2.0)));

    hub::emergency::clear(&conn).unwrap();
    crate::upkeep::freeze_holds::sync(&mut conn, at(3.0)).unwrap();
    assert!(cloud_ready(&conn, &engine, at(3.0)));
}

/// The cloud CLI's release carries its cause and hold to the hub in the request body.
#[test]
fn a_cloud_release_body_carries_the_cause_and_hold() {
    use ignite_core::protocol::cloud::CloudRelease;
    use ignite_core::protocol::hub::{ReleaseCause, ReleaseHold};
    let release = CloudRelease {
        reason: "r".to_owned(),
        needs: None,
        files: Vec::new(),
        cause: ReleaseCause::LandingFreeze,
        hold: Some(ReleaseHold::Freeze),
    };
    let text = serde_json::to_string(&release).unwrap();
    assert_eq!(
        serde_json::from_str::<CloudRelease>(&text).unwrap(),
        release
    );
    let older: CloudRelease = serde_json::from_str(r#"{"reason": "r"}"#).unwrap();
    assert_eq!((older.cause, older.hold), (ReleaseCause::GaveUp, None));
}

use rusqlite::params;

use super::*;
use crate::hub::open_in_memory;

const SESSION: &str = "cse_0123456789abcdefghijKLMN";

fn at(seconds: impl Into<f64>) -> Timestamp {
    Timestamp::parse("2026-12-01T00:00:00Z")
        .unwrap()
        .plus_seconds(seconds.into())
}

fn ticket(conn: &Connection, id: &str) -> TicketId {
    conn.execute(
        "INSERT INTO tickets (id, title, type, status, priority, labels, metadata, created_at,
           created_by, updated_at, version)
         VALUES (?1, 't', 'task', 'open', 2, '[]', '{}', '2026-12-01T00:00:00Z', 'x',
           '2026-12-01T00:00:00Z', 1)",
        [id],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO reservations (ticket, machine, session, expires_at)
         VALUES (?1, 'cloud', 'launcher', '2026-12-02T00:00:00Z')",
        [id],
    )
    .unwrap();
    TicketId::new(id).unwrap()
}

fn session() -> CloudSessionId {
    CloudSessionId::new(SESSION).unwrap()
}

/// A ticket reserved for the cloud, its code registered and traded at `at(60)`.
fn traded(conn: &mut Connection, id: &str) -> Exchanged {
    let id = ticket(conn, id);
    let minted = mint_code(conn, &id, at(0)).unwrap();
    assert!(register_session(conn, &id, &session(), at(30)).unwrap());
    exchange(conn, &minted.code, at(60)).unwrap().unwrap()
}

#[test]
fn a_code_trades_once_before_it_expires_and_only_once_registered() {
    let mut conn = open_in_memory().unwrap();
    let id = ticket(&conn, "T1");
    let minted = mint_code(&conn, &id, at(0)).unwrap();
    assert!(minted.code.starts_with(CODE_PREFIX));
    // No session was registered for it yet.
    assert_eq!(exchange(&mut conn, &minted.code, at(10)).unwrap(), None);
    assert!(register_session(&conn, &id, &session(), at(20)).unwrap());
    let tokens = exchange(&mut conn, &minted.code, at(30)).unwrap().unwrap();
    assert_eq!(tokens.ticket, id);
    assert_eq!(tokens.session, session());
    assert!(tokens.work_token.starts_with(WORK_PREFIX));
    assert_eq!(tokens.work_token.len(), WORK_PREFIX.len() + 64);
    assert_eq!(tokens.work_expires_at, at(30.0 + WORK_SECONDS));
    assert_eq!(
        tokens.report_expires_at,
        at(30.0 + WORK_SECONDS + REPORT_AFTER_WORK_SECONDS)
    );
    assert_eq!(exchange(&mut conn, &minted.code, at(31)).unwrap(), None);

    // A code not traded within its time is refused.
    let late = mint_code(&conn, &id, at(100)).unwrap();
    assert!(register_session(&conn, &id, &session(), at(110)).unwrap());
    assert_eq!(
        exchange(&mut conn, &late.code, at(100.0 + CODE_SECONDS)).unwrap(),
        None
    );
    // And a registration after it expired is refused too.
    assert!(!register_session(&conn, &id, &session(), at(100.0 + CODE_SECONDS)).unwrap());
}

#[test]
fn minting_again_ends_the_earlier_code() {
    let mut conn = open_in_memory().unwrap();
    let id = ticket(&conn, "T1");
    let first = mint_code(&conn, &id, at(0)).unwrap();
    let second = mint_code(&conn, &id, at(1)).unwrap();
    assert!(register_session(&conn, &id, &session(), at(2)).unwrap());
    assert_eq!(exchange(&mut conn, &first.code, at(3)).unwrap(), None);
    assert!(exchange(&mut conn, &second.code, at(3)).unwrap().is_some());
}

#[test]
fn only_hashes_are_stored() {
    let mut conn = open_in_memory().unwrap();
    let tokens = traded(&mut conn, "T1");
    let stored: Vec<String> = conn
        .prepare("SELECT hash FROM cloud_tokens")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(stored.len(), 3);
    for secret in [&tokens.work_token, &tokens.report_token] {
        assert!(stored.iter().all(|hash| hash != secret));
        assert!(stored.contains(&hash(secret)));
    }
}

#[test]
fn each_token_verifies_with_its_own_scope_until_it_expires() {
    let mut conn = open_in_memory().unwrap();
    let tokens = traded(&mut conn, "T1");
    let work = verify(&conn, &tokens.work_token, at(61)).unwrap().unwrap();
    assert_eq!(work.scope, TokenScope::Work);
    assert_eq!(work.ticket.as_str(), "T1");
    let report = verify(&conn, &tokens.report_token, at(61))
        .unwrap()
        .unwrap();
    assert_eq!(report.scope, TokenScope::Report);
    assert_eq!(verify(&conn, "igcw_unknown", at(61)).unwrap(), None);
    assert_eq!(verify(&conn, "anything", at(61)).unwrap(), None);
    // A token whose prefix was swapped is not found under the other scope.
    let swapped = tokens.work_token.replacen(WORK_PREFIX, REPORT_PREFIX, 1);
    assert_eq!(verify(&conn, &swapped, at(61)).unwrap(), None);
    let end = tokens.work_expires_at.seconds_since(at(0));
    assert_eq!(verify(&conn, &tokens.work_token, at(end)).unwrap(), None);
    assert!(
        verify(&conn, &tokens.report_token, at(end))
            .unwrap()
            .is_some()
    );
    let report_end = end + REPORT_AFTER_WORK_SECONDS;
    assert_eq!(
        verify(&conn, &tokens.report_token, at(report_end)).unwrap(),
        None
    );
}

#[test]
fn closing_releasing_or_reassigning_the_ticket_revokes_the_work_token_at_once() {
    for change in [
        "UPDATE tickets SET status = 'closed', updated_at = ?2 WHERE id = ?1",
        "UPDATE tickets SET assignee = NULL, status = 'open', updated_at = ?2 WHERE id = ?1",
        "UPDATE tickets SET assignee = 'someone-else', updated_at = ?2 WHERE id = ?1",
    ] {
        let mut conn = open_in_memory().unwrap();
        let tokens = traded(&mut conn, "T1");
        conn.execute(
            "UPDATE tickets SET assignee = 's', status = 'in_progress' WHERE id = 'T1'",
            [],
        )
        .unwrap();
        conn.execute("DELETE FROM reservations", []).unwrap();
        assert!(
            verify(&conn, &tokens.work_token, at(100))
                .unwrap()
                .is_some()
        );
        conn.execute(change, params!["T1", at(200).to_string()])
            .unwrap();
        assert_eq!(verify(&conn, &tokens.work_token, at(201)).unwrap(), None);
        // The report token outlives the work by two hours from when it ended.
        let last = 200.0 + REPORT_AFTER_WORK_SECONDS;
        assert!(
            verify(&conn, &tokens.report_token, at(last - 1.0))
                .unwrap()
                .is_some()
        );
        assert_eq!(verify(&conn, &tokens.report_token, at(last)).unwrap(), None);
    }
}

#[test]
fn upkeep_revokes_tokens_of_tickets_neither_reserved_nor_assigned() {
    let mut conn = open_in_memory().unwrap();
    let tokens = traded(&mut conn, "T1");
    // Still reserved: nothing ends.
    assert_eq!(revoke_unheld(&conn, at(100)).unwrap(), 0);
    assert_eq!(open_sessions(&conn, at(100)).unwrap(), 1);
    conn.execute("DELETE FROM reservations", []).unwrap();
    assert_eq!(revoke_unheld(&conn, at(200)).unwrap(), 1);
    assert_eq!(verify(&conn, &tokens.work_token, at(201)).unwrap(), None);
    assert_eq!(open_sessions(&conn, at(201)).unwrap(), 0);
}

#[test]
fn the_storage_caps_and_the_one_transcript_hold_per_token() {
    let mut conn = open_in_memory().unwrap();
    let tokens = traded(&mut conn, "T1");
    let grant = verify(&conn, &tokens.report_token, at(61))
        .unwrap()
        .unwrap();
    assert!(add_digest_bytes(&conn, &grant.hash, 60, 100).unwrap());
    assert!(!add_digest_bytes(&conn, &grant.hash, 41, 100).unwrap());
    assert!(add_digest_bytes(&conn, &grant.hash, 40, 100).unwrap());
    // Bundles count against the work token, and only against it.
    let work = verify(&conn, &tokens.work_token, at(61)).unwrap().unwrap();
    assert!(!add_bundle_bytes(&conn, &grant.hash, 1, 100).unwrap());
    assert!(add_bundle_bytes(&conn, &work.hash, 100, 100).unwrap());
    assert!(!add_bundle_bytes(&conn, &work.hash, 1, 100).unwrap());
    assert!(take_transcript(&conn, &grant.hash, at(62)).unwrap());
    assert!(!take_transcript(&conn, &grant.hash, at(63)).unwrap());
    give_back_transcript(&conn, &grant.hash).unwrap();
    assert!(take_transcript(&conn, &grant.hash, at(64)).unwrap());
}

#[test]
fn usage_is_stored_once_per_request_and_summed_per_ticket() {
    let mut conn = open_in_memory().unwrap();
    let tokens = traded(&mut conn, "T1");
    let grant = verify(&conn, &tokens.report_token, at(61))
        .unwrap()
        .unwrap();
    let request = |id: &str| RequestUsage {
        request: id.to_owned(),
        model: "claude-sonnet-5-5".to_owned(),
        at: at(61),
        input_tokens: 10,
        output_tokens: 2,
        cache_creation_input_tokens: 3,
        cache_read_input_tokens: 4,
    };
    let requests = [request("r1"), request("r2")];
    assert_eq!(record_usage(&conn, &grant, &requests, at(62)).unwrap(), 2);
    assert_eq!(record_usage(&conn, &grant, &requests, at(63)).unwrap(), 0);
    assert_eq!(ticket_usage(&conn, "T1").unwrap(), [20, 4, 6, 8]);
}

#[test]
fn expired_rows_are_deleted_a_week_later() {
    let mut conn = open_in_memory().unwrap();
    traded(&mut conn, "T1");
    let after = WORK_SECONDS + REPORT_AFTER_WORK_SECONDS + KEEP_SECONDS + 61.0;
    assert_eq!(
        delete_expired(&conn, at(KEEP_SECONDS + CODE_SECONDS + 1.0)).unwrap(),
        1
    );
    assert_eq!(delete_expired(&conn, at(after)).unwrap(), 2);
}

#[test]
fn a_session_is_capped_by_its_own_comments_and_usage_only() {
    let mut conn = open_in_memory().unwrap();
    let tokens = traded(&mut conn, "T1");
    for (n, author, text) in [
        (1, SESSION, "héllo"),
        (2, "someone", "xx"),
        (3, SESSION, "ab"),
    ] {
        conn.execute(
            "INSERT INTO comments (ticket, n, author, at, text) VALUES ('T1', ?1, ?2, 'now', ?3)",
            params![n, author, text],
        )
        .unwrap();
    }
    assert_eq!(
        session_comments(&conn, &tokens.ticket, &session()).unwrap(),
        (2, 8),
        "two comments of the session, counted in bytes"
    );
    let grant = verify(&conn, &tokens.report_token, at(61))
        .unwrap()
        .unwrap();
    let request = RequestUsage {
        request: "r1".to_owned(),
        model: "m".to_owned(),
        at: at(61),
        input_tokens: 1,
        output_tokens: 1,
        cache_creation_input_tokens: 0,
        cache_read_input_tokens: 0,
    };
    record_usage(&conn, &grant, &[request], at(62)).unwrap();
    assert_eq!(session_usage_rows(&conn, &session()).unwrap(), 1);
}

#[test]
fn progress_is_kept_on_the_work_token_only_and_the_latest_replaces_the_last() {
    let mut conn = open_in_memory().unwrap();
    let tokens = traded(&mut conn, "T1");
    let work = verify(&conn, &tokens.work_token, at(61)).unwrap().unwrap();
    let report = verify(&conn, &tokens.report_token, at(61))
        .unwrap()
        .unwrap();
    assert!(!record_progress(&conn, &report, "check", at(62)).unwrap());
    assert!(record_progress(&conn, &work, "check", at(70)).unwrap());
    assert!(record_progress(&conn, &work, "land", at(80)).unwrap());
    let kept: (Option<String>, Option<String>) = conn
        .query_row(
            "SELECT max(progress_at), max(progress_verb) FROM cloud_tokens WHERE ticket = 'T1'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(kept, (Some(at(80).to_string()), Some("land".to_owned())));
}

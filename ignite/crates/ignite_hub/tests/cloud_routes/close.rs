use super::*;

fn ticket(hubs: &Hubs, id: &str) -> Value {
    send(
        hubs.private(),
        "GET",
        &format!("/pj/api/tickets/{id}?comments=1"),
        Some(&hubs.machine_token),
        b"",
    )
    .json()
}

/// A ticket with nothing to land, such as an audit that passed, is closed by its own cloud
/// session, which frees the worker and ends the work token. Before this route a cloud session
/// could only release such a ticket, and two such releases held the ticket back from the pool.
#[test]
fn a_session_closes_its_own_ticket_and_no_other() {
    let hubs = Hubs::start("close");
    let id = hubs.create("Audit the milestone", None);
    let other = hubs.create("Someone else's", None);
    let tokens = hubs.session(&id);
    let work = Some(tokens.work.as_str());
    let claimed = hubs.cloud("POST", "/claim", work, br#"{"tree":"checkout"}"#);
    assert_eq!(claimed.status, 200, "{}", claimed.text());

    let close = |ticket: &str| {
        json!({ "ticket": ticket, "reason": "The audit passed; nothing to land." }).to_string()
    };
    assert_eq!(hubs.cloud("POST", "/close", work, b"{}").status, 400);
    let refused = hubs.cloud("POST", "/close", work, close(&other).as_bytes());
    assert_eq!(refused.status, 400, "{}", refused.text());
    assert_eq!(ticket(&hubs, &other)["status"], "open");
    assert_eq!(ticket(&hubs, &id)["status"], "in_progress");

    let closed = hubs.cloud("POST", "/close", work, close(&id).as_bytes());
    assert_eq!(closed.status, 200, "{}", closed.text());
    let shown = ticket(&hubs, &id);
    assert_eq!(shown["status"], "closed", "{shown}");
    assert!(
        shown
            .to_string()
            .contains("The audit passed; nothing to land."),
        "{shown}"
    );
    let busy: i64 = hubs
        .db()
        .query_row(
            "SELECT COUNT(*) FROM workers WHERE ticket = ?1",
            [id.as_str()],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(busy, 0, "the worker is freed");
    // Closing the ticket ended the work token.
    assert_eq!(
        hubs.cloud("POST", "/close", work, close(&id).as_bytes())
            .status,
        401
    );
}

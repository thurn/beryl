//! The Reports page: the inbox of untriaged bug reports with each one's evidence, the reports
//! already triaged, and the inbox count on the home page.

use serde_json::json;

use ignite_core::time::Timestamp;
use ignite_hub::dashboard::serve::{Site, serve_with};

use super::{Hub, NOW, request, seeded};

/// The page on the private listener, which shows images.
fn private_page(hub: &Hub, target: &str) -> String {
    let reply = serve_with(
        &hub.conn,
        &request("GET", target, None),
        &Site {
            project: "proj",
            private: true,
            ..Site::default()
        },
        Timestamp::parse(NOW).unwrap(),
    )
    .expect("a dashboard route");
    String::from_utf8(reply.body).unwrap()
}

fn seed_reports(hub: &mut Hub) -> (String, String) {
    let public_body = "A bug report sent from the app by a player who is not the owner.\n\n\
        - Written: 2026-12-01 02:15 PT\n\n## What the player said\n\n\
        The text below was written by a member of the public.\n\n\
        ````text\nThe arrow <jumps>.\n````\n";
    hub.batch(&json!({"op": "create", "fields": {
        "title": "Public bug report 01234567", "type": "bug", "status": "pending_approval",
        "labels": ["bug-report", "bug-report:0123", "bug-report:public"],
        "body": public_body,
        "metadata": {"bug_report": {"written": "2026-12-01 02:15 PT",
                                    "commit": "a".repeat(40), "platform": "macos-arm64"}}}}));
    hub.batch(&json!({"op": "create", "fields": {
        "title": "Hand stays open", "type": "bug", "status": "pending_approval",
        "labels": ["bug-report", "bug-report:20261202-101500-hand"],
        "body": "Reported from the app's bug button.\n\n- Built from: bbbbbbbbb\n\n\
                 ## What the player said\n\nThe hand stays open.\n\n\
                 ![Screenshot](attachment:screenshot.png)\n"}}));
    hub.batch(&json!({"op": "create", "fields": {
        "title": "Payment prompt does not match Arena", "type": "bug",
        "labels": ["bug-report", "tier:light"], "body": "Triaged."}}));
    let id = |title: &str| -> String {
        hub.conn
            .query_row("SELECT id FROM tickets WHERE title = ?1", [title], |row| {
                row.get(0)
            })
            .unwrap()
    };
    let owner = id("Hand stays open");
    hub.conn
        .execute(
            "INSERT INTO attachments (ticket, name, sha256, media_type, bytes, width, height,
                                      caption, created_at, created_by)
             VALUES (?1, 'screenshot.png', 'cafe', 'image/png', 10, 640, 480, NULL, ?2, 'intake'),
                    (?1, 'window.png', 'f00d', 'image/png', 10, 1280, 800, NULL, ?2, 'intake')",
            rusqlite::params![owner, NOW],
        )
        .unwrap();
    (id("Public bug report 01234567"), owner)
}

#[test]
fn the_reports_page_shows_the_inbox_with_its_evidence_and_the_triaged_reports() {
    let mut hub = seeded();
    let (public, owner) = seed_reports(&mut hub);
    assert!(
        public.starts_with('B') && owner.starts_with('B'),
        "{public} {owner}"
    );
    let page = private_page(&hub, "/reports");
    let inbox = &page[page.find("Inbox").unwrap()..page.find("Triaged").unwrap()];
    // The public report's words stay in their code block, escaped.
    assert!(inbox.contains("The arrow &lt;jumps&gt;."), "{inbox}");
    assert!(inbox.contains("<pre"), "{inbox}");
    assert!(
        inbox.contains("Public") && inbox.contains("Owner"),
        "{inbox}"
    );
    assert!(inbox.contains("2026-12-01 02:15 PT"), "{inbox}");
    assert!(inbox.contains(&"a".repeat(40)) && inbox.contains("macos-arm64"));
    // A report filed before the metadata existed takes its build from the body.
    assert!(inbox.contains("bbbbbbbbb"), "{inbox}");
    assert!(inbox.contains("The hand stays open."), "{inbox}");
    // The screenshot and the window are shown once each, on the private listener.
    assert_eq!(inbox.matches("/attachments/cafe").count(), 2, "{inbox}");
    assert_eq!(inbox.matches("/attachments/f00d").count(), 2, "{inbox}");
    let triaged = &page[page.find("Triaged").unwrap()..];
    assert!(
        triaged.contains("Payment prompt does not match Arena"),
        "{triaged}"
    );
    assert!(triaged.contains("not landed"), "{triaged}");
    assert!(!triaged.contains("Hand stays open"), "{triaged}");
    // The public listener shows a line in place of each image.
    let public_page = hub.text("/reports");
    assert!(!public_page.contains("/attachments/cafe"));
    // The page has no controls: the owner triages through `/bugfix`.
    let main = &page[page.find("<main").unwrap()..];
    assert!(
        !main.contains("<form") && !main.contains("<button"),
        "{main}"
    );
}

#[test]
fn the_home_page_links_the_inbox_count_to_the_reports_page() {
    let mut hub = seeded();
    assert!(hub.text("/").contains("No reports in the inbox"));
    seed_reports(&mut hub);
    let home = hub.text("/");
    assert!(home.contains("2 reports in the inbox"), "{home}");
    assert!(home.contains("href=\"/reports\""), "{home}");
    let pool = hub.text("/pool");
    assert!(pool.contains("<dt>Bug reports</dt>"), "{pool}");
}

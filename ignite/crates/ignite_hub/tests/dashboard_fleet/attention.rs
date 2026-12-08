use ignite_core::config::Os;
use ignite_core::ids::MachineId;
use ignite_core::protocol::hub::MachineRegister;
use ignite_core::protocol::machine_state::StorageStuck;
use ignite_core::protocol::tickets::{BatchRequest, Operation, Status, TicketFields};
use ignite_hub::upkeep::{
    clearing::{HOLD_SECONDS, close_cleared},
    filing::Author,
    silent::storage_stuck,
};
use ignite_store::hub::{self, batch, fleet, tickets};

use super::{NOW, Timestamp, page, seeded};

fn attention_section(body: &str) -> &str {
    let start = body.find("id=\"attention\"").expect("an attention section");
    body[start..].split("</section>").next().unwrap()
}

#[test]
fn the_home_page_shows_attention_cards_above_active() {
    let conn = seeded();
    let body = page(&conn, "/");
    let start = body.find("id=\"attention\"").expect("an attention section");
    assert!(start < body.find("id=\"active\"").unwrap());
    assert!(body.find("href=\"#attention\"").unwrap() < body.find("href=\"#active\"").unwrap());
    let section = attention_section(&body);
    assert!(section.contains("<h2 class=\"c-part-title\">Needs a person"));
    assert!(section.contains("<div class=\"c-grid\">"));
    let (_, ticket) = section
        .split_once("<a class=\"c-card\" href=\"/p1\"")
        .expect("a linked attention ticket card");
    let ticket = ticket.split("</a>").next().unwrap();
    assert!(ticket.contains("<h3 class=\"c-card-title\">Choose a vendor</h3>"));
    assert!(ticket.contains("Pick one by Friday"));
    // A person ticket waiting on a live dependency, or under a parked epic, is not shown.
    assert!(!section.contains("href=\"/b1\""));
    assert!(!section.contains("href=\"/pe.1\""));
    assert!(section.contains("class=\"c-card c-card-static\""));
    assert!(section.contains("cygnus is checks-only (set by operator)"));
    assert!(section.contains("The regression in kernel-test"));
    assert!(section.contains("href=\"/r1\""));
    assert!(section.contains("No machine can run"));
    assert!(section.contains("pinned to plan9"));
}

#[test]
fn a_recovered_storage_alert_stays_open_and_reappears_when_the_fault_returns() {
    let mut conn = hub::open_in_memory().unwrap();
    let now = Timestamp::parse(NOW).unwrap();
    let first_fault = now.plus_seconds(-8.0 * HOLD_SECONDS);
    fleet::register(
        &conn,
        &MachineRegister {
            machine: MachineId::new("m-j").unwrap(),
            name: "jarvis".to_owned(),
            os: Os::Macos,
            cores: 12,
            memory_mb: 32_768,
            families: Vec::new(),
            version: "v".to_owned(),
        },
        first_fault,
    )
    .unwrap();
    batch::apply(
        &mut conn,
        &BatchRequest {
            preconditions: Vec::new(),
            ops: vec![Operation::Create {
                fields: TicketFields {
                    title: Some("Choose a vendor".to_owned()),
                    status: Some(Status::Open),
                    labels: Some(vec!["needs:person".to_owned()]),
                    ..TicketFields::default()
                },
                parent: None,
                deps: Vec::new(),
                request_key: None,
            }],
        },
        "operator",
        "m-j",
        first_fault,
    )
    .unwrap();

    let author = Author {
        actor: "ignite-monitor",
        machine: "m-j",
    };
    let report_storage = |conn: &mut rusqlite::Connection, at: Timestamp| {
        let report = StorageStuck {
            host: "jarvis".to_owned(),
            root: "/trees".to_owned(),
            since: at,
        };
        storage_stuck(conn, author, &report, at).unwrap().ticket
    };
    let report_heartbeat = |conn: &rusqlite::Connection, at: Timestamp| {
        conn.execute(
            "UPDATE machines SET last_seen = ?1 WHERE id = 'm-j'",
            [at.to_string()],
        )
        .unwrap();
    };

    let ticket = report_storage(&mut conn, first_fault);
    let first_recovery = first_fault.plus_seconds(60.0);
    report_heartbeat(&conn, first_recovery);
    assert!(close_cleared(&mut conn, first_recovery).unwrap().is_empty());
    assert_eq!(
        close_cleared(&mut conn, first_recovery.plus_seconds(HOLD_SECONDS)).unwrap(),
        std::slice::from_ref(&ticket)
    );

    let fault_returns = now.plus_seconds(-6.0 * HOLD_SECONDS);
    assert_eq!(report_storage(&mut conn, fault_returns), ticket);
    let second_recovery = fault_returns.plus_seconds(60.0);
    report_heartbeat(&conn, second_recovery);
    assert!(
        close_cleared(&mut conn, second_recovery)
            .unwrap()
            .is_empty()
    );
    report_heartbeat(&conn, now.plus_seconds(-60.0));
    assert!(close_cleared(&mut conn, now).unwrap().is_empty());
    assert_eq!(
        tickets::load(&conn, &ticket).unwrap().unwrap().status,
        Status::Open
    );

    let storage_card = format!("<a class=\"c-card\" href=\"/{ticket}\"");
    let body = page(&conn, "/");
    let attention = attention_section(&body);
    assert!(!attention.contains(&storage_card));
    assert!(attention.contains("Choose a vendor"));

    assert_eq!(report_storage(&mut conn, now), ticket);
    let body = page(&conn, "/");
    let attention = attention_section(&body);
    assert!(attention.contains(&storage_card));
    assert!(attention.contains("Choose a vendor"));
}

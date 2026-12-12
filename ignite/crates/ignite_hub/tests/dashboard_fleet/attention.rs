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

use ignite_core::fleet::MachineState;

use super::{Connection, NOW, Timestamp, page, seeded};

/// Gives each of `providers` a positive share, so it takes unpinned work.
pub(super) fn give_share(conn: &mut Connection, providers: &[&str]) {
    let mut proposed = hub::fleet_settings::settings(conn).unwrap();
    for name in providers {
        proposed.providers.insert(
            (*name).to_owned(),
            ignite_core::fleet::ProviderSetting {
                enabled: true,
                share: 100,
                ..proposed.provider(name)
            },
        );
    }
    let version = proposed.version;
    hub::fleet_settings::put(
        conn,
        version,
        proposed,
        "operator",
        Timestamp::parse(NOW).unwrap(),
    )
    .unwrap();
}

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

/// On 2026-12-08 the operator set every provider to share 0, so no worker could start while a
/// regression held `master` back for eight hours. Every machine was active and reporting its
/// CLIs, so the dashboard counted them as able to take the regression and showed nothing.
#[test]
fn a_regression_has_no_worker_when_no_provider_takes_unpinned_work() {
    let mut conn = seeded();
    let now = Timestamp::parse(NOW).unwrap();
    let beat = ignite_core::protocol::hub::Heartbeat {
        booted_at: None,
        tip_activity: None,
        tip_rounds_without_verdict: None,
        tree_volumes: None,
        sample: None,
        capacity: None,
        machine: "m-m".parse().unwrap(),
        version: "abc1234".to_owned(),
        workers: Vec::new(),
        cli_apps: vec!["codex".to_owned()],
        families: None,
    };
    hub::fleet::heartbeat(&mut conn, &beat, now).unwrap();
    hub::fleet_settings::set_machine_state(
        &mut conn,
        "cygnus",
        MachineState::Active,
        "operator",
        now,
    )
    .unwrap();
    let home = page(&conn, "/");
    assert!(home.contains("The regression in kernel-test"), "{home}");
    assert!(
        home.contains(
            "No provider takes new work (each is off, at share 0 or past its usage limit)"
        ),
        "{home}"
    );

    // A share for a provider that no reporting machine has a CLI for starts nobody either.
    give_share(&mut conn, &["claude"]);
    let home = page(&conn, "/");
    assert!(home.contains("The regression in kernel-test"), "{home}");
    assert!(!home.contains("No provider takes new work"), "{home}");

    give_share(&mut conn, &["codex"]);
    let home = page(&conn, "/");
    assert!(!home.contains("The regression in kernel-test"), "{home}");

    // A hold on a window that counts every model stops the provider like a zero share.
    hub::provider_usage::record(
        &conn,
        &ignite_core::fleet::ProviderSample {
            provider: "codex".to_owned(),
            at: now,
            machine: "m-m".parse().unwrap(),
            status: "ok".to_owned(),
            label: Some("Weekly · all models".to_owned()),
            percent_used: Some(100.0),
            resets_at: Some(now.plus_seconds(86_400.0).to_string()),
            note: None,
        },
    )
    .unwrap();
    let home = page(&conn, "/");
    assert!(home.contains("The regression in kernel-test"), "{home}");
}

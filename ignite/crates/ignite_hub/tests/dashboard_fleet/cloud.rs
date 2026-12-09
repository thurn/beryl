use super::*;

use ignite_core::fleet::CloudPolicy;
use ignite_core::protocol::hub::MachineFree;

const CLOUD_CONFIG: &str = r#"
[pool.cloud]
launcher = "fixture"
environment = "env_test"
repository = "https://example.com/repository"
offers = []
launch_tier = "haiku"

[capabilities]
fleet = "the hub's private data"
"#;

const SESSION: &str = "cse_01AbCdEfGhIjKlMnOpQrStUv";

/// One ticket reserved for the cloud, one claimed by a cloud session that has posted, an
/// earlier cloud claim that was released with a `needs:` label, and a refused cloud ask.
fn seed_cloud(conn: &Connection) {
    conn.execute_batch(&format!(
        "INSERT INTO tickets (id, parent, title, type, status, labels, notes, machine, session,
                              claimed_at, created_at, updated_at, created_by, version) VALUES
           ('c1', NULL, 'Reserved for the cloud', 'task', 'open', '[]', '', NULL, NULL, NULL,
            '2026-11-16T00:00:00.000Z', '2026-11-16T00:00:00.000Z', 'x', 1),
           ('c2', NULL, 'Worked in the cloud', 'task', 'in_progress', '[]', '', 'cloud-{SESSION}',
            'cli-cloud', '2026-11-17T11:30:00.000Z', '2026-11-16T00:00:00.000Z',
            '2026-11-16T00:00:00.000Z', 'x', 1),
           ('c3', NULL, 'Needed the hub', 'task', 'open', '[\"needs:fleet\"]', '', NULL, NULL, NULL,
            '2026-11-16T00:00:00.000Z', '2026-11-16T00:00:00.000Z', 'x', 1),
           ('c4', NULL, 'Queued for the cloud', 'task', 'open', '[]', '', NULL, NULL, NULL,
            '2026-11-16T00:00:00.000Z', '2026-11-16T00:00:00.000Z', 'x', 1);
         UPDATE tickets SET tree = 'checkout' WHERE id = 'c2';
         INSERT INTO reservations (ticket, machine, session, expires_at, code)
           VALUES ('c1', 'cloud', 'reservation-1', '2026-11-17T12:05:00.000Z', 'abcd1234');
         INSERT INTO reservations (ticket, machine, session, expires_at, code, manual, waited_for_cap)
           VALUES ('c4', 'cloud', 'reservation-2', '2026-11-17T12:25:00.000Z', 'efgh5678', 1, 1);
         INSERT INTO transcript_lines (machine, session, ticket, turn, line_index, kind, text, stored_at)
           VALUES ('cloud-{SESSION}', 'cli-cloud', 'c2', 1, 0, 'text', 'Reading', '2026-11-17T11:50:00.000Z');
         INSERT INTO history (ticket, seq, actor, at, change) VALUES
           ('c2', 101, 'cli-cloud', '2026-11-17T11:30:00.000Z',
            '{{\"machine\":[null,\"cloud-{SESSION}\"]}}'),
           ('c3', 102, 'cli-cloud-old', '2026-11-16T09:00:00.000Z',
            '{{\"machine\":[null,\"cloud-cse_01ZyXwVuTsRqPoNmLkJiHgFe\"]}}'),
           ('c3', 103, 'cli-cloud-old', '2026-11-16T10:00:00.000Z',
            '{{\"labels\":[[],[\"needs:fleet\"]],\"status\":[\"in_progress\",\"open\"]}}'),
           ('c3', 104, 'cli-cloud-old', '2026-11-16T10:00:00.000Z',
            '{{\"machine\":[\"cloud-cse_01ZyXwVuTsRqPoNmLkJiHgFe\",null]}}');"
    ))
    .unwrap();
    let ask: MachineFree = serde_json::from_value(serde_json::json!({
        "machine": "cloud", "os": "linux", "free_ticket_trees": 0, "free_cores": 4.0,
        "families": ["rust"], "cloud": true,
    }))
    .unwrap();
    hub::machine_asks::record(
        conn,
        &ask,
        Err("the cloud is at its cap: 2 of 2 sessions open"),
        Timestamp::parse("2026-11-17T11:58:00.000Z").unwrap(),
    )
    .unwrap();
}

fn fleet_view(address: SocketAddr) -> FleetView {
    let (status, reply) = browser_request(address, "GET", "/proj/api/fleet", "");
    assert_eq!(status, 200);
    serde_json::from_str(&reply).unwrap()
}

/// The Fleet page at [`NOW`], as the private listener's operator sees it or as the public
/// listener shows it.
fn rendered(conn: &Connection, private: bool) -> String {
    let request = Request {
        method: "GET".to_owned(),
        path: "/fleet".to_owned(),
        query: Vec::new(),
        writer: None,
        body: Vec::new(),
        headers: Vec::new(),
    };
    let site = Site {
        project: "proj",
        private,
        editable: private,
        ..Site::default()
    };
    let response = serve_with(conn, &request, &site, Timestamp::parse(NOW).unwrap()).unwrap();
    assert_eq!(response.status, 200);
    String::from_utf8(response.body).unwrap()
}

fn cloud_section(page: &str) -> &str {
    let start = page.find("data-fleet-cloud").expect("a Cloud section");
    let end = page[start..].find("</section>").unwrap();
    &page[start..start + end]
}

#[test]
fn the_cloud_section_shows_the_policy_sessions_refusal_and_misroutes_and_edits_the_policy() {
    let dir = ignite_core::test_files::temp_dir()
        .join(format!("ignite-fleet-cloud-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let config = Config::parse("ignite.toml", &format!("{FLEET_CONFIG}{CLOUD_CONFIG}")).unwrap();
    let server = HubServer {
        config,
        listen: "127.0.0.1:0".to_owned(),
        database: dir.join("fleet.sqlite"),
        wordmark: None,
    };
    let mut conn = hub::open(&server.database).unwrap();
    seed_cloud(&conn);
    let mut settings = hub::fleet_settings::settings(&conn).unwrap();
    let version = settings.version;
    settings.cloud = Some(CloudPolicy {
        enabled: true,
        max_sessions: 2,
        codex_sessions: 1,
    });
    let hub::fleet_settings::PutOutcome::Stored(settings) = hub::fleet_settings::put(
        &mut conn,
        version,
        settings,
        "operator",
        Timestamp::parse(NOW).unwrap(),
    )
    .unwrap() else {
        panic!("seeding the fleet settings conflicted");
    };
    let private = server.start().unwrap();
    let public = server.start_read_only().unwrap();

    // Rendered at the seeded time, after the private start published `[pool.cloud]`.
    let page = rendered(&conn, true);
    let cloud = cloud_section(&page);
    for expected in [
        r#"aria-label="Cloud enabled" checked>On"#,
        r#"data-fleet-field="max_sessions" aria-label="Cloud session cap" min="0" max="100" step="1" required value="2""#,
        "<dd>2 of 2</dd>",
        r#"data-fleet-field="codex_sessions" aria-label="Codex cloud sessions" min="0" max="100" step="1" required value="1""#,
        "<dd>0 of 1</dd>",
        "5 min old, no post yet",
        "Starting",
        r#"href="https://claude.ai/code/session_01AbCdEfGhIjKlMnOpQrStUv""#,
        "last post 10 min ago",
        "the cloud is at its cap: 2 of 2 sessions open (asked 2 min ago)",
        "50 per 100 claims (1 of 2 released with --needs)",
        "Waiting launches",
        "#1 · ",
        "c4",
        "waiting 5 min",
    ] {
        assert!(cloud.contains(expected), "{expected} in {cloud}");
    }

    let page = rendered(&conn, false);
    let cloud = cloud_section(&page);
    assert!(!cloud.contains("data-fleet-field"), "{cloud}");
    let (status, page) = browser_request(public.address(), "GET", "/fleet", "");
    assert_eq!(status, 200);
    assert!(!cloud_section(&page).contains("data-fleet-field"));
    assert!(
        cloud.contains("<dd>On</dd>") && cloud.contains("<dd>2</dd>"),
        "{cloud}"
    );

    // The page's edit sends the whole settings with the cloud's field changed, as for a
    // provider; the hub stores it and records it in the settings history.
    let mut desired = settings.clone();
    desired.cloud = Some(CloudPolicy {
        enabled: true,
        max_sessions: 0,
        codex_sessions: 2,
    });
    let body = serde_json::to_string(&FleetUpdate {
        version: settings.version,
        settings: desired,
    })
    .unwrap();
    let (status, reply) = browser_request(public.address(), "PUT", "/proj/api/fleet", &body);
    assert_eq!(status, 405, "{reply}");
    let (status, saved) = browser_request(private.address(), "PUT", "/proj/api/fleet", &body);
    assert_eq!(status, 200, "{saved}");
    let view = fleet_view(private.address());
    assert_eq!(view.settings.cloud().max_sessions, 0);
    assert_eq!(view.settings.cloud().codex_sessions, 2);
    assert_eq!(
        view.changes[0].summary,
        "cloud: on, at most 0 sessions, Codex keeps 2 open whether the cloud is on or off"
    );
    assert_partial_cloud_write_keeps_codex_sessions(private.address(), &view.settings);
    // The live hub reads the real clock, by which the reservation has lapsed; the claimed
    // session is still open.
    let view = fleet_view(private.address());
    let sessions = view.cloud.unwrap().sessions;
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].session.as_deref(), Some(SESSION));
    let (_, page) = browser_request(private.address(), "GET", "/fleet", "");
    assert!(page.contains(
        "cloud: on, at most 1 sessions, Codex keeps 2 open whether the cloud is on or off"
    ));

    private.stop();
    public.stop();
    let _ = std::fs::remove_dir_all(dir);
}

fn assert_partial_cloud_write_keeps_codex_sessions(
    address: std::net::SocketAddr,
    current: &ignite_core::fleet::FleetSettings,
) {
    let mut partial = serde_json::to_value(FleetUpdate {
        version: current.version,
        settings: current.clone(),
    })
    .unwrap();
    partial["settings"]["cloud"]
        .as_object_mut()
        .unwrap()
        .remove("codex_sessions");
    partial["settings"]["cloud"]["max_sessions"] = serde_json::json!(1);
    let (status, saved) = browser_request(address, "PUT", "/proj/api/fleet", &partial.to_string());
    assert_eq!(status, 200, "{saved}");
    let view = fleet_view(address);
    assert_eq!(view.settings.cloud().max_sessions, 1);
    assert_eq!(view.settings.cloud().codex_sessions, 2);
}

/// A ticket a cloud session works shows `Cloud` on its home card, where a fleet worker's card
/// names its machine, and the card does not name the session.
#[test]
fn the_home_page_tags_a_ticket_a_cloud_session_works() {
    let conn = hub::open_in_memory().unwrap();
    seed_cloud(&conn);
    conn.execute(
        "UPDATE tickets SET assignee = ?1 WHERE id = 'c2'",
        [SESSION],
    )
    .unwrap();
    let body = page(&conn, "/");
    let tag = r#"data-tip="Running in the cloud" tabindex="0">Cloud</span>"#;
    assert!(body.contains("Worked in the cloud"), "{body}");
    // The in-progress card shows twice, under Active and under All.
    assert_eq!(body.matches(tag).count(), 2, "{body}");
    assert!(!body.contains(SESSION), "{body}");
}

/// A cloud session that holds a ticket links, as its assignee, to the ticket's transcript on the
/// private listener and to its page on claude.ai on both listeners.
#[test]
fn a_cloud_assignee_links_to_its_transcript_and_to_claude() {
    let conn = hub::open_in_memory().unwrap();
    conn.execute(
        "INSERT INTO tickets (id, title, type, status, labels, notes, machine, assignee,
                              created_at, updated_at, created_by, version)
         VALUES ('TCLD1', 'Worked in the cloud', 'task', 'in_progress', '[]', '', ?1, ?2,
                 '2026-11-16T00:00:00.000Z', '2026-11-16T00:00:00.000Z', 'x', 1)",
        [format!("cloud-{SESSION}"), SESSION.to_owned()],
    )
    .unwrap();
    let claude =
        r#"<a href="https://claude.ai/code/session_01AbCdEfGhIjKlMnOpQrStUv">claude.ai</a>"#;
    let transcript = format!(r#"<a href="/TCLD1/session">{SESSION}</a>"#);
    let (status, private) = render(&conn, "/TCLD1", true);
    assert_eq!(status, 200);
    assert!(private.contains(&transcript), "{private}");
    assert!(private.contains(claude), "{private}");
    let public = page(&conn, "/TCLD1");
    assert!(!public.contains(&transcript), "{public}");
    assert!(public.contains(claude), "{public}");
}

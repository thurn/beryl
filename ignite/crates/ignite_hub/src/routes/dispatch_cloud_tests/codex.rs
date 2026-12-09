use super::*;

use ignite_core::protocol::tickets::{BatchRequest, Operation, TicketFields, TicketType};

#[test]
fn maintenance_rounds_require_the_fleet_while_ordinary_refactors_go_to_cloud() {
    for ticket_type in [TicketType::Meta, TicketType::Task] {
        let mut conn = hub_with_cloud();
        add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
        set_cloud_policy(&mut conn, true, 1, 1);

        let scheduled = ticket_type == TicketType::Meta;
        let request = BatchRequest {
            preconditions: Vec::new(),
            ops: vec![Operation::Create {
                fields: TicketFields {
                    title: Some("Repository maintenance round".to_owned()),
                    body: Some("Start with `engine/src/rules.rs`.".to_owned()),
                    labels: Some(vec!["maintenance".to_owned()]),
                    ticket_type: Some(ticket_type),
                    every_hours: scheduled.then_some(Some(4)),
                    cores: Some(Some(1.0)),
                    ..TicketFields::default()
                },
                parent: None,
                deps: Vec::new(),
                request_key: None,
            }],
        };
        let hub::batch::BatchOutcome::Applied(filed) =
            hub::batch::apply(&mut conn, &request, "operator", "", start()).unwrap()
        else {
            panic!("maintenance filing was refused");
        };
        let round = if scheduled {
            let copies = crate::upkeep::schedules::file_due(&mut conn, start()).unwrap();
            assert_eq!(copies.len(), 1);
            copies[0].parse::<TicketId>().unwrap()
        } else {
            filed.results[0].id.clone()
        };

        let claude = ask_offering(&mut conn, &["claude"], at(1.0));
        assert_eq!(refusal(&claude), format!("{round} needs fleet"));
        let codex = ask_offering(&mut conn, &["codex"], at(2.0));
        assert!(codex["ticket"].is_null(), "{codex}");
        assert!(
            hub::fleet::reservation_of(&conn, round.as_str())
                .unwrap()
                .is_none()
        );

        for (now, provider) in [(3.0, "claude"), (4.0, "codex")] {
            let ordinary = ticket(&mut conn, "Refactor rules", &[], "engine/src/rules.rs");
            let offered = ask_offering(&mut conn, &[provider], at(now));
            assert_eq!(offered["ticket"], ordinary.as_str(), "{offered}");
            assert_eq!(offered["machine"], "cloud");
            assert_eq!(offered["provider"], provider);
        }
        let fleet = ask(&mut conn, "m-2", false, at(5.0));
        assert_eq!(fleet["ticket"], round.as_str(), "{fleet}");
        assert_eq!(fleet["machine"], "m-2");
    }
}

#[test]
fn graph_repairs_are_reserved_by_the_fleet_while_both_cloud_providers_take_ordinary_work() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    set_cloud_policy(&mut conn, true, 1, 1);
    file(&mut conn, &[("needs sign-off", &["needs:person"], &[])]);
    let filed = crate::upkeep::Upkeep::new(None)
        .unwrap()
        .pass(&mut conn, start())
        .unwrap()
        .tickets_filed;
    let [repair] = filed.as_slice() else {
        panic!("expected one graph repair, got {filed:?}");
    };
    let after_settle = crate::upkeep::filing::SETTLE_SECONDS + 1.0;

    let claude = ask_offering(&mut conn, &["claude"], at(after_settle));
    assert_eq!(refusal(&claude), format!("{repair} needs fleet"));
    let codex = ask_offering(&mut conn, &["codex"], at(after_settle + 1.0));
    assert!(codex["ticket"].is_null(), "{codex}");
    assert!(hub::fleet::reservation_of(&conn, repair).unwrap().is_none());

    for (offset, provider) in [(2.0, "claude"), (3.0, "codex")] {
        let ordinary = ticket(&mut conn, "rules update", &[], "engine/src/rules.rs");
        let offered = ask_offering(&mut conn, &[provider], at(after_settle + offset));
        assert_eq!(offered["ticket"], ordinary.as_str(), "{offered}");
        assert_eq!(offered["machine"], "cloud");
        assert_eq!(offered["provider"], provider);
    }
    let fleet = ask(&mut conn, "m-2", false, at(after_settle + 4.0));
    assert_eq!(fleet["ticket"], repair.as_str(), "{fleet}");
    assert_eq!(fleet["machine"], "m-2");
}

#[test]
fn codex_sessions_reserves_an_eligible_ticket_independently_of_the_claude_policy() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    // Cloud Claude dispatch is off with cap 0, while codex is on with a positive share.
    let mut settings = hub::fleet_settings::settings(&conn).unwrap();
    let version = settings.version;
    settings.cloud = Some(CloudPolicy {
        enabled: false,
        max_sessions: 0,
        codex_sessions: 1,
    });
    hub::fleet_settings::put(&mut conn, version, settings, "operator", start()).unwrap();

    let ids = file(
        &mut conn,
        &[("engine work", &[], &[]), ("second engine work", &[], &[])],
    );
    let (engine, second) = (ids[0].clone(), ids[1].clone());
    for (id, path) in [
        (&engine, "engine/src/rules.rs"),
        (&second, "engine/src/other.rs"),
    ] {
        conn.execute(
            "UPDATE tickets SET cores = 1, body = ?2 WHERE id = ?1",
            rusqlite::params![id.as_str(), format!("Edit `{path}`.")],
        )
        .unwrap();
    }

    // An ask offering only Claude does not start a Codex session.
    let claude_only = ask_offering(&mut conn, &["claude"], at(1.0));
    assert_eq!(refusal(&claude_only), "the cloud is off");

    // An ask offering Codex reserves the first eligible ticket for codex.
    let reserved = ask_offering(&mut conn, &["codex"], at(2.0));
    assert_eq!(reserved["ticket"], engine.as_str(), "{reserved}");
    assert_eq!(reserved["machine"], "cloud");
    assert_eq!(reserved["provider"], "codex");

    // The launcher's Codex launch path mints a code and registers the thread unchanged.
    let code = reserved["code"].as_str().unwrap();
    let (status, minted) = private_call(
        &mut conn,
        "/cloud/launches",
        &json!({"ticket": engine, "reservation": code, "provider": "codex", "session": THREAD}),
        at(3.0),
    );
    assert_eq!(status, 200, "{minted}");
    assert_eq!(minted["provider"], "codex");
    let (status, registered) = private_call(
        &mut conn,
        "/cloud/sessions",
        &json!({"ticket": engine, "session": THREAD, "tier": "default",
                "routine": "asenvcfg_saved", "started_at": at(4.0)}),
        at(4.0),
    );
    assert_eq!(status, 200, "{registered}");

    // With one Codex session open and codex_sessions = 1, nothing more is reserved for codex,
    // and Claude dispatch is unaffected once turned on.
    let at_cap = ask_offering(&mut conn, &["codex"], at(5.0));
    assert_eq!(refusal(&at_cap), "the cloud is off");

    set_cloud_policy(&mut conn, true, 1, 1);
    let claude = ask_offering(&mut conn, &["codex", "claude"], at(6.0));
    assert_eq!(claude["ticket"], second.as_str(), "{claude}");
    assert_eq!(claude["provider"], "claude");

    let status = crate::routes::dispatch::cloud_status(&conn, at(7.0))
        .unwrap()
        .unwrap();
    assert_eq!(status.sessions.len(), 2);
}

#[test]
fn codex_dispatch_prefers_provider_codex_pins_and_skips_other_provider_pins() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    set_cloud_policy(&mut conn, false, 0, 1);

    let claude_only = ticket(
        &mut conn,
        "claude pinned",
        &["provider:claude"],
        "engine/src/a.rs",
    );
    let unpinned = ticket(&mut conn, "unpinned work", &[], "engine/src/b.rs");
    let codex_pinned = ticket(
        &mut conn,
        "codex pinned",
        &["provider:codex"],
        "engine/src/c.rs",
    );

    // `provider:codex` comes before unpinned, even though unpinned was filed earlier.
    let first = ask_offering(&mut conn, &["codex"], at(1.0));
    assert_eq!(first["ticket"], codex_pinned.as_str(), "{first}");
    assert_eq!(first["provider"], "codex");

    // Raise codex_sessions to 2: unpinned is chosen next; `provider:claude` is never chosen.
    set_cloud_policy(&mut conn, false, 0, 2);
    let second = ask_offering(&mut conn, &["codex"], at(2.0));
    assert_eq!(second["ticket"], unpinned.as_str(), "{second}");
    assert_eq!(second["provider"], "codex");

    set_cloud_policy(&mut conn, false, 0, 3);
    let third = ask_offering(&mut conn, &["codex"], at(3.0));
    assert!(third["ticket"].is_null(), "{third}");
    assert_ne!(third["ticket"], claude_only.as_str());
}

#[test]
fn a_ticket_released_by_a_codex_session_in_the_last_24_hours_goes_to_the_back() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    set_cloud_policy(&mut conn, false, 0, 1);

    let ids = file(
        &mut conn,
        &[("failing ticket", &[], &[]), ("healthy ticket", &[], &[])],
    );
    let (failing, healthy) = (ids[0].clone(), ids[1].clone());
    for (id, path) in [(&failing, "engine/src/a.rs"), (&healthy, "engine/src/b.rs")] {
        conn.execute(
            "UPDATE tickets SET cores = 1, body = ?2 WHERE id = ?1",
            rusqlite::params![id.as_str(), format!("Edit `{path}`.")],
        )
        .unwrap();
    }

    // Reserve, launch, register (claims `cloud-<THREAD>`), and release `failing`.
    let first = ask_offering(&mut conn, &["codex"], at(1.0));
    assert_eq!(first["ticket"], failing.as_str(), "{first}");
    let code = first["code"].as_str().unwrap();
    let (status, _) = private_call(
        &mut conn,
        "/cloud/launches",
        &json!({"ticket": failing, "reservation": code, "provider": "codex", "session": THREAD}),
        at(2.0),
    );
    assert_eq!(status, 200);
    let (status, _) = private_call(
        &mut conn,
        "/cloud/sessions",
        &json!({"ticket": failing, "session": THREAD, "tier": "default",
                "routine": "asenvcfg_saved", "started_at": at(3.0)}),
        at(3.0),
    );
    assert_eq!(status, 200);
    let (status, _) = private_call(
        &mut conn,
        "/cloud/sessions/release",
        &json!({"ticket": failing, "session": THREAD, "reason": "turn failed"}),
        at(10.0),
    );
    assert_eq!(status, 200);

    // Within 24 hours, `failing` goes to the back so `healthy` is chosen instead.
    let next = ask_offering(&mut conn, &["codex"], at(20.0));
    assert_eq!(next["ticket"], healthy.as_str(), "{next}");
    assert_eq!(next["provider"], "codex");
}

#[test]
fn preclaim_codex_releases_back_off_exponentially_and_recover_after_cooldown() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    set_cloud_policy(&mut conn, false, 0, 1);

    let solo = ticket(&mut conn, "solo engine work", &[], "engine/src/solo.rs");
    let threads = [
        "0199a1b2-c3d4-7e5f-8a9b-000000000001",
        "0199a1b2-c3d4-7e5f-8a9b-000000000002",
        "0199a1b2-c3d4-7e5f-8a9b-000000000003",
        "0199a1b2-c3d4-7e5f-8a9b-000000000004",
        "0199a1b2-c3d4-7e5f-8a9b-000000000005",
    ];
    let expected_cooldowns = [
        5.0 * 60.0,
        15.0 * 60.0,
        30.0 * 60.0,
        60.0 * 60.0,
        60.0 * 60.0,
    ];

    let mut now = 10.0;
    for (index, (thread, cooldown)) in threads.into_iter().zip(expected_cooldowns).enumerate() {
        let reserved = ask_offering(&mut conn, &["codex"], at(now));
        assert_eq!(
            reserved["ticket"],
            solo.as_str(),
            "attempt {index}: {reserved}"
        );
        let code = reserved["code"].as_str().unwrap();

        let (status, _) = private_call(
            &mut conn,
            "/cloud/launches",
            &json!({"ticket": solo, "reservation": code, "provider": "codex", "session": thread}),
            at(now + 1.0),
        );
        assert_eq!(status, 200);

        // Cover both pre-claim paths: releasing while still only reserved (attempt 0) and
        // releasing after `/cloud/sessions` claimed the ticket without `ignite start`.
        if index > 0 {
            let (status, _) = private_call(
                &mut conn,
                "/cloud/sessions",
                &json!({"ticket": solo, "session": thread, "tier": "default",
                        "routine": "asenvcfg_saved", "started_at": at(now + 2.0)}),
                at(now + 2.0),
            );
            assert_eq!(status, 200);
        }

        let released_at = now + 5.0;
        let (status, reply) = private_call(
            &mut conn,
            "/cloud/sessions/release",
            &json!({"ticket": solo, "session": thread, "reservation_only": true,
                    "reason": format!("the Codex thread {thread} finished its turn before claiming {solo}")}),
            at(released_at),
        );
        assert_eq!((status, reply), (200, json!({"released": true})));

        // Still backed off 1 second before the cooldown expires.
        let during = ask_offering(&mut conn, &["codex"], at(released_at + cooldown - 1.0));
        assert!(
            during["ticket"].is_null(),
            "attempt {index} should still be in {cooldown}s cooldown: {during}"
        );

        // Ready again once the cooldown expires.
        now = released_at + cooldown;
    }

    let recovered = ask_offering(&mut conn, &["codex"], at(now));
    assert_eq!(recovered["ticket"], solo.as_str(), "{recovered}");
    assert_eq!(recovered["provider"], "codex");
}

#[test]
fn manual_codex_launch_bypasses_preclaim_backoff() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    set_cloud_policy(&mut conn, false, 1, 1);

    let solo = ticket(&mut conn, "solo engine work", &[], "engine/src/solo.rs");
    let reserved = ask_offering(&mut conn, &["codex"], at(1.0));
    assert_eq!(reserved["ticket"], solo.as_str(), "{reserved}");
    let code = reserved["code"].as_str().unwrap();

    let (status, _) = private_call(
        &mut conn,
        "/cloud/launches",
        &json!({"ticket": solo, "reservation": code, "provider": "codex", "session": THREAD}),
        at(2.0),
    );
    assert_eq!(status, 200);
    let (status, _) = private_call(
        &mut conn,
        "/cloud/sessions/release",
        &json!({"ticket": solo, "session": THREAD, "reservation_only": true,
                "reason": "finished before claiming"}),
        at(10.0),
    );
    assert_eq!(status, 200);

    // Auto-dispatch skips the ticket during its 5-minute cooldown.
    let auto = ask_offering(&mut conn, &["codex"], at(60.0));
    assert!(auto["ticket"].is_null(), "{auto}");

    // Manual `ignite fleet cloud launch <ticket> --provider codex` still reserves and dispatches it.
    let (status, reply) = private_call(
        &mut conn,
        "/fleet/cloud/launch",
        &json!({"ticket": solo, "provider": "codex"}),
        at(61.0),
    );
    assert_eq!(status, 200, "{reply}");
    let manual = ask_offering(&mut conn, &["codex"], at(62.0));
    assert_eq!(manual["ticket"], solo.as_str(), "{manual}");
    assert_eq!(manual["provider"], "codex");
}

#[test]
fn claimed_codex_release_does_not_trigger_preclaim_backoff() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    set_cloud_policy(&mut conn, false, 0, 1);

    let solo = ticket(&mut conn, "solo engine work", &[], "engine/src/solo.rs");
    let reserved = ask_offering(&mut conn, &["codex"], at(1.0));
    assert_eq!(reserved["ticket"], solo.as_str(), "{reserved}");
    let code = reserved["code"].as_str().unwrap();

    let (status, minted) = private_call(
        &mut conn,
        "/cloud/launches",
        &json!({"ticket": solo, "reservation": code, "provider": "codex", "session": THREAD}),
        at(2.0),
    );
    assert_eq!(status, 200, "{minted}");
    let (status, _) = private_call(
        &mut conn,
        "/cloud/sessions",
        &json!({"ticket": solo, "session": THREAD, "tier": "default",
                "routine": "asenvcfg_saved", "started_at": at(3.0)}),
        at(3.0),
    );
    assert_eq!(status, 200);

    // Exchange the code as `ignite start` does so the session counts as claimed.
    let exchange_code = minted["code"].as_str().unwrap();
    let traded = hub::cloud_tokens::exchange(&mut conn, exchange_code, at(4.0)).unwrap();
    assert!(traded.is_some());

    let (status, _) = private_call(
        &mut conn,
        "/cloud/sessions/release",
        &json!({"ticket": solo, "session": THREAD, "reason": "turn failed after claim"}),
        at(10.0),
    );
    assert_eq!(status, 200);

    // Because the session traded its code before releasing, it is not subject to pre-claim backoff.
    let next = ask_offering(&mut conn, &["codex"], at(20.0));
    assert_eq!(next["ticket"], solo.as_str(), "{next}");
    assert_eq!(next["provider"], "codex");
}

/// A weekly usage sample that holds codex until `resets` seconds after the test's start.
fn hold_codex(conn: &Connection, resets: f64) {
    hub::provider_usage::record(
        conn,
        &ignite_core::fleet::ProviderSample {
            provider: "codex".to_owned(),
            at: at(0.5),
            machine: "m-1".parse().unwrap(),
            status: "ok".to_owned(),
            label: Some("Weekly · all models".to_owned()),
            percent_used: Some(100.0),
            resets_at: Some(at(resets).to_string()),
            note: None,
        },
    )
    .unwrap();
}

/// Files an unpinned and a `provider:codex` ticket, and returns them in that order.
fn unpinned_and_pinned(conn: &mut Connection) -> (TicketId, TicketId) {
    let unpinned = ticket(conn, "unpinned work", &[], "engine/src/a.rs");
    let pinned = ticket(conn, "codex pinned", &["provider:codex"], "engine/src/b.rs");
    (unpinned, pinned)
}

#[test]
fn codex_at_share_zero_takes_only_tickets_pinned_to_it() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    set_cloud_policy(&mut conn, false, 0, 2);
    set_codex(&mut conn, true, 0);
    let (unpinned, pinned) = unpinned_and_pinned(&mut conn);

    let first = ask_offering(&mut conn, &["codex"], at(1.0));
    assert_eq!(first["ticket"], pinned.as_str(), "{first}");
    assert_eq!(first["provider"], "codex");

    // The unpinned ticket stays unreserved, and the refusal names codex, not the cloud switch.
    let second = ask_offering(&mut conn, &["codex"], at(2.0));
    assert!(second["ticket"].is_null(), "{second}");
    assert_eq!(refusal(&second), "codex is pinned only (share 0)");
    assert!(
        hub::fleet::reservation_of(&conn, unpinned.as_str())
            .unwrap()
            .is_none()
    );
}

#[test]
fn codex_switched_off_takes_no_ticket_even_when_pinned() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    set_cloud_policy(&mut conn, false, 0, 2);
    set_codex(&mut conn, false, 5);
    unpinned_and_pinned(&mut conn);

    let reply = ask_offering(&mut conn, &["codex"], at(1.0));
    assert!(reply["ticket"].is_null(), "{reply}");
    assert_eq!(refusal(&reply), "codex is off");
}

#[test]
fn a_codex_usage_hold_stops_codex_dispatch_until_its_reset_time_passes() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    set_cloud_policy(&mut conn, false, 0, 2);
    let solo = ticket(&mut conn, "solo engine work", &[], "engine/src/solo.rs");
    hold_codex(&conn, 100.0);

    let held = ask_offering(&mut conn, &["codex"], at(1.0));
    assert!(held["ticket"].is_null(), "{held}");
    assert!(
        refusal(&held).starts_with("codex is on a usage hold"),
        "{held}"
    );

    let resumed = ask_offering(&mut conn, &["codex"], at(101.0));
    assert_eq!(resumed["ticket"], solo.as_str(), "{resumed}");
    assert_eq!(resumed["provider"], "codex");
}

#[test]
fn reserve_codex_refuses_when_the_share_drops_or_a_hold_appears_after_the_ask() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    set_cloud_policy(&mut conn, false, 0, 3);
    let (unpinned, pinned) = unpinned_and_pinned(&mut conn);
    let reserve = |conn: &Connection, ticket: &TicketId| {
        super::super::machines::cloud::reserve_codex(conn, ticket, at(1.0)).unwrap()
    };

    // The share drops to 0 after the ask chose the unpinned ticket: it is refused, and a
    // pinned ticket is still taken.
    set_codex(&mut conn, true, 0);
    assert!(reserve(&conn, &unpinned).is_none());
    assert!(reserve(&conn, &pinned).is_some());

    // The switch goes off: even a pinned ticket is refused.
    set_codex(&mut conn, false, 1);
    assert!(reserve(&conn, &unpinned).is_none());

    // A hold appears: nothing is reserved. Once it is gone, the ticket is.
    set_codex(&mut conn, true, 1);
    hold_codex(&conn, 100.0);
    assert!(reserve(&conn, &unpinned).is_none());
    assert!(
        super::super::machines::cloud::reserve_codex(&conn, &unpinned, at(101.0))
            .unwrap()
            .is_some()
    );
}

#[test]
fn a_codex_refusal_never_blocks_claude_cloud_dispatch() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    set_cloud_policy(&mut conn, true, 1, 1);
    set_codex(&mut conn, true, 0);
    hold_codex(&conn, 100.0);
    let solo = ticket(&mut conn, "solo engine work", &[], "engine/src/solo.rs");

    let reply = ask_offering(&mut conn, &["codex", "claude"], at(1.0));
    assert_eq!(reply["ticket"], solo.as_str(), "{reply}");
    assert_eq!(reply["provider"], "claude");
}

#[test]
fn manual_codex_launch_bypasses_the_codex_share_and_usage_hold() {
    let mut conn = hub_with_cloud();
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    set_cloud_policy(&mut conn, false, 1, 0);
    set_codex(&mut conn, true, 0);
    hold_codex(&conn, 100.0);
    let solo = ticket(&mut conn, "solo engine work", &[], "engine/src/solo.rs");

    let auto = ask_offering(&mut conn, &["codex"], at(1.0));
    assert!(auto["ticket"].is_null(), "{auto}");

    let (status, reply) = private_call(
        &mut conn,
        "/fleet/cloud/launch",
        &json!({"ticket": solo, "provider": "codex"}),
        at(2.0),
    );
    assert_eq!(status, 200, "{reply}");
    let manual = ask_offering(&mut conn, &["codex"], at(3.0));
    assert_eq!(manual["ticket"], solo.as_str(), "{manual}");
    assert_eq!(manual["provider"], "codex");
}

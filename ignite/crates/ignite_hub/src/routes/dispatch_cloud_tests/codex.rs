use super::*;

#[test]
fn codex_sessions_reserves_an_eligible_ticket_independently_of_claude_policy_and_provider_share() {
    let mut conn = hub_with_cloud();
    add_codex(&conn, ignite_core::config::CODEX_CLIENT_VERSION);
    // Cloud Claude dispatch is off with cap 0, and codex's fleet CLI share is 0 ("pinned only").
    let mut settings = hub::fleet_settings::settings(&conn).unwrap();
    let version = settings.version;
    settings
        .providers
        .entry("codex".to_owned())
        .or_default()
        .share = 0;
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
    add_codex(&conn, ignite_core::config::CODEX_CLIENT_VERSION);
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
    add_codex(&conn, ignite_core::config::CODEX_CLIENT_VERSION);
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

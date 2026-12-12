use std::path::PathBuf;

use rusqlite::Connection;
use serde_json::{Value, json};

use ignite_core::dispatch_pressure::DispatchPressure;
use ignite_core::ids::TicketId;
use ignite_core::manifest::Manifest;
use ignite_core::time::Timestamp;
use ignite_store::hub::placement_deferrals;

use super::super::placement_tests::{capacity, record};
use super::super::tests::{at, file, free, open, post, start};
use super::publish;

fn declare(conn: &Connection, platforms: &str) {
    let manifest = format!(
        r#"
[family.native]
kind = "regression"
adapter = "jsonl"
platforms = {platforms}
list = "list"
run = "run"
inputs = ["engine/src/**"]

[family.probe]
kind = "exploration"
adapter = "jsonl"
platforms = "any"
list = "list"
run = "run"
next = "next"
inputs = ["engine/src/**"]
"#
    );
    let manifest = Manifest::from_files(&[(PathBuf::from("engine.toml"), manifest)]).unwrap();
    publish(conn, &manifest).unwrap();
}

fn register(conn: &mut Connection, machine: &str, os: &str, families: &[&str]) {
    let body = json!({
        "machine": machine, "name": machine, "os": os, "families": families,
        "cores": 20, "memory_mb": 16384, "version": "v",
    });
    assert_eq!(post(conn, "/machines/register", &body, start()).0, 200);
}

fn heartbeat(conn: &mut Connection, machine: &str, families: &[&str]) {
    let body = json!({
        "machine": machine, "families": families, "version": "v",
        "workers": [], "cli_apps": ["claude"],
    });
    assert_eq!(post(conn, "/machines/heartbeat", &body, start()).0, 200);
}

fn ticket(conn: &mut Connection) -> TicketId {
    let ticket = file(conn, &[("change the engine", &[], &[])]).remove(0);
    conn.execute(
        "UPDATE tickets SET acceptance = 'Exercise `engine/src/new.rs`.' WHERE id = ?1",
        [ticket.as_str()],
    )
    .unwrap();
    ticket
}

fn ask(conn: &mut Connection, free: &Value, now: Timestamp) -> Value {
    let (status, reply) = post(conn, "/next", free, now);
    assert_eq!(status, 200, "{reply}");
    reply
}

#[test]
fn ordinary_dispatch_uses_the_registered_family_list_and_the_reviewed_inputs() {
    let mut conn = open();
    declare(&conn, "\"any\"");
    register(&mut conn, "m-1", "macos", &["portable"]);
    let ticket = ticket(&mut conn);
    let mut request = free("m-1", &["local_a"]);
    request["explain"] = json!(true);
    request["families"] = json!(["native"]);
    let refused = ask(&mut conn, &request, at(1.0));
    assert!(
        refused["nothing"]
            .as_str()
            .unwrap()
            .contains("check families")
    );

    heartbeat(&mut conn, "m-1", &["native"]);
    request["families"] = json!(["portable"]);
    let reserved = ask(&mut conn, &request, at(2.0));
    assert_eq!(reserved["ticket"], ticket.as_str(), "{reserved}");
}

#[test]
fn a_family_platform_applies_even_on_a_machine_with_an_unrestricted_family_list() {
    let mut conn = open();
    declare(&conn, "[\"macos\"]");
    register(&mut conn, "m-win", "windows", &[]);
    register(&mut conn, "m-mac", "macos", &[]);
    let ticket = ticket(&mut conn);

    let mut windows = free("m-win", &["local_a"]);
    windows["os"] = json!("windows");
    assert_eq!(ask(&mut conn, &windows, at(1.0)), Value::Null);

    let mac = ask(&mut conn, &free("m-mac", &["local_b"]), at(2.0));
    assert_eq!(mac["ticket"], ticket.as_str(), "{mac}");
}

/// Cygnus, the Linux machine, sat idle with three tickets pinned to it because each named an
/// input of a family that runs only on macOS and Windows, so no machine could ever take them.
#[test]
fn a_ticket_pinned_to_a_machine_needs_only_the_families_its_system_runs() {
    for (labels, taken) in [(&[][..], false), (&["machine:m-linux"][..], true)] {
        let mut conn = open();
        declare(&conn, "[\"macos\", \"windows\"]");
        register(&mut conn, "m-linux", "linux", &[]);
        let ticket = file(&mut conn, &[("calibrate on Linux", labels, &[])]).remove(0);
        conn.execute(
            "UPDATE tickets SET acceptance = 'Exercise `engine/src/new.rs`.' WHERE id = ?1",
            [ticket.as_str()],
        )
        .unwrap();
        let mut linux = free("m-linux", &["local_a"]);
        linux["os"] = json!("linux");
        let reply = ask(&mut conn, &linux, at(1.0));
        if taken {
            assert_eq!(reply["ticket"], ticket.as_str(), "{reply}");
        } else {
            assert_eq!(reply, Value::Null);
        }
    }
}

/// Multivac never took the ticket that adds its count-gate calibration: the ticket is pinned to
/// multivac and names an input of the `counts` family, which a machine reports only once it is
/// calibrated, so the one machine that could take it lacked a family it required.
#[test]
fn a_ticket_pinned_to_a_machine_needs_only_the_families_that_machine_reports() {
    for (labels, taken) in [(&[][..], false), (&["machine:m-mac"][..], true)] {
        let mut conn = open();
        declare(&conn, "\"any\"");
        register(&mut conn, "m-mac", "macos", &["probe"]);
        let ticket = file(&mut conn, &[("calibrate this machine", labels, &[])]).remove(0);
        conn.execute(
            "UPDATE tickets SET acceptance = 'Exercise `engine/src/new.rs`.' WHERE id = ?1",
            [ticket.as_str()],
        )
        .unwrap();
        let reply = ask(&mut conn, &free("m-mac", &["local_a"]), at(1.0));
        if taken {
            assert_eq!(reply["ticket"], ticket.as_str(), "{reply}");
        } else {
            assert_eq!(reply, Value::Null);
        }
    }
}

#[test]
fn narrow_dispatch_paths_reserve_mac_workers_for_ios_work() {
    let manifest = Manifest::from_files(&[(
        PathBuf::from("mobile.toml"),
        r#"
[family.simulator]
kind = "regression"
adapter = "jsonl"
platforms = ["macos"]
list = "list"
run = "run"
inputs = ["engine/crates/**", "client/**"]
dispatch_paths = ["client/crates/native/ios/**"]

[family.portable]
kind = "regression"
adapter = "jsonl"
platforms = ["macos", "windows"]
list = "list"
run = "run"
inputs = ["engine/crates/**", "client/**"]
"#
        .to_owned(),
    )])
    .unwrap();
    let engine = "engine/crates/kernel/src/lib.rs";
    for (path, needs_os, regression, windows_can_take) in [
        (engine, None, false, true),
        (
            "client/crates/native/android/app/build.gradle.kts",
            None,
            false,
            true,
        ),
        ("client/crates/native/ios/project.yml", None, false, false),
        (engine, Some("macos"), false, false),
        (engine, None, true, false),
    ] {
        let mut conn = open();
        publish(&conn, &manifest).unwrap();
        register(&mut conn, "m-win", "windows", &["portable"]);
        register(&mut conn, "m-mac", "macos", &["portable", "simulator"]);
        let ticket = file(&mut conn, &[("change the client", &[], &[])]).remove(0);
        conn.execute(
            "UPDATE tickets SET acceptance = ?1, needs_os = ?2 WHERE id = ?3",
            (format!("Exercise `{path}`."), needs_os, ticket.as_str()),
        )
        .unwrap();
        if regression {
            conn.execute(
                "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
                 VALUES ('simulator:build', ?1, 'b1', 'a1', 'open')",
                [ticket.as_str()],
            )
            .unwrap();
        }

        let mut windows = free("m-win", &["local_a"]);
        windows["os"] = json!("windows");
        let reply = ask(&mut conn, &windows, at(1.0));
        if windows_can_take {
            assert_eq!(reply["ticket"], ticket.as_str(), "{path}: {reply}");
        } else {
            assert_eq!(reply, Value::Null, "{path}, {needs_os:?}, {regression}");
            let mac = ask(&mut conn, &free("m-mac", &["local_b"]), at(2.0));
            assert_eq!(mac["ticket"], ticket.as_str(), "{path}: {mac}");
        }
    }
}

#[test]
fn a_linux_worker_can_take_shared_client_work_that_invalidates_the_desktop_swap_check() {
    let manifest = Manifest::from_files(&[(
        PathBuf::from("desktop.toml"),
        r#"
[family.native-swap]
kind = "regression"
adapter = "jsonl"
platforms = ["macos", "windows"]
list = "list"
run = "run"
inputs = ["client/**", "engine/**"]
dispatch_paths = ["client/desktop/**"]
"#
        .to_owned(),
    )])
    .unwrap();
    for (path, linux_can_take) in [
        ("client/scene/src/prompt.rs", true),
        ("client/desktop/src/swap.rs", false),
    ] {
        let mut conn = open();
        publish(&conn, &manifest).unwrap();
        register(&mut conn, "m-linux", "linux", &["portable"]);
        register(&mut conn, "m-mac", "macos", &["portable", "native-swap"]);
        let ticket = file(&mut conn, &[("change the client", &[], &[])]).remove(0);
        conn.execute(
            "UPDATE tickets SET acceptance = ?1 WHERE id = ?2",
            (format!("Exercise `{path}`."), ticket.as_str()),
        )
        .unwrap();
        let mut linux = free("m-linux", &[]);
        linux["os"] = json!("linux");
        linux["room"] = json!({"start": 1, "providers": [{"name": "claude", "tiers": []}]});
        linux["explain"] = json!(true);
        let reply = ask(&mut conn, &linux, at(1.0));
        if linux_can_take {
            assert_eq!(reply["ticket"], ticket.as_str(), "{reply}");
        } else {
            assert_eq!(
                reply["nothing"],
                format!("{ticket} needs check families this machine cannot run: native-swap")
            );
            let mac = ask(&mut conn, &free("m-mac", &["local_a"]), at(2.0));
            assert_eq!(mac["ticket"], ticket.as_str(), "{mac}");
        }
    }
}

#[test]
fn platform_exclusive_package_families_do_not_both_claim_shared_desktop_inputs() {
    // Mirrors the two packaging families: both hash the shared host and harness as inputs,
    // but only their own packers and tools are dispatch paths.
    let manifest = Manifest::from_files(&[(
        PathBuf::from("package.toml"),
        r#"
[family.mac-package]
kind = "regression"
adapter = "jsonl"
platforms = ["macos"]
list = "list"
run = "run"
inputs = ["client/**", "tools/**"]
dispatch_paths = ["tools/publish/pack_macos.py"]

[family.win-package]
kind = "regression"
adapter = "jsonl"
platforms = ["linux"]
list = "list"
run = "run"
inputs = ["client/**", "tools/**"]
dispatch_paths = ["tools/publish/pack_windows.py", "tools/windows_cross.py"]
"#
        .to_owned(),
    )])
    .unwrap();
    // (named paths, macOS can take it, Linux can take it)
    let cases: [(&[&str], bool, bool); 4] = [
        (&["client/crates/desktop/src/main.rs"], true, true),
        (&["tools/client/package_check.py"], true, true),
        (
            &[
                "client/crates/desktop/src/main.rs",
                "tools/windows_cross.py",
            ],
            false,
            true,
        ),
        (&["tools/publish/pack_macos.py"], true, false),
    ];
    for (paths, mac_can_take, linux_can_take) in cases {
        for (machine, os, families, can_take) in [
            ("m-mac", "macos", ["mac-package"], mac_can_take),
            ("m-linux", "linux", ["win-package"], linux_can_take),
        ] {
            let mut conn = open();
            publish(&conn, &manifest).unwrap();
            register(&mut conn, machine, os, &families);
            let ticket = file(&mut conn, &[("change the desktop", &[], &[])]).remove(0);
            let named: Vec<String> = paths.iter().map(|path| format!("`{path}`")).collect();
            conn.execute(
                "UPDATE tickets SET acceptance = ?1 WHERE id = ?2",
                (
                    format!("Exercise {}.", named.join(" and ")),
                    ticket.as_str(),
                ),
            )
            .unwrap();
            let mut asker = free(machine, &["local_a"]);
            asker["os"] = json!(os);
            let reply = ask(&mut conn, &asker, at(1.0));
            if can_take {
                assert_eq!(
                    reply["ticket"],
                    ticket.as_str(),
                    "{paths:?} on {os}: {reply}"
                );
            } else {
                assert_eq!(reply, Value::Null, "{paths:?} on {os}");
            }
        }
    }
}

#[test]
fn a_warm_machine_without_the_family_cannot_defer_a_suitable_asker() {
    let mut conn = open();
    declare(&conn, "\"any\"");
    register(&mut conn, "m-1", "macos", &["native"]);
    register(&mut conn, "m-2", "macos", &["portable"]);
    let ticket = ticket(&mut conn);
    record(&conn, "m-2", &capacity(true), start());

    let mut cold = free("m-1", &[]);
    cold["room"] = json!({"start": 2, "providers": [{"name": "claude", "tiers": ["sonnet"]}]});
    cold["pressure"] = json!(DispatchPressure {
        build_slots: 6,
        build_slots_free: 6,
        outputs: capacity(false).outputs,
        ..DispatchPressure::default()
    });
    let reserved = ask(&mut conn, &cold, at(1.0));
    assert_eq!(reserved["ticket"], ticket.as_str(), "{reserved}");
    assert_eq!(placement_deferrals::first(&conn, &ticket).unwrap(), None);
}

#[test]
fn only_a_suitable_active_machine_blocks_checks_only_fallback() {
    let mut conn = open();
    declare(&conn, "\"any\"");
    register(&mut conn, "m-1", "macos", &["native"]);
    register(&mut conn, "m-2", "macos", &["portable"]);
    heartbeat(&mut conn, "m-1", &["native"]);
    assert_eq!(
        post(
            &mut conn,
            "/pause",
            &json!({"machine": "m-2", "paused": true}),
            start()
        )
        .0,
        200
    );
    let ticket = file(&mut conn, &[("repair a failing check", &[], &[])]).remove(0);
    conn.execute(
        "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
         VALUES ('native:example', ?1, 'b1', 'a1', 'open')",
        [ticket.as_str()],
    )
    .unwrap();
    let request = free("m-2", &["local_a"]);

    heartbeat(&mut conn, "m-2", &["native"]);
    assert_eq!(ask(&mut conn, &request, at(1.0)), Value::Null);

    heartbeat(&mut conn, "m-1", &["portable"]);
    heartbeat(&mut conn, "m-2", &["portable"]);
    assert_eq!(ask(&mut conn, &request, at(2.0)), Value::Null);

    heartbeat(&mut conn, "m-2", &["native"]);
    let reserved = ask(&mut conn, &request, at(3.0));
    assert_eq!(reserved["ticket"], ticket.as_str(), "{reserved}");
    assert_eq!(reserved["master_blocker"], true);
}

#[test]
fn a_flaky_check_repair_requires_its_family_without_a_named_source_path() {
    let mut conn = open();
    let manifest = r#"
[family.rust]
kind = "regression"
adapter = "jsonl"
platforms = "any"
list = "list"
run = "run"
inputs = ["engine/**"]

[family.client-test]
kind = "regression"
adapter = "jsonl"
platforms = "any"
list = "list"
run = "run"
inputs = ["client/**"]
"#;
    let manifest =
        Manifest::from_files(&[(PathBuf::from("checks.toml"), manifest.to_owned())]).unwrap();
    publish(&conn, &manifest).unwrap();
    register(&mut conn, "m-1", "linux", &["rust"]);

    let flaky = file(
        &mut conn,
        &[(
            "Always-set checks flake in client-test",
            &["flaky", "check:client-test"],
            &[],
        )],
    )
    .remove(0);
    let metadata = json!({
        "ignite_fault": {"category": "flaky-always", "subject": "client-test", "platform": ""},
        "ignite_checks": ["client-test:close::leaves_no_threads"],
    });
    conn.execute(
        "UPDATE tickets SET body = 'Fix the flaky close check.', metadata = ?2 WHERE id = ?1",
        rusqlite::params![flaky.as_str(), metadata.to_string()],
    )
    .unwrap();

    let mut request = free("m-1", &["local_a"]);
    request["os"] = json!("linux");
    request["explain"] = json!(true);
    let refused = ask(&mut conn, &request, at(1.0));
    let reason = refused["nothing"].as_str().unwrap_or_default();
    assert!(
        reason.contains("client-test"),
        "expected refusal to name client-test, got: {refused}"
    );

    heartbeat(&mut conn, "m-1", &["rust", "client-test"]);
    let reserved = ask(&mut conn, &request, at(2.0));
    assert_eq!(reserved["ticket"], flaky.as_str(), "{reserved}");
}

/// Jarvis and multivac had no eligible ticket while cygnus held them all: a Linux-only family,
/// deferred on Linux, listed the engine among its inputs, so every engine ticket required it.
#[test]
fn a_family_deferred_on_every_platform_is_required_only_by_its_dispatch_paths() {
    let manifest = Manifest::from_files(&[(
        PathBuf::from("cross.toml"),
        r#"
[family.cross]
kind = "regression"
adapter = "jsonl"
platforms = ["linux"]
defer_platforms = ["linux"]
list = "list"
run = "run"
inputs = ["engine/crates/**", "tools/cross.py"]

[family.tooled]
kind = "regression"
adapter = "jsonl"
platforms = ["linux"]
defer_platforms = ["linux"]
list = "list"
run = "run"
inputs = ["engine/crates/**", "tools/tooled.py"]
dispatch_paths = ["tools/tooled.py"]
"#
        .to_owned(),
    )])
    .unwrap();
    for (path, mac_can_take) in [
        ("engine/crates/kernel/src/lib.rs", true),
        ("tools/cross.py", true),
        ("tools/tooled.py", false),
    ] {
        let mut conn = open();
        publish(&conn, &manifest).unwrap();
        register(&mut conn, "m-mac", "macos", &[]);
        let ticket = file(&mut conn, &[("change a file", &[], &[])]).remove(0);
        conn.execute(
            "UPDATE tickets SET acceptance = ?2 WHERE id = ?1",
            [ticket.as_str(), &format!("Exercise `{path}`.")],
        )
        .unwrap();
        let reply = ask(&mut conn, &free("m-mac", &["local_a"]), at(1.0));
        if mac_can_take {
            assert_eq!(reply["ticket"], ticket.as_str(), "{path}: {reply}");
        } else {
            assert_eq!(reply, Value::Null, "{path}");
        }
    }
}

/// A family that passes on Linux or macOS lets either take the ticket, never Windows.
#[test]
fn an_any_of_family_lets_a_machine_of_any_listed_system_take_the_ticket() {
    let mut conn = open();
    declare(&conn, "{ any_of = [\"linux\", \"macos\"] }");
    register(&mut conn, "m-win", "windows", &[]);
    register(&mut conn, "m-mac", "macos", &[]);
    let ticket = ticket(&mut conn);

    let mut windows = free("m-win", &["local_a"]);
    windows["os"] = json!("windows");
    assert_eq!(ask(&mut conn, &windows, at(1.0)), Value::Null);

    let mac = ask(&mut conn, &free("m-mac", &["local_b"]), at(2.0));
    assert_eq!(mac["ticket"], ticket.as_str(), "{mac}");

    let mut conn = open();
    declare(&conn, "{ any_of = [\"linux\", \"macos\"] }");
    register(&mut conn, "m-linux", "linux", &[]);
    let ticket = self::ticket(&mut conn);
    let mut linux = free("m-linux", &["local_c"]);
    linux["os"] = json!("linux");
    let reply = ask(&mut conn, &linux, at(3.0));
    assert_eq!(reply["ticket"], ticket.as_str(), "{reply}");
}

/// Multivac had room for 3 workers and no eligible ticket while 25 were ready: most named a
/// keystone family file, which the `dispatch_paths` of the after-master count family listed,
/// and multivac does not run that family.
#[test]
fn an_after_master_family_never_makes_a_machine_ineligible() {
    let manifest = Manifest::from_files(&[(
        PathBuf::from("rest.toml"),
        r#"
[family.counts]
kind = "regression"
stage = "after-master"
adapter = "jsonl"
platforms = ["macos", "windows", "linux"]
defer_platforms = ["windows", "linux"]
list = "list"
run = "run"
inputs = ["engine/crates/**"]
dispatch_paths = ["engine/crates/vellum_card_names/families/**"]
"#
        .to_owned(),
    )])
    .unwrap();
    let mut conn = open();
    publish(&conn, &manifest).unwrap();
    register(&mut conn, "m-mac", "macos", &["rust"]);
    let ticket = file(&mut conn, &[("add a keystone family", &[], &[])]).remove(0);
    conn.execute(
        "UPDATE tickets SET acceptance = ?2 WHERE id = ?1",
        [
            ticket.as_str(),
            "Exercise `engine/crates/vellum_card_names/families/ward.toml`.",
        ],
    )
    .unwrap();
    let mut request = free("m-mac", &["local_a"]);
    request["families"] = json!(["rust"]);
    let reply = ask(&mut conn, &request, at(1.0));
    assert_eq!(reply["ticket"], ticket.as_str(), "{reply}");
}

/// A Linux worker finished a Commander desktop layout change to the desktop profile, and its
/// landing gate asked for a macOS pass of the interface checks whose digests changed. A ticket
/// naming that profile now goes to a Linux machine, whose own run of those checks is enough.
#[test]
fn a_ticket_naming_a_digest_gated_profile_is_offered_to_a_linux_machine() {
    let manifest = Manifest::from_files(&[(
        PathBuf::from("client.toml"),
        r#"
[family.client-interface]
kind = "regression"
adapter = "jsonl"
platforms = ["macos", "windows", "linux"]
defer_platforms = ["windows", "linux"]
digest_changes_run_in_gate = true
list = "list"
run = "run"
inputs = ["client/**", "data/client/profiles/*.json"]
digest_inputs = ["data/client/profiles/*.json"]
"#
        .to_owned(),
    )])
    .unwrap();
    let mut conn = open();
    publish(&conn, &manifest).unwrap();
    register(&mut conn, "m-linux", "linux", &[]);
    let ticket = file(&mut conn, &[("commander desktop grid", &[], &[])]).remove(0);
    conn.execute(
        "UPDATE tickets SET acceptance = ?2 WHERE id = ?1",
        [
            ticket.as_str(),
            "Exercise `data/client/profiles/desktop.json`.",
        ],
    )
    .unwrap();
    let mut linux = free("m-linux", &["local_a"]);
    linux["os"] = json!("linux");
    let reply = ask(&mut conn, &linux, at(1.0));
    assert_eq!(reply["ticket"], ticket.as_str(), "{reply}");
}

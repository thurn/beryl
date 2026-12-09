//! `[pool.cloud] refuse_paths`: the cloud is not offered, and the operator cannot launch there,
//! a ticket that names a file matching one or whose saved branch changes one, since the families
//! that check those files are skipped in a container. The fixture refuses `refused/**`.

use super::*;

fn set_body(conn: &Connection, id: &TicketId, body: &str) {
    conn.execute(
        "UPDATE tickets SET body = ?2 WHERE id = ?1",
        rusqlite::params![id.as_str(), body],
    )
    .unwrap();
}

fn record_landing(conn: &mut Connection, files: &[&str]) {
    let past = ticket(conn, "past work", &[], "");
    let landed = json!({"commits": [], "files": files, "note": ""});
    conn.execute(
        "UPDATE tickets SET status = 'closed', landed = ?2 WHERE id = ?1",
        rusqlite::params![past.as_str(), landed.to_string()],
    )
    .unwrap();
}

#[test]
fn a_ticket_naming_a_refused_path_is_neither_dispatched_nor_launched_in_the_cloud() {
    let mut conn = hub_with_cloud();
    set_cloud(&mut conn, true, 2);
    let refused = ticket(&mut conn, "refused work", &[], "refused/src/view.rs");
    let reply = ask(&mut conn, "m-1", true, at(0.0));
    assert!(reply.get("ticket").is_none(), "{reply}");
    let (status, reply) = manual_launch(&mut conn, "thurn", &refused, at(1.0));
    assert_eq!(status, 409, "{reply}");
    assert!(reply.to_string().contains("refused/src/view.rs"), "{reply}");
    // An engine ticket still reaches the cloud.
    let engine = ticket(&mut conn, "engine work", &[], "engine/src/lib.rs");
    let reply = ask(&mut conn, "m-1", true, at(2.0));
    assert_eq!(reply["ticket"], engine.as_str(), "{reply}");
}

#[test]
fn a_refused_path_named_in_prose_keeps_a_ticket_off_the_cloud() {
    let mut conn = hub_with_cloud();
    set_cloud(&mut conn, true, 2);
    // A past landing changed a file under `refused/`, which shows that `refused/` is a directory
    // at the repository's root.
    record_landing(&mut conn, &["refused/src/old.rs"]);
    let refused = ticket(&mut conn, "prose work", &[], "");
    set_body(
        &conn,
        &refused,
        "The brief already named refused/src/view.rs in ordinary prose.",
    );
    let reply = ask(&mut conn, "m-1", true, at(0.0));
    assert!(reply.get("ticket").is_none(), "{reply}");
    let (status, reply) = manual_launch(&mut conn, "thurn", &refused, at(1.0));
    assert_eq!(status, 409, "{reply}");
    assert!(reply.to_string().contains("refused/src/view.rs"), "{reply}");
    // A URL and a short path that could mean a file anywhere still leave a ticket to the cloud.
    let linked = ticket(&mut conn, "linked work", &[], "");
    set_body(
        &conn,
        &linked,
        "See https://example.com/refused/src/view.rs and src/view.rs, then fix engine/src/lib.rs.",
    );
    let reply = ask(&mut conn, "m-1", true, at(2.0));
    assert_eq!(reply["ticket"], linked.as_str(), "{reply}");
}

const HUD_PAYMENT_VIEW: &str = "client/crates/game_hud/src/prompts/number/view.rs";

fn counter_payment_hub() -> Connection {
    let mut conn = hub_with_cloud();
    let mut routing = Routing::load(&conn).unwrap();
    routing.cloud.as_mut().unwrap().refuse_paths = vec!["client/**".to_owned()];
    routing.publish(&conn).unwrap();
    set_cloud(&mut conn, true, 2);

    record_landing(
        &mut conn,
        &[
            HUD_PAYMENT_VIEW,
            "engine/crates/game_rules/src/casting/payment.rs",
            "engine/crates/game_kernel/src/decision.rs",
            "engine/crates/game_session/src/prompt/number.rs",
        ],
    );
    conn
}

#[test]
fn counter_payment_with_a_declared_hud_edit_goes_to_a_mac_before_cloud_reservation() {
    let mut conn = counter_payment_hub();
    let mixed = ticket(
        &mut conn,
        "Offer every legal variable counter payment",
        &[],
        "",
    );
    set_body(
        &conn,
        &mixed,
        "Keep Purpose::PayAnyCounters and its enumerated choices for ordinary balances. \
         For larger balances add a bounded-range number selection path to game_rules/src/casting/payment.rs \
         and the numeric decision and answer code in game_kernel/src/decision.rs. \
         Carry the real upper bound through game_session and game_hud's numeric stepper without expanding Prompt or Opt<Small>.\n\n\
         Files: game_rules/src/casting/payment.rs, game_kernel/src/decision.rs\n\
         Edit crates: game_session, game_hud",
    );

    let reply = ask(&mut conn, "m-1", true, at(0.0));
    assert!(reply.get("ticket").is_none(), "{reply}");
    assert!(
        hub::fleet::reservation_of(&conn, mixed.as_str())
            .unwrap()
            .is_none()
    );
    let (status, reply) = manual_launch(&mut conn, "thurn", &mixed, at(1.0));
    assert_eq!(status, 409, "{reply}");
    assert!(reply.to_string().contains(HUD_PAYMENT_VIEW), "{reply}");
    let reply = ask(&mut conn, "m-1", false, at(2.0));
    assert_eq!(reply["ticket"], mixed.as_str(), "{reply}");
    assert_eq!(reply["machine"], "m-1", "{reply}");
}

#[test]
fn engine_counter_payment_and_read_only_hud_review_can_go_to_the_cloud() {
    for (title, body) in [
        (
            "Widen engine counter payment",
            "Files: game_rules/src/casting/payment.rs, game_kernel/src/decision.rs\n\
             Edit crates: game_session\n\
             Keep the existing `game_hud` adapter working.",
        ),
        (
            "Review the Wrath counter-payment replay",
            "Review the `game_hud` stepper in the Wrath of the Skies fixture with `just client spec wrath-of-the-skies`.",
        ),
    ] {
        let mut conn = counter_payment_hub();
        let work = ticket(&mut conn, title, &[], "");
        set_body(&conn, &work, body);
        let reply = ask(&mut conn, "m-1", true, at(0.0));
        assert_eq!(reply["ticket"], work.as_str(), "{title}: {reply}");
        assert_eq!(reply["machine"], "cloud", "{title}: {reply}");
    }
}

#[test]
fn a_ticket_whose_saved_branch_changes_a_refused_path_stays_off_the_cloud() {
    let mut conn = hub_with_cloud();
    set_cloud(&mut conn, true, 2);
    // The ticket's text names only engine code, so the cloud would take it on its text alone.
    let resumed = ticket(&mut conn, "resumed work", &[], "engine/src/lib.rs");
    let claim = super::super::tests::claim(resumed.as_str(), "local_a");
    assert_eq!(post(&mut conn, "/claims", &claim, at(0.0)).0, 200);
    // A fleet worker saved work that also changed a refused file, and released the ticket.
    let saved = ["engine/src/lib.rs", "refused/src/view.rs"];
    let mut release = super::super::tests::release(resumed.as_str(), "local_a");
    release["branch"] = json!(format!("ignite/{resumed}"));
    release["files"] = json!(saved);
    assert_eq!(post(&mut conn, "/release", &release, at(1.0)).0, 200);
    let row = hub::tickets::load(&conn, resumed.as_str())
        .unwrap()
        .unwrap();
    assert_eq!(row.metadata["saved_files"], json!(saved));

    let reply = ask(&mut conn, "m-1", true, at(2.0));
    assert!(reply.get("ticket").is_none(), "{reply}");
    let (status, reply) = manual_launch(&mut conn, "thurn", &resumed, at(3.0));
    assert_eq!(status, 409, "{reply}");
    assert!(
        reply
            .to_string()
            .contains("saved branch changes refused/src/view.rs"),
        "{reply}"
    );
    // A fleet machine still takes it.
    let reply = ask(&mut conn, "m-1", false, at(4.0));
    assert_eq!(reply["ticket"], resumed.as_str(), "{reply}");
}

fn declare_with_client_test(conn: &Connection) {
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
inputs = ["engine/**", "client/**"]
"#;
    let manifest =
        Manifest::from_files(&[(PathBuf::from("checks.toml"), manifest.to_owned())]).unwrap();
    super::super::publish_check_families(conn, &manifest).unwrap();
}

fn set_cloud_skip(conn: &Connection, family: &str, skip: bool) {
    let mut routing = Routing::load(conn).unwrap();
    let cloud = routing.cloud.as_mut().unwrap();
    if skip {
        cloud
            .skips
            .insert(family.to_owned(), "unavailable in container".to_owned());
    } else {
        cloud.skips.remove(family);
    }
    routing.publish(conn).unwrap();
}

fn flaky_client_test(conn: &mut Connection, title: &str) -> TicketId {
    let id = file(
        conn,
        &[(title, &["flaky", "check:client-test", "hub"], &[])],
    )
    .remove(0);
    let metadata = json!({
        "ignite_fault": {"category": "flaky-always", "subject": "client-test", "platform": ""},
        "ignite_checks": ["client-test:close::leaves_no_threads"],
    });
    conn.execute(
        "UPDATE tickets SET cores = 1, body = 'Fix the flaky close check.', metadata = ?2
         WHERE id = ?1",
        rusqlite::params![id.as_str(), metadata.to_string()],
    )
    .unwrap();
    id
}

#[test]
fn a_flaky_check_repair_requires_its_family_in_automatic_and_manual_cloud_dispatch() {
    let mut conn = hub_with_cloud();
    declare_with_client_test(&conn);
    set_cloud_skip(&conn, "client-test", true);
    set_cloud(&mut conn, true, 4);

    // Flaky client-test fault with no source path in its text: both automatic and manual cloud
    // dispatch refuse it while client-test is unavailable, naming the family.
    let flaky = flaky_client_test(&mut conn, "Always-set checks flake in client-test");
    let reply = ask(&mut conn, "m-1", true, at(0.0));
    assert!(reply.get("ticket").is_none(), "{reply}");
    assert!(
        refusal(&reply).contains("client-test"),
        "expected automatic refusal to name client-test, got: {reply}"
    );
    let (status, reply) = manual_launch(&mut conn, "thurn", &flaky, at(1.0));
    assert_eq!(status, 409, "{reply}");
    let error = reply["error"].as_str().unwrap_or_default();
    assert!(
        error.contains("client-test"),
        "expected manual refusal to name client-test, got: {reply}"
    );

    // An ordinary engine ticket whose files feed the skipped client-test family still defers it
    // on automatic cloud dispatch.
    let engine_auto = ticket(&mut conn, "engine auto", &[], "engine/src/rules.rs");
    let reply = ask(&mut conn, "m-1", true, at(2.0));
    assert_eq!(reply["ticket"], engine_auto.as_str(), "{reply}");

    // Once the cloud offers client-test, automatic cloud dispatch accepts the flaky repair.
    set_cloud_skip(&conn, "client-test", false);
    let reply = ask(&mut conn, "m-1", true, at(3.0));
    assert_eq!(reply["ticket"], flaky.as_str(), "{reply}");

    // Manual cloud launch also defers client-test for an ordinary engine ticket while skipped,
    // and accepts a flaky client-test repair once the cloud offers client-test.
    set_cloud_skip(&conn, "client-test", true);
    let engine_manual = ticket(&mut conn, "engine manual", &[], "engine/src/rules.rs");
    let (status, reply) = manual_launch(&mut conn, "thurn", &engine_manual, at(4.0));
    assert_eq!(status, 200, "{reply}");

    set_cloud_skip(&conn, "client-test", false);
    let flaky_manual = flaky_client_test(&mut conn, "Second flaky client-test");
    let (status, reply) = manual_launch(&mut conn, "thurn", &flaky_manual, at(5.0));
    assert_eq!(status, 200, "{reply}");
}

/// Declares the hub's `rust` family and a `pytest` family for `tools/**` that runs anywhere,
/// so the cloud runs it.
fn declare_with_pytest(conn: &Connection) {
    let manifest = r#"
[family.rust]
kind = "regression"
adapter = "jsonl"
platforms = "any"
list = "list"
run = "run"
inputs = ["engine/**"]

[family.pytest]
kind = "regression"
adapter = "jsonl"
platforms = "any"
list = "list"
run = "run"
inputs = ["tools/**"]
"#;
    let manifest =
        Manifest::from_files(&[(PathBuf::from("checks.toml"), manifest.to_owned())]).unwrap();
    super::super::publish_check_families(conn, &manifest).unwrap();
}

/// Files a pytest regression whose open checks are `checks` and whose text is `body`, as the
/// hub files one for a run in which every check in `checks` failed.
fn pytest_regression(conn: &mut Connection, checks: &[&str], body: &str) -> TicketId {
    let title = format!("Regression: {}", checks[0]);
    let id = file(conn, &[(&title, &["regression", "check:pytest"], &[])]).remove(0);
    conn.execute(
        "UPDATE tickets SET cores = 1, body = ?2 WHERE id = ?1",
        rusqlite::params![id.as_str(), body],
    )
    .unwrap();
    for check in checks {
        conn.execute(
            "INSERT INTO regressions (check_name, ticket, first_bad, last_good, state)
             VALUES (?1, ?2, 'b1', 'a1', 'open')",
            [*check, id.as_str()],
        )
        .unwrap();
    }
    id
}

const PINNED: &str = "pytest:tools/tests/test_autoplay.py::test_pinned_checks_are_stable";
const SEEDS: &str = "pytest:tools/tests/test_autoplay.py::test_seeds_are_listed";
const COUNTS: &str = "pytest:tools/tests/test_autoplay.py::test_counts";

#[test]
fn a_pytest_repair_with_a_known_refused_path_stays_off_the_cloud_while_a_tools_only_one_goes() {
    let mut conn = hub_with_cloud();
    declare_with_pytest(&conn);
    add_codex(&mut conn, ignite_core::config::CODEX_CLIENT_VERSION);
    set_cloud_policy(&mut conn, true, 4, 1);

    // The cloud runs `pytest`, but the fix changes the fixture the test reads, which its text
    // names.
    let fixture = pytest_regression(
        &mut conn,
        &[PINNED],
        &format!("rerun: ignite test {PINNED}\n\nThe pinned seeds are in `refused/seeds.json`."),
    );
    // A run bundled a second failing check, whose test file is refused, into one ticket whose
    // text names only the first.
    let bundled = pytest_regression(
        &mut conn,
        &[SEEDS, "pytest:refused/tests/test_view.py::test_layout"],
        &format!("rerun: ignite test {SEEDS}"),
    );
    for (ticket, path) in [
        (&fixture, "refused/seeds.json"),
        (&bundled, "refused/tests/test_view.py"),
    ] {
        let (status, reply) = manual_launch(&mut conn, "thurn", ticket, at(0.0));
        assert_eq!(status, 409, "{reply}");
        assert!(reply.to_string().contains(path), "{path}: {reply}");
    }
    let reply = ask_offering(&mut conn, &["codex"], at(1.0));
    assert!(reply.get("ticket").is_none(), "{reply}");

    // The same repair with only the test file to change still goes to Codex in the cloud.
    let tools_only = pytest_regression(
        &mut conn,
        &[COUNTS],
        &format!("rerun: ignite test {COUNTS}\n\nSee `tools/tests/test_autoplay.py`."),
    );
    let reply = ask_offering(&mut conn, &["codex"], at(2.0));
    assert_eq!(reply["ticket"], tools_only.as_str(), "{reply}");
    assert_eq!(reply["provider"], "codex", "{reply}");
    // The refused ones still go to a fleet machine. They were filed at the same moment, so
    // either may go first.
    let reply = ask(&mut conn, "m-1", false, at(3.0));
    assert!(
        [fixture.as_str(), bundled.as_str()].contains(&reply["ticket"].as_str().unwrap_or("")),
        "{reply}"
    );
}

#[test]
fn a_pytest_repair_whose_saved_branch_changes_a_refused_path_stays_off_the_cloud() {
    let mut conn = hub_with_cloud();
    declare_with_pytest(&conn);
    set_cloud(&mut conn, true, 2);
    // Nothing in the ticket's text or checks names a refused file, so the cloud would take it.
    let resumed = pytest_regression(
        &mut conn,
        &[PINNED],
        &format!("rerun: ignite test {PINNED}"),
    );
    // A worker found that the fix changes a refused fixture, saved its branch and released.
    let claim = super::super::tests::claim(resumed.as_str(), "local_a");
    assert_eq!(post(&mut conn, "/claims", &claim, at(1.0)).0, 200);
    let mut release = super::super::tests::release(resumed.as_str(), "local_a");
    release["branch"] = json!(format!("ignite/{resumed}"));
    release["files"] = json!(["tools/tests/test_autoplay.py", "refused/seeds.json"]);
    assert_eq!(post(&mut conn, "/release", &release, at(2.0)).0, 200);

    let reply = ask(&mut conn, "m-1", true, at(3.0));
    assert!(reply.get("ticket").is_none(), "{reply}");
    let (status, reply) = manual_launch(&mut conn, "thurn", &resumed, at(4.0));
    assert_eq!(status, 409, "{reply}");
    assert!(
        reply
            .to_string()
            .contains("saved branch changes refused/seeds.json"),
        "{reply}"
    );
    let reply = ask(&mut conn, "m-1", false, at(5.0));
    assert_eq!(reply["ticket"], resumed.as_str(), "{reply}");
}

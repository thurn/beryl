//! A ticket whose named files force a digest-gated family into the landing gate goes only to a
//! machine of the one system that family needs a pass on, since a landing gate elsewhere refuses
//! the change and its worker must release it with `--needs <os>`.

use super::*;

/// The fixture's machines and cloud, with an `interface` family that runs on macOS and Linux,
/// defers Linux, and runs the checks whose allowances in `faults/` change in the landing gate.
fn hub_with_gated_interface() -> Connection {
    let conn = hub_with_cloud();
    let manifest = r#"
[family.rust]
kind = "regression"
adapter = "jsonl"
platforms = "any"
list = "list"
run = "run"
inputs = ["engine/**"]

[family.interface]
kind = "regression"
adapter = "jsonl"
platforms = ["macos", "linux"]
defer_platforms = ["linux"]
digest_changes_run_in_gate = true
list = "list"
run = "run"
inputs = ["client/**", "faults/**"]
digest_inputs = ["faults/**"]

[family.interface.digest_gate_inputs]
"**" = ["faults/*.json"]
"#;
    let manifest =
        Manifest::from_files(&[(PathBuf::from("checks.toml"), manifest.to_owned())]).unwrap();
    super::super::publish_check_families(&conn, &manifest).unwrap();
    conn
}

#[test]
fn a_ticket_naming_a_macos_gated_allowance_goes_to_a_mac_and_not_the_cloud() {
    let mut conn = hub_with_gated_interface();
    set_cloud(&mut conn, true, 2);
    let faults = ticket(&mut conn, "covered cards", &[], "faults/1728x1117@2.json");

    let reply = ask(&mut conn, "m-1", true, start());
    assert!(reply.get("ticket").is_none(), "{reply}");
    assert!(refusal(&reply).contains("operating system"), "{reply}");

    // A ticket that names only a client file leaves the interface family to tip verification
    // and still reaches the cloud.
    let client = ticket(&mut conn, "client work", &[], "client/src/view.rs");
    let reply = ask(&mut conn, "m-1", true, at(1.0));
    assert_eq!(reply["ticket"], client.as_str(), "{reply}");

    // A Mac is offered the allowance ticket.
    let reply = ask(&mut conn, "m-2", false, at(2.0));
    assert_eq!(reply["ticket"], faults.as_str(), "{reply}");
}

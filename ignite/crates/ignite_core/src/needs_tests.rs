use std::collections::BTreeMap;

use super::*;
use crate::fakes::FakeHub;
use crate::protocol::tickets::TicketDetail;
use crate::traits::Hub;

fn capabilities() -> Capabilities {
    let names =
        ["fleet", "gpu", "person"].map(|name| (name.to_owned(), format!("the {name} capability")));
    Capabilities {
        names: BTreeMap::from(names),
        paths: BTreeMap::from([
            ("tools/cloud/**".to_owned(), "fleet".to_owned()),
            ("ignite/**".to_owned(), "fleet".to_owned()),
        ]),
        release_source: None,
    }
}

fn ticket(id: &str, labels: &[&str]) -> TicketDetail {
    let parent = id.rsplit_once('.').map(|(parent, _)| parent);
    serde_json::from_value(serde_json::json!({
        "id": id, "parent": parent, "next_child": 1, "title": "A ticket",
        "type": "task", "status": "open", "priority": 2, "assignee": null,
        "labels": labels, "defer_until": null, "close_reason": null,
        "created_at": "2027-01-01T00:00:00.000Z", "created_by": "test",
        "updated_at": "2027-01-01T00:00:00.000Z", "closed_at": null, "version": 1,
        "edges": [], "children": [], "ready": true, "blocked_by": [],
    }))
    .unwrap()
}

fn needs_of(hub: &FakeHub, id: &str, files: &[&str]) -> Vec<Need> {
    let files: Vec<String> = files.iter().map(|&f| f.to_owned()).collect();
    let lookup = |id: &TicketId| {
        hub.ticket(id)
            .ok()
            .map(|detail| (detail.ticket.parent, detail.ticket.labels))
    };
    effective_needs(&id.parse().unwrap(), lookup, &files, "", &capabilities())
}

fn need(capability: &str, source: NeedSource) -> Need {
    Need {
        capability: Capability::new(capability),
        source,
    }
}

#[test]
fn own_labels_come_first_then_the_nearest_ancestor_then_paths() {
    let hub = FakeHub::default();
    hub.insert_ticket(ticket("E", &["needs:fleet", "needs:gpu"]));
    hub.insert_ticket(ticket("E.1", &["needs:gpu", "tier:light"]));
    hub.insert_ticket(ticket("E.1.2", &["needs:person"]));
    let id = |s: &str| s.parse::<TicketId>().unwrap();
    assert_eq!(
        needs_of(&hub, "E.1.2", &["ignite/src/lib.rs"]),
        [
            need("person", NeedSource::Label),
            need("gpu", NeedSource::Inherited { ticket: id("E.1") }),
            need("fleet", NeedSource::Inherited { ticket: id("E") }),
        ]
    );
    assert_eq!(
        needs_of(&hub, "E.1", &["tools/cloud/setup.sh"]),
        [
            need("gpu", NeedSource::Label),
            need("fleet", NeedSource::Inherited { ticket: id("E") }),
        ]
    );
}

#[test]
fn paths_add_needs_and_undeclared_labels_add_none() {
    let hub = FakeHub::default();
    // `needs:macos` is not a declared capability, so it is no capability need.
    hub.insert_ticket(ticket("T", &["needs:macos", "needs:"]));
    assert_eq!(
        needs_of(&hub, "T", &["engine/src/lib.rs", "tools/cloud/setup.sh"]),
        [need(
            "fleet",
            NeedSource::Path {
                pattern: "tools/cloud/**".to_owned(),
                file: "tools/cloud/setup.sh".to_owned(),
            }
        )]
    );
    assert!(needs_of(&hub, "T", &["engine/src/lib.rs"]).is_empty());
    // A ticket the lookup does not know still gets its path needs.
    assert_eq!(needs_of(&hub, "U", &["ignite/Cargo.toml"]).len(), 1);
}

#[test]
fn needs_serialize_with_their_source() {
    let need = need(
        "fleet",
        NeedSource::Inherited {
            ticket: "E".parse().unwrap(),
        },
    );
    let json = serde_json::to_value(&need).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"capability": "fleet", "source": {"kind": "inherited", "ticket": "E"}})
    );
    assert_eq!(serde_json::from_value::<Need>(json).unwrap(), need);
    assert_eq!(Capability::new("gpu").label(), "needs:gpu");
}

/// The needs that changing only `file` gives a ticket with no labels under `capabilities`.
fn needs_for_file(capabilities: &Capabilities, file: &str) -> Vec<Need> {
    let id: TicketId = "T".parse().unwrap();
    effective_needs(&id, |_| None, &[file.to_owned()], "", capabilities)
}

/// `release-source` makes a change to the released executable's source need its capability,
/// and leaves out the check manifests and a crate the release build never compiles, by the
/// same function that decides whether a landing moves the release ref.
#[test]
fn only_released_source_needs_the_release_source_capability() {
    let capabilities = Capabilities {
        release_source: Some("fleet".to_owned()),
        paths: BTreeMap::new(),
        ..capabilities()
    };
    assert_eq!(
        needs_for_file(&capabilities, "ignite/crates/ignite_daemon/src/lib.rs"),
        [need(
            "fleet",
            NeedSource::Path {
                pattern: "release-source".to_owned(),
                file: "ignite/crates/ignite_daemon/src/lib.rs".to_owned(),
            }
        )]
    );
    for file in [
        "ignite/checks/client.toml",
        "ignite/crates/ignite_sim/src/sim.rs",
    ] {
        assert_eq!(needs_for_file(&capabilities, file), [], "{file}");
    }
}

/// The repository's own `ignite.toml`: a ticket that names Ignite's source, released or not,
/// a check manifest or `docs/ignite.md` may go to the cloud, whose landings of the released
/// source the hub queues for a fleet machine to publish. One that changes `ignite.toml` or the
/// cloud setup script still needs `fleet`.
#[test]
fn the_repository_lets_the_cloud_change_ignite_source() {
    let text = crate::test_files::read_to_string("ignite.toml").unwrap();
    let config = crate::config::Config::parse("ignite.toml", &text).unwrap();
    let capabilities = &config.capabilities;
    let fleet = |file: &str| {
        needs_for_file(capabilities, file)
            .iter()
            .any(|need| need.capability.as_str() == "fleet")
    };
    for file in [
        "ignite/checks/client.toml",
        "ignite/crates/ignite_sim/src/sim.rs",
        "docs/ignite.md",
        "ignite/crates/ignite_daemon/src/lib.rs",
        "ignite/crates/ignite_daemon/src/sched/mod.rs",
        "ignite/Cargo.lock",
    ] {
        assert!(!fleet(file), "{file}");
    }
    for file in ["ignite.toml", "tools/cloud/setup.sh"] {
        assert!(fleet(file), "{file}");
    }
}

/// A ticket whose text names a command only a fleet machine can run needs `fleet`, as a cloud
/// session's release with `--needs fleet` would have recorded; one that names none needs
/// nothing, and the need is left out when no `fleet` capability is declared.
#[test]
fn a_ticket_naming_a_hub_command_needs_fleet() {
    let id: TicketId = "T1".parse().unwrap();
    let text = "Read `ignite ledger --hours 24`, then close the stale ones.";
    assert_eq!(
        effective_needs(&id, |_| None, &[], text, &capabilities()),
        [need(
            "fleet",
            NeedSource::Command {
                command: "ignite ledger".to_owned()
            }
        )]
    );
    let cloud_only = "Run `ignite check`, then `ignite close -m done`.";
    assert_eq!(
        effective_needs(&id, |_| None, &[], cloud_only, &capabilities()),
        []
    );
    let mut without_fleet = capabilities();
    without_fleet.names.remove("fleet");
    assert_eq!(
        effective_needs(&id, |_| None, &[], text, &without_fleet),
        []
    );
}

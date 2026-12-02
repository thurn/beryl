//! How a plan's epics share workers once the operator releases it: a plan is filed with every
//! epic at allocation zero, and weighting its root must reach the tickets under its child epics.
// The shared helpers in `common` take JSON by value, as every test file that uses them does.
#![allow(clippy::needless_pass_by_value)]

mod common;

use serde_json::json;

use common::{Hub, create};
use ignite_core::protocol::tickets::Status;

#[test]
fn releasing_a_plan_clears_its_child_epics_zero_so_they_share_the_roots_pool() {
    let mut hub = Hub::new();
    let pending = |allocation: u32| json!({"type": "epic", "status": "pending_approval", "allocation": allocation});
    let root = hub.ids(json!([create("Plan", None, pending(0))])).remove(0);
    let ids = hub.ids(json!([
        create("Parked track", Some(&root), pending(0)),
        create("Weighted track", Some(&root), pending(40)),
    ]));
    let work = hub
        .ids(json!([create(
            "Work",
            Some(&ids[0]),
            json!({"status": "pending_approval"})
        )]))
        .remove(0);

    hub.batch(json!([{"op": "update", "id": root, "set": {"allocation": 500}}]));

    let parked = hub.show(&ids[0]).ticket;
    assert_eq!(parked.status, Status::Open);
    assert_eq!((parked.allocation, parked.workers), (None, None));
    let weighted = hub.show(&ids[1]).ticket;
    assert_eq!(
        (weighted.status, weighted.allocation),
        (Status::Open, Some(40))
    );
    assert_eq!(hub.show(&work).ticket.status, Status::Open);
    assert_eq!(hub.show(&root).ticket.allocation, Some(500));
}

#[test]
fn a_zero_set_on_an_open_child_epic_survives_a_change_to_its_parents_weight() {
    let mut hub = Hub::new();
    let root = hub
        .ids(json!([create(
            "Plan",
            None,
            json!({"type": "epic", "allocation": 100})
        )]))
        .remove(0);
    let child = hub
        .ids(json!([create(
            "Held track",
            Some(&root),
            json!({"type": "epic", "allocation": 0})
        )]))
        .remove(0);

    hub.batch(json!([{"op": "update", "id": root, "set": {"allocation": 500}}]));

    assert_eq!(hub.show(&child).ticket.allocation, Some(0));
}

#[test]
fn an_epic_filed_under_a_parent_without_a_weight_shares_its_parents_pool() {
    let mut hub = Hub::new();
    let root = hub
        .ids(json!([create("Plan", None, json!({"type": "epic"}))]))
        .remove(0);
    let child = hub
        .ids(json!([create(
            "Track",
            Some(&root),
            json!({"type": "epic"})
        )]))
        .remove(0);

    assert_eq!(
        hub.show(&root).ticket.allocation,
        Some(ignite_core::shares::DEFAULT_EPIC_ALLOCATION)
    );
    let track = hub.show(&child).ticket;
    assert_eq!((track.allocation, track.workers), (None, None));
}

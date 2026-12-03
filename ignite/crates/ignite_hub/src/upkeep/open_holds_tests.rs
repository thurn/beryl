//! Dropping the assignee of a reopened ticket ([`super::open_holds`]).

use std::collections::BTreeMap;

use ignite_core::protocol::tickets::{Operation, Status, TicketFields};
use ignite_core::traits::Clock;
use ignite_store::hub::{self, tickets};

use super::open_holds::drop_assignees;
use super::tests::{apply, start};

fn create(status: Status) -> Operation {
    Operation::Create {
        fields: TicketFields {
            title: Some(format!("{status:?}")),
            status: Some(status),
            ..TicketFields::default()
        },
        parent: None,
        deps: Vec::new(),
        request_key: None,
    }
}

fn set(id: &str, fields: TicketFields) -> Operation {
    Operation::Update {
        id: id.to_owned(),
        set: Some(fields),
        add_labels: Vec::new(),
        remove_labels: Vec::new(),
        set_meta: BTreeMap::new(),
        unset_meta: Vec::new(),
    }
}

fn assign(id: &str, session: &str) -> Operation {
    let fields = TicketFields {
        assignee: Some(Some(session.to_owned())),
        ..TicketFields::default()
    };
    set(id, fields)
}

fn open() -> TicketFields {
    TicketFields {
        status: Some(Status::Open),
        ..TicketFields::default()
    }
}

#[test]
fn a_reopened_ticket_that_names_a_gone_session_becomes_claimable_and_held_work_is_kept() {
    let mut conn = hub::open_in_memory().unwrap();
    let now = start().now();
    let ids = apply(
        &mut conn,
        vec![
            create(Status::Closed),
            create(Status::InProgress),
            create(Status::Closed),
        ],
        now,
    );
    let [reopened, deferred, closed] = [&ids[0], &ids[1], &ids[2]];
    // The reopen and the assignee are written apart, as a ticket reopened before reopening
    // dropped assignees was left. The deferred ticket's session still holds it.
    let ops = vec![
        set(reopened, open()),
        assign(reopened, "gone"),
        assign(deferred, "holder"),
        set(deferred, open()),
        assign(closed, "gone"),
    ];
    apply(&mut conn, ops, now);
    assert_eq!(
        drop_assignees(&mut conn, now).unwrap(),
        vec![reopened.clone()]
    );
    let assignee = |id: &str| tickets::load(&conn, id).unwrap().unwrap().assignee;
    assert_eq!(assignee(reopened), None);
    assert_eq!(assignee(deferred).as_deref(), Some("holder"));
    assert_eq!(assignee(closed).as_deref(), Some("gone"));
    assert!(drop_assignees(&mut conn, now).unwrap().is_empty());
}

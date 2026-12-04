//! Every incident ticket gets a postmortem ticket that waits on it, filed in the batch that
//! creates the incident, and only then.
#![allow(clippy::needless_pass_by_value)]

mod common;

use serde_json::json;

use common::{Hub, create, create_with};
use ignite_core::protocol::tickets::Status;
use ignite_store::hub::batch::postmortem::POSTMORTEM_OF_KEY;

/// The postmortem tickets of `incident`.
fn postmortems_of(hub: &Hub, incident: &str) -> Vec<String> {
    hub.tickets(json!({"limit": 1000}))
        .into_iter()
        .filter(|t| t.metadata.get(POSTMORTEM_OF_KEY).and_then(|v| v.as_str()) == Some(incident))
        .map(|t| t.id.to_string())
        .collect()
}

#[test]
fn creating_an_incident_files_exactly_one_postmortem_that_waits_on_it() {
    let mut hub = Hub::new();
    let keyed = json!({"request_key": "incident-1"});
    let fields = json!({"labels": ["incident"], "status": "pending_approval"});
    let ids = hub.ids(json!([create_with(
        "master stalled",
        None,
        fields.clone(),
        keyed.clone()
    )]));
    let incident = &ids[0];
    let postmortems = postmortems_of(&hub, incident);
    assert_eq!(postmortems.len(), 1, "one postmortem per incident");
    let postmortem = hub.show(&postmortems[0]).ticket;
    assert_eq!(postmortem.priority, 1);
    assert_eq!(postmortem.status, Status::Open);
    assert!(postmortem.labels.contains(&"incident".to_owned()));
    assert!(postmortem.labels.contains(&"tier:high".to_owned()));
    assert!(postmortem.title.contains("master stalled"));
    assert!(
        hub.blocked_by(&postmortems[0])
            .iter()
            .any(|(id, _)| id == incident),
        "the postmortem waits on the incident"
    );

    // The same create again returns the first ticket and files nothing more.
    let again = hub.ids(json!([create_with("master stalled", None, fields, keyed)]));
    assert_eq!(&again[0], incident);
    // Closing and reopening the incident files nothing more.
    hub.batch(json!([{"op": "close", "id": incident, "reason": "done"}]));
    hub.batch(json!([{"op": "reopen", "id": incident}]));
    assert_eq!(postmortems_of(&hub, incident).len(), 1);
    // The postmortem, though labelled `incident`, has no postmortem of its own.
    assert!(postmortems_of(&hub, &postmortems[0]).is_empty());
}

#[test]
fn a_ticket_without_the_incident_label_gets_no_postmortem() {
    let mut hub = Hub::new();
    let ids = hub.ids(json!([create(
        "ordinary",
        None,
        json!({"labels": ["justiciar"]})
    )]));
    assert!(postmortems_of(&hub, &ids[0]).is_empty());
    assert_eq!(hub.tickets(json!({"limit": 1000})).len(), 1);
}

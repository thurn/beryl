use ignite_core::config::Os;
use ignite_core::tipround::TipSelectionSummary;

use super::*;

#[test]
fn selection_pages_distinguish_an_empty_partition_from_a_replaced_snapshot() {
    let hub = TestHub::start("selection-pages");
    let saved = json!({
        "commit": "abcd",
        "portable": {"after": [], "billions": 23.75},
        "native": {"macos": []},
    });
    hub.conn
        .lock()
        .unwrap()
        .execute(
            "INSERT INTO meta (key, value) VALUES ('tip_selection', ?1)",
            [saved.to_string()],
        )
        .unwrap();

    let summary = "/tips/selection/summary?commit=abcd";
    let (status, reply) = hub.send("GET", summary, None, false);
    assert_eq!(status, 200);
    let first: TipSelectionSummary = serde_json::from_value(reply).unwrap();
    assert_eq!(first.portable_billions.to_bits(), 23.75_f64.to_bits());
    assert_eq!(first.native_keys, [(Os::Macos, 0)].into());
    let page = format!(
        "/tips/selection/page?commit=abcd&snapshot={}&offset=0&partition=macos",
        first.snapshot
    );
    assert_eq!(hub.send("GET", &page, None, false), (200, json!([])));
    assert_eq!(
        hub.send("GET", "/tips/selection?commit=abcd", None, false),
        (200, saved)
    );
    assert_eq!(
        hub.send("GET", "/tips/selection/summary?commit=beef", None, false),
        (200, Value::Null)
    );

    for commit in ["beef", "abcd"] {
        let update = json!({
            "commit": commit,
            "portable": {"after": [], "billions": 27.25},
            "platform": "macos",
            "native_after": [],
        });
        assert_eq!(
            hub.send("POST", "/tips/selection", Some(&update), true),
            (200, json!(true))
        );
    }
    assert_eq!(hub.send("GET", &page, None, false).0, 409);
    let (_, reply) = hub.send("GET", summary, None, false);
    let next: TipSelectionSummary = serde_json::from_value(reply).unwrap();
    assert_ne!(first.snapshot, next.snapshot);
}

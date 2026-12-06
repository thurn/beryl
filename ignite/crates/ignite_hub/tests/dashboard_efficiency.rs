//! The Efficiency page against a seeded hub database: it draws the latest fleet report the hub's
//! machine posted, a card per metric and a chart per metric's page.

use rusqlite::{Connection, params};
use serde_json::json;

use ignite_core::time::Timestamp;
use ignite_hub::dashboard::serve::serve;
use ignite_hub::routes::{Request, Response};
use ignite_store::hub;

const NOW: &str = "2026-12-06T12:00:00.000Z";

fn get(conn: &Connection, path: &str) -> Response {
    let request = Request {
        method: "GET".to_owned(),
        path: path.to_owned(),
        query: Vec::new(),
        writer: None,
        body: Vec::new(),
        headers: Vec::new(),
    };
    serve(conn, &request, "proj", Timestamp::parse(NOW).unwrap()).expect("a dashboard route")
}

fn text(conn: &Connection, path: &str) -> String {
    String::from_utf8(get(conn, path).body).unwrap()
}

fn report(price: f64) -> serde_json::Value {
    let points: Vec<_> = (0..9)
        .map(|day| json!({"at": format!("2026-11-{:02}T00:00:00Z", 22 + day), "value": price}))
        .collect();
    json!({
        "query": "fleet",
        "metric": null,
        "metrics": [
            {"name": "cpu-price", "title": "CPU price index", "unit": "", "digits": 1,
             "about": "What a fixed basket of operations costs.", "noise_percent": 10.0,
             "reference": 100.0, "latest": price, "week_before": 100.0,
             "change_percent": price - 100.0, "points": points},
            {"name": "dollars-per-landing", "title": "Dollars per landing", "unit": "$",
             "digits": 2, "about": "Model dollars per landing.", "noise_percent": null,
             "reference": null, "latest": 3.1, "week_before": 5.05, "change_percent": -38.6,
             "points": [{"at": "2026-12-05T00:00:00Z", "value": 5.05},
                        {"at": "2026-12-06T00:00:00Z", "value": 3.1}]}
        ]
    })
}

fn post(conn: &Connection, data: &serde_json::Value, at: &str) {
    conn.execute(
        "INSERT INTO metrics (machine, source, data, at) VALUES ('m-hub', 'fleet', ?1, ?2)",
        params![data.to_string(), at],
    )
    .unwrap();
}

#[test]
fn the_page_has_its_own_address_and_navigation_item() {
    let conn = hub::open_in_memory().unwrap();
    let page = text(&conn, "/efficiency");
    assert!(page.contains("No fleet report yet"), "{page}");
    assert!(
        page.contains("href=\"/efficiency\""),
        "the navigation links the page"
    );
    let fleet = text(&conn, "/fleet");
    assert!(
        fleet.contains("href=\"/efficiency\""),
        "every page's navigation links it"
    );
    assert!(!fleet.contains("c-eff-"), "the Fleet page does not draw it");
}

#[test]
fn the_page_draws_the_latest_report() {
    let conn = hub::open_in_memory().unwrap();
    post(&conn, &report(120.0), "2026-12-05T10:00:00.000Z");
    post(&conn, &report(141.3), "2026-12-06T11:00:00.000Z");
    let page = text(&conn, "/efficiency");
    assert_eq!(page.matches("class=\"c-card\"").count(), 2, "{page}");
    assert!(page.contains("141.3"), "the latest report's value");
    assert!(!page.contains(">120.0<"), "not the older report's");
    assert!(page.contains("+41.3% on the week · beyond noise"));
    assert!(page.contains("$3.10"));
    assert!(page.contains("href=\"/efficiency/cpu-price\""));
    assert!(page.contains("Report posted 60 min ago"));
}

#[test]
fn a_metric_page_charts_its_trend() {
    let conn = hub::open_in_memory().unwrap();
    post(&conn, &report(104.0), "2026-12-06T11:00:00.000Z");
    let page = text(&conn, "/efficiency/cpu-price");
    assert!(page.contains("c-eff-chart"), "{page}");
    assert_eq!(page.matches("class=\"c-eff-point\"").count(), 9);
    assert!(page.contains("<title>2026-11-30: 104.0</title>"));
    assert!(page.contains("c-eff-ref"), "an index has a line at 100");
    assert!(page.contains("within noise (±10%)"));
    assert_eq!(get(&conn, "/efficiency/no-such-metric").status, 404);
}

#[test]
fn an_old_report_is_marked_stale() {
    let conn = hub::open_in_memory().unwrap();
    post(&conn, &report(100.0), "2026-12-01T11:00:00.000Z");
    let page = text(&conn, "/efficiency");
    assert!(page.contains("c-eff-stale"), "{page}");
    assert!(page.contains("may be out of date"));
}

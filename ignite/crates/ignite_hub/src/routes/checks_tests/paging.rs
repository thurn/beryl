use ignite_core::ids::CheckName;
use ignite_core::protocol::hub::{CHECK_PAGE_BYTES, CheckStatsPage, CheckStatsReply};
use ignite_store::hub::checks;

use super::*;

#[test]
fn history_pages_keep_all_checks_requested_areas_and_family_totals() {
    let hub = TestHub::start("history-pages");
    list_check(&hub, "rust:d", "rust");
    list_check(&hub, "rust:a", "rust");
    {
        let mut conn = hub.conn.lock().unwrap();
        for check in ["rust:a", "rust:b", "rust:c", "rust-extra:a"] {
            checks::count_run(&mut conn, check, &["src".to_owned()], false, 0).unwrap();
            checks::count_run(&mut conn, check, &["tests".to_owned()], true, 0).unwrap();
        }
        checks::add_cost(&conn, "rust:e", 21.0, "cpu_s", 0).unwrap();
    }
    let path = "/checks/stats?family=rust&area=src";
    let (_, full) = hub.send("GET", path, None, false);
    let full: CheckStatsReply = serde_json::from_value(full).unwrap();
    assert_eq!(full.checks.len(), 5);
    assert_eq!(full.runs, Some(6));

    let mut checks = Vec::new();
    let mut after = String::new();
    for expected in [Some("rust:b"), Some("rust:d"), None] {
        let path = format!("{path}&limit=2{after}");
        let (status, value) = hub.send("GET", &path, None, false);
        assert_eq!(status, 200);
        assert!(value.to_string().len() <= CHECK_PAGE_BYTES);
        let page: CheckStatsPage = serde_json::from_value(value).unwrap();
        assert_eq!(page.reply.family, "rust");
        assert_eq!(page.reply.runs, full.runs);
        assert_eq!(page.reply.family_rate.to_bits(), 0.5_f64.to_bits());
        assert_eq!(page.reply.startup_cpu_s, full.startup_cpu_s);
        assert_eq!(page.next_after.as_ref().map(CheckName::as_str), expected);
        checks.extend(page.reply.checks);
        after = expected.map_or_else(String::new, |cursor| format!("&after={cursor}"));
    }
    assert_eq!(checks, full.checks);
    assert_eq!(checks[0].areas[0].area, "src");
    assert!(checks[3].areas.is_empty());
    assert_eq!(checks[4].median_cost, Some(21.0));

    assert_eq!(
        hub.send("GET", &format!("{path}&limit=0"), None, false).0,
        400
    );
}

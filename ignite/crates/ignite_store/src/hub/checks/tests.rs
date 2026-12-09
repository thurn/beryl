use super::*;
use crate::hub;

fn check(name: &str, family: &str) -> rows::Check {
    rows::Check {
        name: name.to_owned(),
        family: family.to_owned(),
        kind: "regression".to_owned(),
        state: "on".to_owned(),
        check_group: "group".to_owned(),
    }
}

#[test]
fn statistics_add_up_over_batches_and_the_family_rate_follows() {
    let mut conn = hub::open_in_memory().unwrap();
    upsert(
        &mut conn,
        &[
            check("rust:a", "rust"),
            check("rust:b", "rust"),
            check("ui:c", "ui"),
        ],
    )
    .unwrap();
    let areas = vec!["crates/x".to_owned(), "crates/y".to_owned()];
    count_run(&mut conn, "rust:a", &areas, false, 0).unwrap();
    count_run(&mut conn, "rust:a", &areas[..1], true, 0).unwrap();
    count_run(&mut conn, "rust:a", &areas[..1], false, 0).unwrap();
    count_run(&mut conn, "rust:b", &areas[1..], false, 0).unwrap();
    count_run(&mut conn, "ui:c", &areas[..1], true, 0).unwrap();

    let reply = stats(&conn, "rust").unwrap();
    assert_eq!(reply.family, "rust");
    assert_eq!(reply.checks.len(), 2);
    let a = &reply.checks[0];
    assert_eq!(a.check.as_str(), "rust:a");
    assert_eq!(
        a.areas,
        vec![
            AreaStats {
                area: "crates/x".to_owned(),
                runs: 3,
                failures: 1
            },
            AreaStats {
                area: "crates/y".to_owned(),
                runs: 1,
                failures: 0
            },
        ]
    );
    // 5 counted runs in the family, 1 failure; the other family's failure is not counted.
    assert!((reply.family_rate - 0.2).abs() < 1e-9);
    assert!(stats(&conn, "none").unwrap().checks.is_empty());
    assert!(stats(&conn, "none").unwrap().family_rate.abs() < 1e-9);
}

#[test]
fn listing_a_family_again_keeps_a_check_switched_off() {
    let mut conn = hub::open_in_memory().unwrap();
    upsert(&mut conn, &[check("rust:a", "rust")]).unwrap();
    set_state(&conn, "rust:a", CheckState::Off).unwrap();
    let mut moved = check("rust:a", "rust");
    moved.check_group = "other".to_owned();
    upsert(&mut conn, &[moved]).unwrap();
    let reply = stats(&conn, "rust").unwrap();
    assert_eq!(reply.checks[0].state, CheckState::Off);
    let group: String = conn
        .query_row("SELECT check_group FROM checks", [], |row| row.get(0))
        .unwrap();
    assert_eq!(group, "other");
    set_state(&conn, "rust:a", CheckState::Uncached).unwrap();
    assert_eq!(
        stats(&conn, "rust").unwrap().checks[0].state,
        CheckState::Uncached
    );
}

/// Stores a command of `family` that cost `billions` and stored `checks` results.
fn command(conn: &Connection, family: &str, id: i64, checks: u32, billions: f64) {
    conn.execute(
        "INSERT INTO records (id, machine, verb, class, family, queued_s, wall_s, cpu_s,
                              instructions, peak_mb, ignite, at)
         VALUES (?1, 'm-1', 'tip', 'tip', ?2, 0, 1, ?3, ?4, 0, 'x', '2026-11-01T00:00:00Z')",
        params![id, family, billions / 17.0, billions * 1e9],
    )
    .unwrap();
    for n in 0..checks {
        conn.execute(
            "INSERT INTO results (check_name, hash, platform, outcome, machine, record, at,
                                  last_lookup)
             VALUES (?1, ?2, '', 'pass', 'm-1', ?3, 'x', 'x')",
            params![format!("{family}:c{n}"), format!("{id}"), id],
        )
        .unwrap();
    }
}

/// The oracle family's commands each start two Java programs: about 720 billion
/// instructions before the first scenario, then about 1.2 billion a scenario.
#[test]
fn a_family_start_up_is_estimated_from_commands_of_several_sizes() {
    let conn = hub::open_in_memory().unwrap();
    for (id, checks) in [(1, 30), (2, 50), (3, 30), (4, 50), (5, 40), (6, 50)] {
        command(&conn, "oracle", id, checks, 720.0 + 1.2 * f64::from(checks));
    }
    // Another family whose name starts the same is not counted.
    command(&conn, "oracle-generated", 7, 3, 1.0);
    let startup = startup(&conn, "oracle").unwrap();
    let billions = startup.billions.unwrap();
    assert!((billions - 720.0).abs() < 1e-6, "{billions}");
    assert!((startup.cpu_s.unwrap() - 720.0 / 17.0).abs() < 1e-6);
    assert_eq!(startup.in_unit("instructions"), startup.billions);

    let reply = stats(&conn, "oracle").unwrap();
    assert_eq!(reply.startup_billions, startup.billions);
    assert_eq!(stats(&conn, "rust").unwrap().startup_billions, None);
}

#[test]
fn a_share_without_its_start_up_keeps_a_twentieth_of_itself() {
    // 50 checks shared a command that cost 780: 720 to start and 1.2 a check.
    assert!((without_startup(15.6, Some(720.0), 50) - 1.2).abs() < 1e-9);
    assert!((without_startup(15.6, Some(2000.0), 50) - 0.78).abs() < 1e-9);
    assert!((without_startup(15.6, None, 50) - 15.6).abs() < 1e-9);
    assert!((without_startup(15.6, Some(720.0), 0) - 15.6).abs() < 1e-9);
}

#[test]
fn costs_keep_the_last_twenty_and_their_median() {
    let mut conn = hub::open_in_memory().unwrap();
    upsert(&mut conn, &[check("rust:a", "rust")]).unwrap();
    for cost in 1..=3 {
        add_cost(&conn, "rust:a", f64::from(cost), "cpu_s", 0).unwrap();
    }
    assert_eq!(
        stats(&conn, "rust").unwrap().checks[0].median_cost,
        Some(2.0)
    );
    add_cost(&conn, "rust:a", 10.0, "cpu_s", 0).unwrap();
    // 1, 2, 3, 10: the median is between 2 and 3.
    assert_eq!(
        stats(&conn, "rust").unwrap().checks[0].median_cost,
        Some(2.5)
    );
    for cost in 100..120 {
        add_cost(&conn, "rust:a", f64::from(cost), "cpu_s", 0).unwrap();
    }
    let json: String = conn
        .query_row("SELECT costs FROM check_costs", [], |row| row.get(0))
        .unwrap();
    let kept: Vec<f64> = serde_json::from_str(&json).unwrap();
    assert_eq!(kept.len(), 20);
    assert!((kept[0] - 100.0).abs() < 1e-9);
    let reply = stats(&conn, "rust").unwrap();
    assert_eq!(reply.checks[0].median_cost, Some(109.5));
    assert_eq!(reply.checks[0].unit, "cpu_s");
}

#[test]
fn a_new_unit_starts_the_costs_over() {
    let mut conn = hub::open_in_memory().unwrap();
    upsert(&mut conn, &[check("rust:a", "rust")]).unwrap();
    add_cost(&conn, "rust:a", 50.0, "cpu_s", 0).unwrap();
    add_cost(&conn, "rust:a", 2.0, "instructions", 0).unwrap();
    let reply = stats(&conn, "rust").unwrap();
    assert_eq!(reply.checks[0].median_cost, Some(2.0));
    assert_eq!(reply.checks[0].unit, "instructions");
}

#[test]
fn a_check_only_its_runs_and_costs_name_is_in_its_family() {
    // Results of a family first listed under Ignite record costs and area counts, but no
    // row in `checks`.
    let mut conn = hub::open_in_memory().unwrap();
    add_cost(&conn, "alloc:a", 1500.0, "instructions", 0).unwrap();
    count_run(&mut conn, "alloc:a", &["crates/x".to_owned()], false, 0).unwrap();
    count_run(&mut conn, "alloc:b", &["crates/x".to_owned()], true, 0).unwrap();
    // Another family whose name starts the same is not counted.
    add_cost(&conn, "alloc-x:c", 1.0, "instructions", 0).unwrap();
    let reply = stats(&conn, "alloc").unwrap();
    let names: Vec<&str> = reply.checks.iter().map(|c| c.check.as_str()).collect();
    assert_eq!(names, ["alloc:a", "alloc:b"]);
    assert_eq!(reply.checks[0].median_cost, Some(1500.0));
    assert_eq!(reply.checks[0].unit, "instructions");
    assert_eq!(reply.checks[0].state, CheckState::On);
    assert_eq!(reply.checks[1].median_cost, None);
    assert!((reply.family_rate - 0.5).abs() < 1e-9);
}

/// Tip verification scores from the record as it stood at the start of the day, so a round's
/// own results do not reorder the next round's selection until the next day. On 2026-12-09
/// each failed round's results rescored the next round, which selected a different slice of
/// the checks, and a broken check whose inputs had not changed was found an hour late.
#[test]
fn the_record_at_the_start_of_a_day_ignores_that_days_results() {
    let mut conn = hub::open_in_memory().unwrap();
    upsert(
        &mut conn,
        &[check("rust:a", "rust"), check("rust:b", "rust")],
    )
    .unwrap();
    let src = vec!["src".to_owned()];
    let (yesterday, today) = (100, 101);
    count_run(&mut conn, "rust:a", &src, false, yesterday).unwrap();
    count_run(&mut conn, "rust:a", &src, true, yesterday).unwrap();
    add_cost(&conn, "rust:a", 10.0, "cpu_s", yesterday).unwrap();
    // Today `rust:a` fails twice more and gets slower, and `rust:b` runs for the first time.
    count_run(&mut conn, "rust:a", &src, true, today).unwrap();
    count_run(&mut conn, "rust:a", &src, true, today).unwrap();
    add_cost(&conn, "rust:a", 50.0, "cpu_s", today).unwrap();
    add_cost(&conn, "rust:a", 50.0, "cpu_s", today).unwrap();
    count_run(&mut conn, "rust:b", &src, true, today).unwrap();

    let frozen = stats_for_day(&conn, "rust", None, today).unwrap();
    let live = stats_for(&conn, "rust", None).unwrap();

    let runs = |reply: &CheckStatsReply, check: &str| {
        let row = reply.checks.iter().find(|row| row.check.as_str() == check);
        let area = row.and_then(|row| row.areas.first());
        (area.map_or(0, |a| a.runs), area.map_or(0, |a| a.failures))
    };
    let cost = |reply: &CheckStatsReply, check: &str| {
        let row = reply.checks.iter().find(|row| row.check.as_str() == check);
        row.and_then(|row| row.median_cost)
    };
    assert_eq!(runs(&frozen, "rust:a"), (2, 1));
    assert_eq!(cost(&frozen, "rust:a"), Some(10.0));
    assert_eq!(runs(&frozen, "rust:b"), (0, 0));
    assert!((frozen.family_rate - 0.5).abs() < 1e-9);
    assert_eq!(runs(&live, "rust:a"), (4, 3));
    assert_eq!(cost(&live, "rust:a"), Some(50.0));
    assert_eq!(runs(&live, "rust:b"), (1, 1));
    // The next day, today's results count.
    let tomorrow = stats_for_day(&conn, "rust", None, today + 1).unwrap();
    assert_eq!(runs(&tomorrow, "rust:a"), (4, 3));
    assert_eq!(cost(&tomorrow, "rust:a"), Some(50.0));
}

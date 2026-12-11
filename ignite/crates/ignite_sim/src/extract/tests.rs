//! The extractor against a small hub database built with the hub's own migrations, and a small
//! repository whose commits carry fixed dates. The window warms up from 2026-12-01 08:00 UTC and
//! measures from 2026-12-03 08:00 UTC to 2026-12-08 08:00 UTC.

use std::path::{Path, PathBuf};
use std::process::Command as Process;

use ignite_core::time::Timestamp;

use crate::scenario::Classify;
use crate::snapshot::Snapshot;

use super::{ExtractArgs, counts, extract};

fn t(text: &str) -> Timestamp {
    Timestamp::parse(text).unwrap()
}

fn git(repo: &Path, date: &str, args: &[&str]) -> String {
    let out = Process::new("git")
        .current_dir(repo)
        .args(args)
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_DATE", date)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

const CONFIG: &str = r#"
[repository]
remote = "origin"
staging = "deliver"
master = "main"
trees = ".worktrees"
checks = "conf/checks"

[hub]
url = "https://hub.example:8443"
project = "demo"

[gate]
threshold = 0.004
seconds = 60

[rules]
report_only = []
protected = ["clippy"]

[machine.alpha]
os = "linux"
tip_build_cores = 3
"#;

/// Commits a file at `date` and returns the commit.
fn commit(repo: &Path, date: &str, path: &str, text: &str, subject: &str) -> String {
    let file = repo.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
    git(repo, date, &["add", "-A"]);
    git(repo, date, &["commit", "-q", "-m", subject]);
    git(repo, date, &["rev-parse", "HEAD"])
}

/// The repository, and its two landed commits: a product change and a test change.
fn repository(dir: &Path) -> (PathBuf, String, String) {
    let repo = dir.join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(
        &repo,
        "2026-11-30T00:00:00Z",
        &["init", "-q", "-b", "deliver"],
    );
    commit(
        &repo,
        "2026-11-30T00:00:00Z",
        "conf/checks/rust.toml",
        "[family.rust]\n",
        "chore: base",
    );
    commit(
        &repo,
        "2026-11-30T00:00:01Z",
        "ignite.toml",
        CONFIG,
        "chore: config",
    );
    let product = commit(
        &repo,
        "2026-12-02T12:00:00Z",
        "engine/src/a.rs",
        "x",
        "feat: a",
    );
    let test = commit(
        &repo,
        "2026-12-03T12:00:00Z",
        "engine/tests/a.rs",
        "x",
        "fix: a test",
    );
    (repo, product, test)
}

fn classify() -> Classify {
    Classify {
        not_product_labels: vec!["regression".to_owned()],
        not_product_label_prefixes: vec!["check:".to_owned()],
        not_product_subjects: vec!["test".to_owned(), "chore".to_owned()],
        product_paths: vec!["engine/".to_owned()],
        not_product_paths: Vec::new(),
        test_path_regex: r"(^|/)tests?(/|\.rs$)".to_owned(),
    }
}
/// Seeds the hub with rows inside the window, and others outside it that must be left out.
fn seed(hub: &Path, product: &str, test: &str) {
    let conn = ignite_store::hub::open(hub).unwrap();
    for sql in [
        commands_sql(product),
        tickets_sql(product, test),
        tips_sql(product),
    ] {
        conn.execute_batch(&sql).unwrap();
    }
}

/// Machines, records and what hangs off them.
fn commands_sql(product: &str) -> String {
    format!(
        r"
INSERT INTO machines (id, name, os, cores, memory_mb, version, last_seen) VALUES
  ('m-1', 'alpha', 'linux', 8, 16384, 'v', '2026-12-05T00:00:00.000Z'),
  ('m-2', 'beta', 'macos', 10, 32768, 'v', '2026-12-05T00:00:00.000Z');
INSERT INTO records (id, machine, ticket, session, tree, verb, class, family, queued_s, wall_s,
                     cpu_s, instructions, peak_mb, outcome, commit_sha, ignite, at) VALUES
  (1, 'm-1', 'T1', 's1', 'tree-1', 'test', 'agent', 'rust', 0, 10, 20, NULL, 100, 'pass', NULL,
   'ign-a', '2026-12-02T10:00:00.000Z'),
  (2, 'm-1', 'T1', 's1', 'tree-1', 'build', 'agent', 'rust', 0, 30, 60, NULL, 100, 'pass', NULL,
   'ign-a', '2026-12-02T10:05:00.000Z'),
  (3, 'm-1', NULL, NULL, NULL, 'audit', 'idle', NULL, 0, 5, 5, NULL, 10, NULL, NULL,
   'ign-a', '2026-12-02T11:00:00.000Z'),
  (4, 'm-1', 'T1', 's1', 'tree-1', 'test', 'agent', 'rust', 0, 10, 20, NULL, 100, 'pass', NULL,
   'ign-a', '2026-11-30T10:00:00.000Z'),
  (5, 'm-2', 'T3', 's2', 'tree-2', 'test', 'agent', 'rust', 0, 20, 20, NULL, 100, 'pass', NULL,
   'ign-b', '2026-12-03T02:30:00.000Z'),
  (6, 'cloud-x', 'T3', 'sc', 'tree', 'check', 'agent', 'rust', 0, 100, 150, NULL, 100, 'fail',
   NULL, 'ign-b', '2026-12-03T00:30:00.000Z'),
  (7, 'm-1', NULL, NULL, NULL, 'tip', 'tip', 'rust', 0, 4, 4, NULL, 10, 'pass', '{product}',
   'ign-c', '2026-12-07T00:00:00.000Z'),
  (8, 'm-1', 'T1', 's1', 'tree-1', 'test', 'agent', 'rust', 0, 10, 20, NULL, 100, 'pass', NULL,
   'ign-d', '2026-12-09T00:00:00.000Z');
INSERT INTO results (check_name, hash, platform, outcome, machine, record, at, last_lookup) VALUES
  ('rust:a', 'h1', '', 'fail', 'm-1', 1, '2026-12-02T10:00:00.000Z', '2026-12-02T10:00:00.000Z'),
  ('rust:b', 'h2', '', 'pass', 'm-1', 1, '2026-12-02T10:00:00.000Z', '2026-12-02T10:00:00.000Z'),
  ('rust:a', 'h3', 'linux', 'fail', 'cloud-x', 6, '2026-12-03T00:30:00.000Z',
   '2026-12-03T00:30:00.000Z'),
  ('rust:c', 'h4', '', 'fail', 'm-1', 4, '2026-11-30T10:00:00.000Z', '2026-11-30T10:00:00.000Z');
INSERT INTO flaky (check_name, hash, commit_sha, machine, at) VALUES
  ('rust:a', 'h1', 'abc', 'm-1', '2026-12-02T10:00:00.000Z');
INSERT INTO compile_units (record, crate_name, mode, instructions, cpu_s, rebuilt) VALUES
  (2, 'x', 'dev', NULL, 5.0, 1), (2, 'y', 'dev', NULL, 3.0, 0);
"
    )
}

/// Tickets, their history and edges, and the fleet changes.
fn tickets_sql(product: &str, test: &str) -> String {
    format!(
        r#"
INSERT INTO tickets (id, parent, title, body, type, labels, created_at, created_by, updated_at,
                     closed_at, landed_at, landed, allocation, version) VALUES
  ('E1', NULL, 'Epic', 'SECRET BODY', 'epic', '[]', '2026-11-20T00:00:00.000Z', 'p',
   '2026-11-20T00:00:00.000Z', NULL, NULL, NULL, 500, 1),
  ('T1', 'E1', 'One', 'SECRET BODY', 'task', '[]', '2026-12-02T00:00:00.000Z', 'p',
   '2026-12-02T12:00:00.000Z', '2026-12-02T12:00:00.000Z', '2026-12-02T12:00:00.000Z',
   '{{"commits":["{product}"],"files":["engine/src/a.rs"],"note":"SECRET NOTE"}}', NULL, 1),
  ('T2', NULL, 'Two', '', 'task', '["regression"]', '2026-12-02T00:00:00.000Z', 'p',
   '2026-12-02T00:00:00.000Z', '2026-12-02T13:00:00.000Z', '2026-12-02T13:00:00.000Z',
   '{{"commits":["{product}"],"files":["engine/src/a.rs"]}}', NULL, 1),
  ('T3', NULL, 'Three', '', 'task', '[]', '2026-12-02T00:00:00.000Z', 'p',
   '2026-12-02T00:00:00.000Z', NULL, '2026-12-03T12:00:00.000Z',
   '{{"commits":["{test}"],"files":["engine/tests/a.rs"]}}', NULL, 1),
  ('T4', NULL, 'Four', '', 'task', '[]', '2026-11-20T00:00:00.000Z', 'p',
   '2026-11-25T00:00:00.000Z', '2026-11-25T00:00:00.000Z', NULL, NULL, NULL, 1),
  ('T5', NULL, 'Five', '', 'task', '[]', '2026-12-09T00:00:00.000Z', 'p',
   '2026-12-09T00:00:00.000Z', NULL, NULL, NULL, NULL, 1),
  ('T6', NULL, 'Six', '', 'task', '[]', '2026-11-20T00:00:00.000Z', 'p',
   '2026-12-10T00:00:00.000Z', '2026-12-10T00:00:00.000Z', '2026-12-10T00:00:00.000Z',
   '{{"commits":["{product}"],"files":["engine/src/a.rs"]}}', NULL, 1),
  ('T7', NULL, 'Regression', '', 'task', '["regression"]', '2026-12-02T14:00:00.000Z', 'p',
   '2026-12-03T00:00:00.000Z', '2026-12-03T00:00:00.000Z', NULL, NULL, NULL, 1);
INSERT INTO history (ticket, seq, actor, at, change) VALUES
  ('E1', 1, 'p', '2026-11-25T00:00:00.000Z', '{{"allocation":[100,300]}}'),
  ('E1', 2, 'p', '2026-12-04T00:00:00.000Z', '{{"allocation":[300,500],"body":["a","SECRET"]}}'),
  ('T1', 10, 's1', '2026-12-02T09:00:00.000Z',
   '{{"claimed_at":[null,"2026-12-02T09:00:00.000Z"],"machine":[null,"m-1"],"status":["open","in_progress"],"assignee":[null,"s1"]}}'),
  ('T1', 11, 's1', '2026-12-02T09:00:00.000Z', '{{"provider":[null,"claude"],"session":[null,"s1"]}}'),
  ('T1', 12, 's1', '2026-12-02T12:00:00.000Z', '{{"landed":[null,{{"commits":["{product}"],"note":"SECRET NOTE"}}]}}'),
  ('T1', 13, 's1', '2026-12-02T12:00:00.000Z',
   '{{"status":["in_progress","closed"],"claimed_at":["2026-12-02T09:00:00.000Z",null]}}'),
  ('T3', 20, 'sc', '2026-12-03T00:00:00.000Z',
   '{{"claimed_at":[null,"2026-12-03T00:00:00.000Z"],"machine":[null,"cloud-x"],"session":[null,"sc"],"provider":[null,"claude"]}}'),
  ('T3', 21, 'sc', '2026-12-03T01:00:00.000Z',
   '{{"claimed_at":["2026-12-03T00:00:00.000Z",null],"status":["in_progress","open"]}}'),
  ('T3', 22, 's2', '2026-12-03T02:00:00.000Z',
   '{{"claimed_at":[null,"2026-12-03T02:00:00.000Z"],"machine":[null,"m-2"],"session":[null,"s2"],"provider":[null,"codex"]}}'),
  ('T3', 23, 'hub', '2026-12-03T03:00:00.000Z', '{{"claimed_at":["2026-12-03T02:00:00.000Z",null]}}'),
  ('T3', 24, 'hub', '2026-12-04T00:00:00.000Z',
   '{{"metadata":[{{"reverted":null}},{{"reverted":{{"checks":["rust:a"],"landed":["{test}"],"revert":"rev1"}}}}]}}'),
  ('T3', 25, 's3', '2026-12-07T00:00:00.000Z',
   '{{"claimed_at":[null,"2026-12-07T00:00:00.000Z"],"machine":[null,"m-1"],"session":[null,"s3"],"provider":[null,"claude"]}}'),
  ('T6', 30, 's9', '2026-11-28T00:00:00.000Z',
   '{{"claimed_at":[null,"2026-11-28T00:00:00.000Z"],"machine":[null,"m-1"],"session":[null,"s9"]}}'),
  ('T6', 31, 's9', '2026-11-29T00:00:00.000Z', '{{"claimed_at":["2026-11-28T00:00:00.000Z",null]}}');
INSERT INTO edges (src, dst, kind) VALUES ('T1', 'T3', 'blocks'), ('T1', 'T4', 'blocks'),
  ('T2', 'T3', 'related');
INSERT INTO fleet_changes (at, actor, summary, settings) VALUES
  ('2026-11-30T00:00:00.000Z', 'p', 'set',
   '{{"machines":{{"alpha":{{"state":"active"}},"beta":{{"state":"active"}}}}}}'),
  ('2026-12-04T00:00:00.000Z', 'p', 'beta: checks-only',
   '{{"machines":{{"alpha":{{"state":"active"}},"beta":{{"state":"checks-only"}}}}}}'),
  ('2026-12-05T00:00:00.000Z', 'beta', 'beta: stopped s2 on T3, its work is saved; by the hub',
   '{{"machines":{{"alpha":{{"state":"active"}},"beta":{{"state":"checks-only"}}}}}}');
"#
    )
}

/// Machine snapshots, tip verification, repairs and checks.
fn tips_sql(product: &str) -> String {
    format!(
        r#"
INSERT INTO machine_snapshots (machine, at, cpu_percent, queued_cores, idle_workers,
    working_workers, stalled_workers, down_workers, ready_tickets, capacity) VALUES
  ('m-1', '2026-11-30T00:00:00.000Z', 10, 0, 9, 9, 0, 0, 9,
   '{{"logical_cores":64,"physical_cores":64,"memory_mb":1,"running_workers":9}}'),
  ('m-1', '2026-12-02T00:00:00.000Z', 50, 0, 1, 2, 0, 0, 4,
   '{{"logical_cores":8,"physical_cores":6,"memory_mb":16000,"running_workers":2,"outside_cores":1,"build_space":{{"slots":4}}}}'),
  ('m-1', '2026-12-03T00:00:00.000Z', 70, 0, 0, 3, 0, 0, 5,
   '{{"logical_cores":8,"physical_cores":6,"memory_mb":16000,"running_workers":3,"outside_cores":2,"build_space":{{"slots":4}}}}');
INSERT INTO tips (commit_sha, seen, verified, state) VALUES
  ('{product}', '2026-12-02T12:00:00.000Z', '2026-12-02T13:00:00.000Z', 'verified'),
  ('late', '2026-12-07T00:00:00.000Z', '2026-12-09T00:00:00.000Z', 'verified'),
  ('old', '2026-11-29T00:00:00.000Z', '2026-11-29T01:00:00.000Z', 'verified');
INSERT INTO tip_rounds (id, commit_sha, machine, at, wall_s, ran, cached, checks_s, listing_s,
                        building_s, waiting_s) VALUES
  (1, '{product}', 'm-1', '2026-12-02T13:00:00.000Z', 60, 3, 1, 30, 10, 15, 5),
  (2, 'old', 'm-1', '2026-11-29T01:00:00.000Z', 60, 3, 1, 30, 10, 15, 5);
INSERT INTO tip_round_spans (round, family, phase, start_s, end_s) VALUES
  (1, 'rust', 'build', 0, 15), (2, 'rust', 'build', 0, 15);
INSERT INTO tip_costs (commit_sha, family, claim_seconds, costs, at) VALUES
  ('{product}', 'rust', 12, '{{"rust:a":2.5}}', '2026-12-02T13:00:00.000Z');
INSERT INTO regressions (check_name, ticket, first_bad, last_good, state, culprit_ticket) VALUES
  ('rust:a', 'T7', '{product}', 'base', 'fixed', 'T1'), ('rust:z', 'T4', 'x', 'y', 'fixed', NULL);
INSERT INTO check_fix_outcomes (close_seq, check_name, ticket, at, outcome, source) VALUES
  (1, 'rust:a', 'T7', '2026-12-03T00:00:00.000Z', 'product', 'regression');
INSERT INTO emergency_history (at, kind, ticket) VALUES
  ('2026-12-05T00:00:00.000Z', 'declare', 'J1'), ('2026-11-01T00:00:00.000Z', 'declare', 'J0');
INSERT INTO checks (name, family, kind, state, check_group) VALUES
  ('rust:a', 'rust', 'regression', 'on', 'g'), ('rust:b', 'rust', 'regression', 'off', 'g'),
  ('clippy:x', 'clippy', 'regression', 'on', 'g');
INSERT INTO check_costs (check_name, costs, median, unit) VALUES ('rust:a', '[]', 2.0, 'cpu_s');
INSERT INTO check_state_changes (check_name, state, previous, actor, machine, note, at) VALUES
  ('rust:b', 'off', 'on', 'p', 'm-1', 'n', '2026-12-05T00:00:00.000Z');
INSERT INTO check_stats (check_name, area, runs, failures) VALUES
  ('rust:a', 'engine/src', 10, 2), ('rust:a', 'engine/x', 5, 0), ('rust:b', 'engine/src', 7, 0),
  ('clippy:x', 'engine/src', 3, 0);
INSERT INTO check_run_days (day, check_name, stage, runs, failures, cpu_s) VALUES
  ('2026-12-02', 'rust:a', 'tip', 3, 1, 9.0), ('2026-11-20', 'rust:a', 'tip', 3, 1, 9.0);
"#
    )
}

/// Extracts the seeded hub in a folder of its own, `name`, and writes the snapshot there.
fn extracted(name: &str) -> (Snapshot, PathBuf, String, String) {
    let dir = ignite_core::test_files::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (repo, product, test) = repository(&dir);
    let hub = dir.join("hub.db");
    seed(&hub, &product, &test);
    let args = ExtractArgs {
        hub,
        repo,
        warmup_from: t("2026-12-01T08:00:00Z"),
        from: t("2026-12-03T08:00:00Z"),
        to: t("2026-12-08T08:00:00Z"),
        classify: classify(),
        now: t("2026-12-11T00:00:00Z"),
    };
    let (snapshot, timings) = extract(&args, &mut || 0.0).unwrap();
    assert!(!timings.is_empty());
    let out = dir.join("snapshot.db");
    snapshot.write(&out).unwrap();
    (snapshot, out, product, test)
}

/// Each row of `rows` as one line, for comparison with the expected lines.
fn lines<T>(rows: &[T], line: impl Fn(&T) -> String) -> Vec<String> {
    rows.iter().map(line).collect()
}

#[test]
fn reads_the_configuration_at_both_ends_of_the_window() {
    let (s, _, _, test) = extracted("sim-extract-meta");
    assert_eq!(s.meta.ignite_commit, "ign-c");
    assert_eq!(s.meta.repository_commit, test);
    assert_eq!(s.meta.extracted, t("2026-12-11T00:00:00Z"));
    let paths = lines(&s.manifests, |m| format!("{} {}", m.moment, m.path));
    assert_eq!(
        paths,
        [
            "warmup ignite.toml",
            "warmup conf/checks/rust.toml",
            "to ignite.toml",
            "to conf/checks/rust.toml",
        ]
    );
}

#[test]
fn commands_failures_and_builds_are_those_of_the_window() {
    let (s, ..) = extracted("sim-extract-commands");
    // Record 3 is an audit of no ticket, 4 is before the warm-up and 8 after the window.
    let commands = lines(&s.commands, |c| {
        format!("{} {} {}", c.id, c.machine, c.started)
    });
    assert_eq!(
        commands,
        [
            "1 alpha 2026-12-02T09:59:50.000Z",
            "2 alpha 2026-12-02T10:04:30.000Z",
            "5 beta 2026-12-03T02:29:40.000Z",
            "6 cloud-x 2026-12-03T00:28:20.000Z",
            "7 alpha 2026-12-06T23:59:56.000Z",
        ]
    );
    // The failure of record 4 is outside the window; the first failure's rerun passed.
    let failures = lines(&s.failures, |f| {
        format!(
            "{} {} {} {} {:?}",
            f.command, f.check_name, f.family, f.flaky, f.platform
        )
    });
    assert_eq!(
        failures,
        [
            "1 rust:a rust true None",
            "6 rust:a rust false Some(\"linux\")"
        ]
    );
    let builds = lines(&s.builds, |b| {
        format!(
            "{} {} {} {} {}",
            b.command, b.units, b.rebuilt, b.rebuilt_cpu_s, b.total_cpu_s
        )
    });
    assert_eq!(builds, ["2 2 1 5 8"]);
}

#[test]
fn tickets_edges_and_allocations_are_those_live_in_the_window() {
    let (s, _, product, _) = extracted("sim-extract-tickets");
    // T4 closed before the warm-up and T5 was created after the window. T6 closed and landed
    // after it, so it is open with nothing landed. T3 landed only a test file.
    let tickets = lines(&s.tickets, |t| {
        format!(
            "{} {:?} product={} closed={} areas={:?}",
            t.id,
            t.epic,
            t.product,
            t.closed.is_some(),
            t.areas
        )
    });
    assert_eq!(
        tickets,
        [
            "E1 None product=false closed=false areas=[]",
            "T1 Some(\"E1\") product=true closed=true areas=[\"engine/src\"]",
            "T2 None product=false closed=true areas=[\"engine/src\"]",
            "T3 None product=false closed=false areas=[\"engine/tests\"]",
            "T6 None product=false closed=false areas=[]",
            "T7 None product=false closed=true areas=[]",
        ]
    );
    assert_eq!(s.tickets[1].commits, [product]);
    let edges = lines(&s.edges, |e| format!("{} {}", e.ticket, e.depends_on));
    assert_eq!(edges, ["T1 T3"]);
    let allocations = lines(&s.allocations, |a| {
        format!("{} {} {}", a.epic, a.at, a.allocation)
    });
    assert_eq!(
        allocations,
        [
            "E1 2026-12-01T08:00:00.000Z 300",
            "E1 2026-12-04T00:00:00.000Z 500"
        ]
    );
}

#[test]
fn claims_end_as_their_history_says() {
    let (s, ..) = extracted("sim-extract-claims");
    // T6's claim ended before the warm-up; T3's last claim outlasts the window.
    let claims = lines(&s.claims, |c| {
        let ended = c.ended.map_or_else(|| "-".to_owned(), |e| e.to_string());
        format!(
            "{} {} {} {} {} {} {ended}",
            c.ticket, c.session, c.machine, c.provider, c.claimed, c.how
        )
    });
    assert_eq!(
        claims,
        [
            "T1 s1 alpha claude 2026-12-02T09:00:00.000Z landed 2026-12-02T12:00:00.000Z",
            "T3 sc cloud-x claude 2026-12-03T00:00:00.000Z released 2026-12-03T01:00:00.000Z",
            "T3 s2 beta codex 2026-12-03T02:00:00.000Z stopped 2026-12-03T03:00:00.000Z",
            "T3 s3 alpha claude 2026-12-07T00:00:00.000Z open -",
        ]
    );
}

#[test]
fn machines_take_their_facts_from_the_window() {
    let (s, ..) = extracted("sim-extract-machines");
    // Beta took 20 s for the command alpha took 10 s for, so it has half alpha's speed. Alpha's
    // snapshot from before the warm-up, with 9 workers, is left out.
    // Beta has no setting, so its tip cores are derived from its 10 physical cores.
    let machines = lines(&s.machines, |m| {
        format!(
            "{} {} cores={} workers={} slots={} tip={} speed={:.2}",
            m.name,
            m.kind,
            m.logical_cores,
            m.worker_slots,
            m.tree_slots,
            m.tip_build_cores,
            m.speed
        )
    });
    assert_eq!(
        machines,
        [
            "alpha fleet cores=8 workers=3 slots=4 tip=3 speed=1.00",
            "beta fleet cores=10 workers=0 slots=0 tip=3 speed=0.50",
            "cloud-x cloud cores=2 workers=1 slots=1 tip=0 speed=1.00",
        ]
    );
    let states = lines(&s.machine_states, |m| {
        format!(
            "{} {} {} {:?}",
            m.machine,
            m.state,
            m.began,
            m.ended.map(|e| e.to_string())
        )
    });
    assert_eq!(
        states,
        [
            "alpha active 2026-12-01T08:00:00.000Z None",
            "beta active 2026-12-01T08:00:00.000Z Some(\"2026-12-04T00:00:00.000Z\")",
            "beta checks-only 2026-12-04T00:00:00.000Z None",
        ]
    );
    let load = lines(&s.outside_load, |l| {
        format!("{} {} {}", l.machine, l.at, l.outside_cores)
    });
    assert_eq!(
        load,
        [
            "alpha 2026-12-02T00:00:00.000Z 1",
            "alpha 2026-12-03T00:00:00.000Z 2"
        ]
    );
}

#[test]
fn tips_and_repairs_are_those_of_the_window() {
    let (s, _, product, _) = extracted("sim-extract-tips");
    let tips = lines(&s.tips, |t| {
        format!("{} {} {}", t.commit_sha, t.state, t.verified.is_some())
    });
    assert_eq!(
        tips,
        [
            format!("{product} verified true"),
            "late verifying false".to_owned()
        ]
    );
    let rounds = lines(&s.tip_rounds, |r| format!("{} {}", r.id, r.machine));
    assert_eq!(rounds, ["1 alpha"]);
    assert_eq!(lines(&s.tip_round_spans, |r| r.round.to_string()), ["1"]);
    assert_eq!(
        lines(&s.tip_costs, |c| format!("{:?}", c.costs)),
        ["{\"rust:a\": 2.5}"]
    );
    // The regression of rust:z belongs to T4, closed before the warm-up.
    let regressions = lines(&s.regressions, |r| {
        format!(
            "{} {} {:?}",
            r.check_name,
            r.state,
            r.closed.map(|c| c.to_string())
        )
    });
    assert_eq!(
        regressions,
        ["rust:a fixed Some(\"2026-12-03T00:00:00.000Z\")"]
    );
    assert_eq!(lines(&s.fix_outcomes, |f| f.ticket.clone()), ["T7"]);
    assert_eq!(
        lines(&s.emergencies, |e| format!("{:?}", e.ticket)),
        ["Some(\"J1\")"]
    );
    assert_eq!(lines(&s.flakes, |f| f.machine.clone()), ["alpha"]);
    let reverts = lines(&s.reverts, |r| {
        format!("{} {} {:?} {}", r.culprit, r.revert, r.check_name, r.reason)
    });
    assert_eq!(reverts, ["T3 rev1 Some(\"rust:a\") open"]);
}

#[test]
fn checks_are_as_they_were_at_the_warm_up() {
    let (s, ..) = extracted("sim-extract-checks");
    // rust:b was switched off after the warm-up began, and clippy is protected.
    let checks = lines(&s.checks, |c| {
        format!(
            "{} {} {:?} {} {}",
            c.name, c.state, c.median_cost, c.unit, c.protected
        )
    });
    assert_eq!(
        checks,
        [
            "clippy:x on None cpu_s true",
            "rust:a on Some(2.0) cpu_s false",
            "rust:b on None cpu_s false",
        ]
    );
    assert_eq!(lines(&s.check_states, |c| c.state.clone()), ["off"]);
    assert_eq!(lines(&s.check_days, |d| d.day.clone()), ["2026-12-02"]);
    // rust:a failed, so its areas are its own; the others are summed by family and area.
    let areas = lines(&s.check_areas, |a| {
        format!(
            "{:?} {} {} {} {} {}",
            a.check_name, a.family, a.area, a.runs, a.failures, a.checks
        )
    });
    assert_eq!(
        areas,
        [
            "Some(\"rust:a\") rust engine/src 10 2 1",
            "Some(\"rust:a\") rust engine/x 5 0 1",
            "None clippy engine/src 3 0 1",
            "None rust engine/src 7 0 1",
        ]
    );
}

#[test]
fn the_snapshot_holds_no_ticket_text_and_reads_back_as_written() {
    let (s, out, ..) = extracted("sim-extract-file");
    let bytes = std::fs::read(&out).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains("SECRET"));
    assert_eq!(Snapshot::open(&out).unwrap(), s);
    assert_eq!(counts(&s).len(), 26);
}

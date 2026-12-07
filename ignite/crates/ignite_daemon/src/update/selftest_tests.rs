use std::sync::atomic::{AtomicU32, Ordering};

use ignite_core::fakes::FakeLauncher;
use ignite_core::traits::RunResult;

use super::*;

fn tempdir() -> PathBuf {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let dir = ignite_core::test_files::temp_dir().join(format!(
        "ignite-selftest-test-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A repository with a small `ignite.toml` and one check manifest.
/// The real `ignite.toml` and manifests are parsed by `ignite_core`'s tests; reading them here
/// would make every test of this crate rerun whenever a check manifest changes.
fn repository() -> PathBuf {
    let repo = tempdir();
    std::fs::write(
        repo.join("ignite.toml"),
        "[repository]\nremote = \"origin\"\nstaging = \"staging\"\nmaster = \"master\"\n\
         trees = \".trees\"\nchecks = \"manifests\"\n\n[hub]\nurl = \"https://hub\"\n\
         project = \"p\"\n\n[gate]\nthreshold = 0.1\ncap = 10\n",
    )
    .unwrap();
    let checks = repo.join("manifests");
    std::fs::create_dir_all(&checks).unwrap();
    std::fs::write(
        checks.join("py.toml"),
        "[family.py]\nkind = \"regression\"\nadapter = \"jsonl\"\nplatforms = \"any\"\n\
         list = \"l\"\nrun = \"r\"\ninputs = [\"src/**\"]\n",
    )
    .unwrap();
    repo
}

fn home_with_database() -> Home {
    let home = Home { root: tempdir() };
    let conn = ignite_store::local::open(&home.root.join("daemon.db")).unwrap();
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('selftest-marker', 'kept')",
        [],
    )
    .unwrap();
    home
}

#[test]
fn a_repository_that_parses_and_a_database_that_migrates_pass() {
    let repo = repository();
    let home = home_with_database();
    check(&repo, &home).unwrap();
}

#[test]
fn a_machine_with_no_database_yet_passes() {
    let repo = repository();
    let home = Home { root: tempdir() };
    check(&repo, &home).unwrap();
    assert!(!home.root.join("daemon.db").exists());
}

#[test]
fn a_manifest_that_does_not_parse_fails() {
    let repo = repository();
    std::fs::write(repo.join("manifests/broken.toml"), "[family.x\nnot toml").unwrap();
    let error = check(&repo, &home_with_database()).unwrap_err();
    assert!(error.contains("broken.toml"), "{error}");
}

#[test]
fn an_ignite_toml_that_does_not_parse_fails() {
    let repo = repository();
    std::fs::write(repo.join("ignite.toml"), "[repository\n").unwrap();
    assert!(check(&repo, &home_with_database()).is_err());
}

#[test]
fn a_database_newer_than_the_build_fails_and_is_not_changed() {
    let repo = repository();
    let home = home_with_database();
    let live = home.root.join("daemon.db");
    {
        let conn = rusqlite::Connection::open(&live).unwrap();
        conn.execute(
            "UPDATE meta SET value = '999999' \
             WHERE key IN ('schema_version', 'min_reader_version')",
            [],
        )
        .unwrap();
    }
    let before = std::fs::read(&live).unwrap();
    let error = check(&repo, &home).unwrap_err();
    assert!(error.contains("migrations fail"), "{error}");
    assert_eq!(std::fs::read(&live).unwrap(), before);
}

#[test]
fn a_cli_slot_with_an_undecodable_state_fails_and_is_not_changed() {
    let repo = repository();
    let home = home_with_database();
    let live = home.root.join("daemon.db");
    {
        let conn = rusqlite::Connection::open(&live).unwrap();
        conn.execute(
            "INSERT INTO cli_slots (app, slot, state) VALUES ('claude', 3, 'dreaming')",
            [],
        )
        .unwrap();
    }
    let error = check(&repo, &home).unwrap_err();
    assert!(
        error.contains("cli_slots") && error.contains("slot 3") && error.contains("dreaming"),
        "{error}"
    );
}

#[test]
fn the_migrations_run_on_a_copy_and_leave_the_live_database_alone() {
    let home = Home { root: tempdir() };
    let live = home.root.join("daemon.db");
    // An old database: only the first migration applied.
    {
        let mut conn = rusqlite::Connection::open(&live).unwrap();
        ignite_store::migrate::apply(&mut conn, &ignite_store::local::MIGRATIONS[..1]).unwrap();
    }
    let before = std::fs::read(&live).unwrap();
    migrate_a_copy(&live).unwrap();
    assert_eq!(std::fs::read(&live).unwrap(), before);
    let conn = rusqlite::Connection::open(&live).unwrap();
    assert_eq!(ignite_store::migrate::version(&conn).unwrap(), 1);
}

#[test]
fn the_in_memory_copy_omits_large_cache_tables_and_keeps_all_cli_rows() {
    let home = home_with_database();
    let live = home.root.join("daemon.db");
    {
        let conn = rusqlite::Connection::open(&live).unwrap();
        // Populate omitted cache/history tables.
        conn.execute(
            "INSERT INTO results (check_name, hash, platform, outcome, at) \
             VALUES ('c', 'h', 'macos', 'pass', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO handles (id, verb, state, started_at) \
             VALUES ('H-1', 'run', 'done', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO listings (family, hash, listing, at) \
             VALUES ('rust', 'h', '[]', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO check_sightings (session, check_name, verb, outcome, at) \
             VALUES ('s-1', 'c', 'test', 'pass', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
        // Populate more than OTHER_TABLE_ROW_LIMIT rows in a non-CLI table and in a CLI table.
        let tx = conn.unchecked_transaction().unwrap();
        for i in 0..=(OTHER_TABLE_ROW_LIMIT + 5) {
            tx.execute(
                "INSERT INTO passes (family, command, wall_s, at) \
                 VALUES (?1, 'run', 1.0, '2026-01-01T00:00:00Z')",
                [format!("fam-{i}")],
            )
            .unwrap();
            tx.execute(
                "INSERT INTO cli_messages (session, text, queued_at) \
                 VALUES ('s-1', ?1, '2026-01-01T00:00:00Z')",
                [format!("msg-{i}")],
            )
            .unwrap();
        }
        tx.commit().unwrap();
    }

    let copy = copy_to_memory(&live).unwrap();
    let count = |table: &str| -> i64 {
        copy.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .unwrap()
    };
    for table in OMITTED_DATA_TABLES {
        assert_eq!(count(table), 0, "{table} rows should be omitted");
    }
    assert_eq!(count("passes"), OTHER_TABLE_ROW_LIMIT as i64);
    assert_eq!(count("cli_messages"), (OTHER_TABLE_ROW_LIMIT + 6) as i64);
    assert!(count("meta") >= 2);

    // And full selftest passes without creating any scratch files on disk.
    migrate_a_copy(&live).unwrap();
}

fn finished(exit: Option<i32>, hung: bool, output: &str) -> RunResult {
    let dir = tempdir();
    let path = dir.join("output.log");
    std::fs::write(&path, output).unwrap();
    RunResult {
        exit,
        output: path,
        usage: ignite_core::protocol::Usage::default(),
        hung,
    }
}

fn supervised(launcher: &Arc<FakeLauncher>) -> SupervisedSelftest {
    SupervisedSelftest {
        launcher: launcher.clone(),
        repo: PathBuf::from("/repo"),
    }
}

#[test]
fn the_selftest_runs_the_new_executable_in_the_checkout() {
    let launcher = Arc::new(FakeLauncher::default());
    launcher.script(&["/bin/new"], finished(Some(0), false, "selftest passed\n"));
    let output = supervised(&launcher).run(Path::new("/bin/new")).unwrap();
    assert_eq!(output, "selftest passed\n");
    let runs = launcher.runs();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].args, ["/bin/new", "internal", "selftest"]);
    assert_eq!(runs[0].cwd, PathBuf::from("/repo"));
}

#[test]
fn a_failing_or_hung_selftest_is_an_error_with_its_output() {
    let launcher = Arc::new(FakeLauncher::default());
    launcher.script(
        &["/bin/bad"],
        finished(Some(1), false, "ignite selftest: no manifest\n"),
    );
    let error = supervised(&launcher)
        .run(Path::new("/bin/bad"))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("exit 1") && error.contains("no manifest"),
        "{error}"
    );

    launcher.script(&["/bin/hung"], finished(None, true, "waiting\n"));
    let error = supervised(&launcher)
        .run(Path::new("/bin/hung"))
        .unwrap_err()
        .to_string();
    assert!(error.contains("was ended"), "{error}");
}

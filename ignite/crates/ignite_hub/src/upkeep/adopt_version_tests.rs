//! The hub's version follows the release the daemon on its machine asks it to report.

use ignite_core::ids::Commit;
use ignite_store::hub;

use super::adopt_version::{self, FILE};
use super::tests::start;
use super::Upkeep;
use crate::routes::dispatch::{HUB_VERSION, set_hub_version};

fn stored(conn: &rusqlite::Connection) -> String {
    conn.query_row(
        "SELECT value FROM meta WHERE key = ?1",
        [HUB_VERSION],
        |row| row.get(0),
    )
    .unwrap()
}

fn hub_dir() -> std::path::PathBuf {
    let dir = ignite_core::test_files::temp_dir().join(format!(
        "ignite-adopt-version-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_stored_hub_version_follows_the_adopted_version_file() {
    let dir = hub_dir();
    let mut conn = hub::open_in_memory().unwrap();
    set_hub_version(&conn, "a1b2c3d").unwrap();
    let mut upkeep = Upkeep::new(None).unwrap().with_hub_dir(dir.clone());
    let now = ignite_core::traits::Clock::now(&start());

    // No file: the hub keeps the version it started with.
    let report = upkeep.pass(&mut conn, now).unwrap();
    assert_eq!(report.adopted_version, None);
    assert_eq!(stored(&conn), "a1b2c3d");

    adopt_version::ask(&dir, &Commit::new("e4f5a6b").unwrap()).unwrap();
    let report = upkeep.pass(&mut conn, now).unwrap();
    assert_eq!(report.adopted_version.as_deref(), Some("e4f5a6b"));
    assert_eq!(stored(&conn), "e4f5a6b");
    // Taken on once; the next pass finds nothing new.
    let report = upkeep.pass(&mut conn, now).unwrap();
    assert_eq!(report.adopted_version, None);

    // A hub that restarts forgets the file before it records its own version.
    adopt_version::forget(&dir).unwrap();
    assert!(!dir.join(FILE).exists());
    adopt_version::forget(&dir).unwrap();
}

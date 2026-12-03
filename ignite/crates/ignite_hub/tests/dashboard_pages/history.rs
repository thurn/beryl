//! The changelog reads metadata changes in both stored forms: both whole maps (older rows) and
//! only the keys that differ (newer rows).

use super::seeded;

#[test]
fn the_changelog_reads_partial_and_whole_metadata_changes() {
    let hub = seeded();
    hub.conn
        .execute_batch(
            r#"INSERT INTO history VALUES ('TQ44S.7.24', 4994, 'hub', '2026-11-16T19:40:00.000Z',
                 '{"metadata": [{"tell": null}, {"tell": 1}]}');
               INSERT INTO history VALUES ('TQ44S.7.24', 4995, 'hub', '2026-11-16T19:41:00.000Z',
                 '{"metadata": [{"big": [1], "tell": 1}, {"big": [1], "tell": 2}]}');
               INSERT INTO history VALUES ('TQ44S.7.24', 4996, 'Derek', '2026-11-16T19:42:00.000Z',
                 '{"status": ["in_progress", "blocked"], "metadata": [{"tell": 2}, {"tell": null}]}');"#,
        )
        .unwrap();
    let page = hub.text("/TQ44S.7.24");
    assert!(page.contains("2 bookkeeping updates by Ignite"), "{page}");
    assert!(page.contains("changed status to"));
}

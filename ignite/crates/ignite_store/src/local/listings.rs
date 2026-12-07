//! The machine's copy of check family listings, by family and listing hash, used before the
//! hub is asked.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use ignite_core::time::Timestamp;

use crate::Result;

/// How many listings of one family are kept on this machine; older ones are forgotten. A single
/// machine needs fewer than the hub's shared cache (`hub::listings::KEPT` is 8).
pub const KEPT: i64 = 4;

/// Listings older than this many days are forgotten by [`prune`], so retired or unused check
/// families do not stay in the local database forever.
pub const KEEP_DAYS: f64 = 7.0;

/// The listing stored for `family` under `hash`, if any.
pub fn get(conn: &Connection, family: &str, hash: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT listing FROM listings WHERE family = ?1 AND hash = ?2",
            params![family, hash],
            |row| row.get(0),
        )
        .optional()?)
}

/// The newest listing stored for `family` under any hash, if any.
pub fn latest(conn: &Connection, family: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT listing FROM listings WHERE family = ?1 ORDER BY at DESC, rowid DESC LIMIT 1",
            params![family],
            |row| row.get(0),
        )
        .optional()?)
}

/// Stores a listing, replacing one under the same family and hash, and forgets all but the
/// [`KEPT`] newest listings of the family.
pub fn put(conn: &Connection, family: &str, hash: &str, listing: &str, at: &str) -> Result<()> {
    conn.execute(
        "INSERT OR REPLACE INTO listings (family, hash, listing, at) VALUES (?1, ?2, ?3, ?4)",
        params![family, hash, listing, at],
    )?;
    conn.execute(
        "DELETE FROM listings WHERE family = ?1 AND rowid NOT IN \
         (SELECT rowid FROM listings WHERE family = ?1 ORDER BY at DESC, rowid DESC LIMIT ?2)",
        params![family, KEPT],
    )?;
    Ok(())
}

/// Forgets all but the [`KEPT`] newest listings of each family, and any listing older than
/// [`KEEP_DAYS`] days; returns how many listings were deleted.
pub fn prune(conn: &Connection, now: Timestamp) -> Result<u64> {
    let cutoff = now.plus_seconds(-KEEP_DAYS * 86_400.0).to_string();
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let excess = tx.execute(
        "DELETE FROM listings WHERE rowid IN (
           SELECT rowid FROM (
             SELECT rowid, row_number() OVER (
               PARTITION BY family ORDER BY at DESC, rowid DESC) AS newest
             FROM listings)
           WHERE newest > ?1)",
        params![KEPT],
    )?;
    let expired = tx.execute("DELETE FROM listings WHERE at < ?1", params![cutoff])?;
    tx.commit()?;
    Ok((excess + expired) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local::open_in_memory;

    #[test]
    fn a_listing_is_found_by_family_and_hash_and_old_ones_are_forgotten() {
        let conn = open_in_memory().unwrap();
        put(&conn, "unit", "h0", "[0]", "2026-11-01T00:00:00.000Z").unwrap();
        assert_eq!(get(&conn, "unit", "h0").unwrap().as_deref(), Some("[0]"));
        assert_eq!(get(&conn, "unit", "h1").unwrap(), None);
        assert_eq!(get(&conn, "other", "h0").unwrap(), None);
        put(&conn, "other", "h0", "[x]", "2026-11-01T00:00:00.000Z").unwrap();
        for n in 1..=KEPT {
            let at = format!("2026-11-02T00:00:{n:02}.000Z");
            put(&conn, "unit", &format!("h{n}"), "[n]", &at).unwrap();
        }
        assert_eq!(
            get(&conn, "unit", "h0").unwrap(),
            None,
            "the oldest is gone"
        );
        assert!(get(&conn, "unit", &format!("h{KEPT}")).unwrap().is_some());
        assert!(get(&conn, "other", "h0").unwrap().is_some(), "per family");
        assert_eq!(latest(&conn, "unit").unwrap().as_deref(), Some("[n]"));
        assert_eq!(latest(&conn, "other").unwrap().as_deref(), Some("[x]"));
        assert_eq!(latest(&conn, "none").unwrap(), None);
    }

    #[test]
    fn prune_enforces_per_family_cap_and_age_limit() {
        let conn = open_in_memory().unwrap();
        let start: Timestamp = "2026-11-01T00:00:00.000Z".parse().unwrap();
        // Insert more than KEPT rows directly, as a database from before KEPT was lowered has.
        for n in 0..8 {
            let at = start.plus_seconds(f64::from(n) * 60.0).to_string();
            conn.execute(
                "INSERT INTO listings (family, hash, listing, at) VALUES ('unit', ?1, '[u]', ?2)",
                params![format!("h{n}"), at],
            )
            .unwrap();
        }
        // Retired family older than KEEP_DAYS.
        let old = start.plus_seconds(-8.0 * 86_400.0).to_string();
        put(&conn, "retired", "r0", "[r]", &old).unwrap();

        let deleted = prune(&conn, start.plus_seconds(3600.0)).unwrap();
        assert_eq!(deleted, 5, "4 excess from unit + 1 expired from retired");
        assert_eq!(get(&conn, "unit", "h0").unwrap(), None);
        assert_eq!(get(&conn, "unit", "h3").unwrap(), None);
        assert!(get(&conn, "unit", "h4").unwrap().is_some());
        assert!(get(&conn, "unit", "h7").unwrap().is_some());
        assert_eq!(get(&conn, "retired", "r0").unwrap(), None);
    }
}

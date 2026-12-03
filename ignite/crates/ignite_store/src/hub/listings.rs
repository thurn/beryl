//! Check family listings that machines share, by family and listing hash. The hub keeps each
//! listing as the text a machine sent and never reads it. Each text is stored once in
//! `listing_texts` under its SHA-256, which the listing rows name.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::Result;

/// How many listings of one family are kept; older ones are forgotten. Machines on different
/// platforms and branches store their own, so this is more than one machine keeps. At 48 the
/// listings and their texts were 1.3 GB of the hub's database on 2026-12-03.
pub const KEPT: i64 = 8;

/// The listing stored for `family` under `hash`, if any.
pub fn get(conn: &Connection, family: &str, hash: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT CASE WHEN l.digest IS NULL THEN l.listing ELSE t.listing END
             FROM listings l LEFT JOIN listing_texts t ON t.digest = l.digest
             WHERE l.family = ?1 AND l.hash = ?2",
            params![family, hash],
            |row| row.get::<_, Option<String>>(0),
        )
        .optional()?
        .flatten())
}

/// Whether the key is stored, without loading the listing.
pub fn contains(conn: &Connection, family: &str, hash: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM listings WHERE family = ?1 AND hash = ?2)",
        params![family, hash],
        |row| row.get(0),
    )?)
}

/// Stores a listing `machine` made, replacing one under the same family and hash. The text is
/// written only when no listing has stored the same text before, so storing a listing other
/// machines already sent writes one short row. Older listings are forgotten by [`prune`].
pub fn put(
    conn: &Connection,
    family: &str,
    hash: &str,
    listing: &str,
    machine: &str,
    at: &str,
) -> Result<()> {
    let digest = super::tokens::hash(listing);
    // One transaction, so that `prune` never sees the text before the row that names it.
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    tx.execute(
        "INSERT OR IGNORE INTO listing_texts (digest, listing) VALUES (?1, ?2)",
        params![digest, listing],
    )?;
    tx.execute(
        "INSERT OR REPLACE INTO listings (family, hash, listing, machine, at, digest) \
         VALUES (?1, ?2, '', ?3, ?4, ?5)",
        params![family, hash, machine, at, digest],
    )?;
    tx.commit()?;
    Ok(())
}

/// Forgets all but the [`KEPT`] newest listings of each family, and the texts no listing names
/// any more; returns how many listings it forgot. Upkeep runs it, so that a machine storing a
/// listing never waits while megabytes of old ones are deleted.
pub fn prune(conn: &Connection) -> Result<u64> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let forgotten = tx.execute(
        "DELETE FROM listings WHERE rowid IN (
           SELECT rowid FROM (
             SELECT rowid, row_number() OVER (
               PARTITION BY family ORDER BY at DESC, rowid DESC) AS newest
             FROM listings)
           WHERE newest > ?1)",
        params![KEPT],
    )?;
    tx.execute(
        "DELETE FROM listing_texts WHERE NOT EXISTS
           (SELECT 1 FROM listings WHERE listings.digest = listing_texts.digest)",
        [],
    )?;
    tx.commit()?;
    Ok(forgotten as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hub::open_in_memory;

    #[test]
    fn a_listing_is_shared_by_family_and_hash_and_old_ones_are_forgotten_by_prune() {
        let conn = open_in_memory().unwrap();
        put(
            &conn,
            "unit",
            "h0",
            "[0]",
            "m-1",
            "2026-11-01T00:00:00.000Z",
        )
        .unwrap();
        assert_eq!(get(&conn, "unit", "h0").unwrap().as_deref(), Some("[0]"));
        assert_eq!(get(&conn, "unit", "h1").unwrap(), None);
        for n in 1..=KEPT {
            let at = format!("2026-11-02T00:{:02}:{:02}.000Z", n / 60, n % 60);
            put(&conn, "unit", &format!("h{n}"), "[n]", "m-2", &at).unwrap();
        }
        assert!(
            get(&conn, "unit", "h0").unwrap().is_some(),
            "kept until prune"
        );
        assert_eq!(prune(&conn).unwrap(), 1);
        assert_eq!(
            get(&conn, "unit", "h0").unwrap(),
            None,
            "the oldest is gone"
        );
        assert_eq!(
            get(&conn, "unit", &format!("h{KEPT}")).unwrap().as_deref(),
            Some("[n]")
        );
        assert_eq!(
            texts(&conn),
            1,
            "the text only the oldest named is gone too"
        );
    }

    #[test]
    fn prune_keeps_the_eight_newest_listings_of_each_family() {
        let conn = open_in_memory().unwrap();
        for n in 0..10 {
            let at = format!("2026-11-02T00:00:{n:02}.000Z");
            put(
                &conn,
                "unit",
                &format!("h{n}"),
                &format!("[{n}]"),
                "m-1",
                &at,
            )
            .unwrap();
        }
        put(
            &conn,
            "other",
            "h0",
            "[other]",
            "m-1",
            "2026-11-01T00:00:00.000Z",
        )
        .unwrap();
        assert_eq!(prune(&conn).unwrap(), 2);
        assert_eq!(get(&conn, "unit", "h1").unwrap(), None);
        assert_eq!(get(&conn, "unit", "h2").unwrap().as_deref(), Some("[2]"));
        assert!(contains(&conn, "other", "h0").unwrap());
        assert_eq!(
            texts(&conn),
            9,
            "the two forgotten listings' texts are gone"
        );
    }

    #[test]
    fn the_same_text_under_many_hashes_is_stored_once() {
        let conn = open_in_memory().unwrap();
        let at = "2026-11-01T00:00:00.000Z";
        put(&conn, "unit", "h1", "[same]", "m-1", at).unwrap();
        put(&conn, "unit", "h2", "[same]", "m-2", at).unwrap();
        put(&conn, "other", "h1", "[same]", "m-2", at).unwrap();
        assert_eq!(texts(&conn), 1);
        assert_eq!(
            get(&conn, "other", "h1").unwrap().as_deref(),
            Some("[same]")
        );
    }

    #[test]
    fn a_listing_stored_before_texts_were_shared_is_still_found() {
        let conn = open_in_memory().unwrap();
        conn.execute(
            "INSERT INTO listings (family, hash, listing, machine, at) \
             VALUES ('unit', 'h0', '[old]', 'm-1', '2026-11-01T00:00:00.000Z')",
            [],
        )
        .unwrap();
        assert_eq!(get(&conn, "unit", "h0").unwrap().as_deref(), Some("[old]"));
        assert!(contains(&conn, "unit", "h0").unwrap());
    }

    fn texts(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM listing_texts", [], |row| row.get(0))
            .unwrap()
    }
}

//! How many bytes the build volume lost across recent builds of each product on this machine.
//! The build manager admits a build when the volume has room for its product's recent largest
//! growth, so a restarted daemon keeps what it measured.

use rusqlite::{Connection, params};

use crate::Result;
use crate::local::rows;

/// How many measurements are kept for each product. Older ones are deleted as new ones arrive.
pub const KEEP: i64 = 8;

/// Every kept measurement, oldest first.
pub fn all(conn: &Connection) -> Result<Vec<rows::BuildGrowth>> {
    let mut statement = conn.prepare(
        "SELECT id, product, bytes, cold, built_commit, measured_at FROM build_growth ORDER BY id",
    )?;
    let found = statement
        .query_map([], |row| {
            Ok(rows::BuildGrowth {
                id: row.get(0)?,
                product: row.get(1)?,
                bytes: row.get(2)?,
                cold: row.get(3)?,
                built_commit: row.get(4)?,
                measured_at: row.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(found)
}

/// Records a measurement (its `id` is ignored) and deletes the product's measurements beyond
/// the newest [`KEEP`].
pub fn add(conn: &Connection, growth: &rows::BuildGrowth) -> Result<()> {
    conn.execute(
        "INSERT INTO build_growth (product, bytes, cold, built_commit, measured_at) \
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            growth.product,
            growth.bytes,
            growth.cold,
            growth.built_commit,
            growth.measured_at,
        ],
    )?;
    conn.execute(
        "DELETE FROM build_growth WHERE product = ?1 AND id NOT IN \
         (SELECT id FROM build_growth WHERE product = ?1 ORDER BY id DESC LIMIT ?2)",
        params![growth.product, KEEP],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local::open_in_memory;

    fn row(product: &str, bytes: i64) -> rows::BuildGrowth {
        rows::BuildGrowth {
            id: 0,
            product: product.to_owned(),
            bytes,
            cold: bytes % 2 == 0,
            built_commit: Some("abc".to_owned()),
            measured_at: "2027-01-01T00:00:00.000Z".to_owned(),
        }
    }

    #[test]
    fn each_product_keeps_its_newest_measurements() {
        let conn = open_in_memory().unwrap();
        for bytes in 0..KEEP + 3 {
            add(&conn, &row("tests", bytes)).unwrap();
        }
        add(&conn, &row("lint", 7)).unwrap();
        let found = all(&conn).unwrap();
        let tests: Vec<i64> = found
            .iter()
            .filter(|g| g.product == "tests")
            .map(|g| g.bytes)
            .collect();
        assert_eq!(tests, (3..KEEP + 3).collect::<Vec<_>>());
        let lint = found.iter().find(|g| g.product == "lint").unwrap();
        assert_eq!((lint.bytes, lint.cold), (7, false));
        assert_eq!(lint.built_commit.as_deref(), Some("abc"));
    }
}

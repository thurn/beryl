//! Opening a snapshot file.

use std::path::Path;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, OpenFlags};
use serde_json::{Map, Number, Value};

use super::{Meta, Row, SCHEMA_VERSION, Snapshot, SnapshotError};

impl Snapshot {
    /// Reads the whole snapshot at `path`, read-only. Fails when its schema version is not
    /// [`SCHEMA_VERSION`].
    pub fn open(path: &Path) -> Result<Snapshot, SnapshotError> {
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| SnapshotError(format!("{}: {e}", path.display())))?;
        let mut metas: Vec<Meta> = rows(&conn)?;
        if metas.len() != 1 {
            return Err(SnapshotError(format!(
                "{}: expected one meta row, found {}",
                path.display(),
                metas.len()
            )));
        }
        let meta = metas.remove(0);
        if meta.schema_version != SCHEMA_VERSION {
            return Err(SnapshotError(format!(
                "{}: schema version {} is not {SCHEMA_VERSION}; extract the snapshot again",
                path.display(),
                meta.schema_version
            )));
        }
        Ok(Snapshot {
            meta,
            machines: rows(&conn)?,
            machine_states: rows(&conn)?,
            outside_load: rows(&conn)?,
            tickets: rows(&conn)?,
            allocations: rows(&conn)?,
            edges: rows(&conn)?,
            claims: rows(&conn)?,
            commands: rows(&conn)?,
            failures: rows(&conn)?,
            builds: rows(&conn)?,
            tips: rows(&conn)?,
            tip_rounds: rows(&conn)?,
            tip_round_spans: rows(&conn)?,
            tip_costs: rows(&conn)?,
            regressions: rows(&conn)?,
            fix_outcomes: rows(&conn)?,
            reverts: rows(&conn)?,
            emergencies: rows(&conn)?,
            checks: rows(&conn)?,
            check_areas: rows(&conn)?,
            check_days: rows(&conn)?,
            check_states: rows(&conn)?,
            flakes: rows(&conn)?,
            explore: rows(&conn)?,
            manifests: rows(&conn)?,
        })
    }
}

/// Every row of `R`'s table, in the order written.
fn rows<R: Row>(conn: &Connection) -> Result<Vec<R>, SnapshotError> {
    let mut stmt = conn.prepare(&format!("SELECT * FROM \"{}\" ORDER BY rowid", R::TABLE))?;
    let names: Vec<String> = stmt
        .column_names()
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let mut out = Vec::new();
    let mut cursor = stmt.query([])?;
    while let Some(row) = cursor.next()? {
        let mut object = Map::with_capacity(names.len());
        for (index, name) in names.iter().enumerate() {
            let value = match row.get_ref(index)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(n) => Value::Number(n.into()),
                ValueRef::Real(x) => Number::from_f64(x).map_or(Value::Null, Value::Number),
                ValueRef::Text(t) => Value::String(String::from_utf8_lossy(t).into_owned()),
                ValueRef::Blob(_) => {
                    return Err(SnapshotError(format!(
                        "{}.{name}: unexpected blob",
                        R::TABLE
                    )));
                }
            };
            object.insert(name.clone(), value);
        }
        let parsed = serde_json::from_value(Value::Object(object))
            .map_err(|e| SnapshotError(format!("{}: {e}", R::TABLE)))?;
        out.push(parsed);
    }
    Ok(out)
}

//! Writing a snapshot file.

use std::path::Path;

use rusqlite::Connection;
use rusqlite::types::Value as Sql;
use serde_json::Value;

use super::schema::SCHEMA;
use super::{Row, Snapshot, SnapshotError};

impl Snapshot {
    /// Writes the whole snapshot to a new file at `path`, replacing any file there.
    pub fn write(&self, path: &Path) -> Result<(), SnapshotError> {
        if path.exists() {
            std::fs::remove_file(path)
                .map_err(|e| SnapshotError(format!("{}: {e}", path.display())))?;
        }
        let mut conn = Connection::open(path)
            .map_err(|e| SnapshotError(format!("{}: {e}", path.display())))?;
        let tx = conn.transaction()?;
        tx.execute_batch(SCHEMA)?;
        insert(&tx, std::slice::from_ref(&self.meta))?;
        insert(&tx, &self.machines)?;
        insert(&tx, &self.machine_states)?;
        insert(&tx, &self.outside_load)?;
        insert(&tx, &self.tickets)?;
        insert(&tx, &self.allocations)?;
        insert(&tx, &self.edges)?;
        insert(&tx, &self.claims)?;
        insert(&tx, &self.commands)?;
        insert(&tx, &self.failures)?;
        insert(&tx, &self.builds)?;
        insert(&tx, &self.tips)?;
        insert(&tx, &self.tip_rounds)?;
        insert(&tx, &self.tip_round_spans)?;
        insert(&tx, &self.tip_costs)?;
        insert(&tx, &self.regressions)?;
        insert(&tx, &self.fix_outcomes)?;
        insert(&tx, &self.reverts)?;
        insert(&tx, &self.emergencies)?;
        insert(&tx, &self.checks)?;
        insert(&tx, &self.check_areas)?;
        insert(&tx, &self.check_days)?;
        insert(&tx, &self.check_states)?;
        insert(&tx, &self.flakes)?;
        insert(&tx, &self.explore)?;
        insert(&tx, &self.manifests)?;
        tx.commit()?;
        Ok(())
    }
}

fn insert<R: Row>(conn: &Connection, rows: &[R]) -> Result<(), SnapshotError> {
    for row in rows {
        let Value::Object(object) =
            serde_json::to_value(row).map_err(|e| SnapshotError(format!("{}: {e}", R::TABLE)))?
        else {
            return Err(SnapshotError(format!(
                "{}: a row is not a struct",
                R::TABLE
            )));
        };
        let columns: Vec<String> = object.keys().map(|k| format!("\"{k}\"")).collect();
        let marks: Vec<String> = (1..=columns.len()).map(|i| format!("?{i}")).collect();
        let sql = format!(
            "INSERT INTO \"{}\" ({}) VALUES ({})",
            R::TABLE,
            columns.join(", "),
            marks.join(", ")
        );
        let values: Vec<Sql> = object.into_values().map(sql_value).collect();
        conn.prepare_cached(&sql)?
            .execute(rusqlite::params_from_iter(values))?;
    }
    Ok(())
}

fn sql_value(value: Value) -> Sql {
    match value {
        Value::Null => Sql::Null,
        Value::Bool(b) => Sql::Integer(i64::from(b)),
        Value::Number(n) => match n.as_i64() {
            Some(i) => Sql::Integer(i),
            None => Sql::Real(n.as_f64().unwrap_or(f64::NAN)),
        },
        Value::String(s) => Sql::Text(s),
        other => Sql::Text(other.to_string()),
    }
}

//! Handles that ended, read back from the local database for reports such as the tip rounds
//! that ended without a verdict.

use ignite_store::local::{handles as store, rows};

use super::{Handles, lock};

impl Handles {
    /// The newest `limit` handles of `verb` that finished with a reply or whose process died,
    /// newest first, leaving out those stopped on purpose. Empty without a database, or when it
    /// cannot be read.
    pub fn ended(&self, verb: &str, limit: usize) -> Vec<rows::Handle> {
        let Some(db) = &self.db else {
            return Vec::new();
        };
        store::ended(&lock(db), verb, limit).unwrap_or_else(|error| {
            eprintln!("ignite: cannot read the ended `{verb}` handles: {error}");
            Vec::new()
        })
    }
}

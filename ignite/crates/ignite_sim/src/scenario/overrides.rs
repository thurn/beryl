//! Overrides by dotted key: `--set land.report=all` and the `set` tables of `[[change]]` and of
//! sweep axes all edit the scenario's TOML table before it is read.

use super::ScenarioError;

/// Splits `key=value`. The value is read as a TOML value (`6`, `true`, `"off"`, `[1, 2]`), and as
/// a bare string when it is not one, so `land.report=all` needs no quotes.
pub fn parse_set(text: &str) -> Result<(String, toml::Value), ScenarioError> {
    let (key, raw) = text
        .split_once('=')
        .ok_or_else(|| ScenarioError(format!("expected key=value, got {text:?}")))?;
    let key = key.trim();
    let raw = raw.trim();
    let value = toml::from_str::<toml::Table>(&format!("v = {raw}"))
        .ok()
        .and_then(|mut t| t.remove("v"))
        .unwrap_or_else(|| toml::Value::String(raw.to_owned()));
    Ok((key.to_owned(), value))
}

/// Sets `dotted.key` in `table` to `value`, creating tables on the way.
pub fn apply_set(
    table: &mut toml::Table,
    key: &str,
    value: toml::Value,
) -> Result<(), ScenarioError> {
    let parts: Vec<&str> = key.split('.').collect();
    if parts.iter().any(|p| p.is_empty()) {
        return Err(ScenarioError(format!("invalid key {key:?}")));
    }
    let (last, path) = parts.split_last().expect("split yields at least one part");
    let mut here = table;
    for part in path {
        let entry = here
            .entry((*part).to_owned())
            .or_insert_with(|| toml::Value::Table(toml::Table::new()));
        here = entry
            .as_table_mut()
            .ok_or_else(|| ScenarioError(format!("{key}: {part} is not a table")))?;
    }
    here.insert((*last).to_owned(), value);
    Ok(())
}

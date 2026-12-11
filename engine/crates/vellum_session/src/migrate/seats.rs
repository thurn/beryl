//! The migrations to version 17, from which a game seats as many players as it has decks, and
//! to version 18, which adds the entry of a combo shortcut's run.

use serde_json::Value;
use vellum_engine::CardTable;

use super::set_version;
use crate::SessionError;

/// Version 16 to 17: from version 17 a game seats as many players as it has decks, and
/// names an agent for each seat the human does not play. A file before it was a game of two:
/// its `opponent`, the agent in the seat that was not `human`'s, becomes that seat's entry of
/// `agents`, and its `sharedDeck` becomes the `format`.
pub(super) fn v16_to_v17(mut file: Value, _: &'static CardTable) -> Result<Value, SessionError> {
    seats_to_lists(&mut file);
    set_version(&mut file, 17)?;
    Ok(file)
}

/// Version 17 to 18: version 18 adds an entry for a combo shortcut's run
/// ([`crate::replay::Entry::Combo`]), which no older file has, so a version 17 file reads
/// unchanged.
pub(super) fn v17_to_v18(mut file: Value, _: &'static CardTable) -> Result<Value, SessionError> {
    set_version(&mut file, 18)?;
    Ok(file)
}

/// Rewrites the two-seat fields of `file`, a file before version 17, as version 17 names them
/// ([`v16_to_v17`]). A file that has them already, as one a re-recording step wrote does, is
/// left as it is.
pub(super) fn seats_to_lists(file: &mut Value) {
    let Some(fields) = file.as_object_mut() else {
        return;
    };
    if fields.contains_key("agents") {
        return;
    }
    let shared = fields.remove("sharedDeck").and_then(|v| v.as_bool()) == Some(true);
    let format = if shared { "sharedDeck" } else { "constructed" };
    fields.insert("format".to_owned(), format.into());
    let human = fields.get("human").and_then(Value::as_u64).unwrap_or(0);
    let opponent = fields.remove("opponent").unwrap_or_else(|| "".into());
    // A game of two: the agent sat in the seat that was not the human's.
    let agents = if opponent.as_str().is_some_and(str::is_empty) {
        Vec::new()
    } else {
        vec![Value::Array(vec![(1 - human.min(1)).into(), opponent])]
    };
    fields.insert("agents".to_owned(), Value::Array(agents));
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::to_current;
    use super::*;

    /// The migrations under test never read a card, so the table has none.
    static CARDS: CardTable = CardTable::new(&[]);

    /// A version 16 file, a game of two, names the agent of the seat across from the human and
    /// its format once migrated, and loads as this build's format.
    #[test]
    fn version_16_to_17_names_each_seats_agent() {
        let v16 = |human: u8, shared: bool| {
            let mut file = json!({ "formatVersion": 16, "seed": 5,
                "decks": [[[60, "Island"]], [[60, "Island"]]], "human": human,
                "opponent": "greedy",
                "stops": { "fullControl": false, "yours": [], "theirs": [] }, "log": [] });
            if shared {
                file["sharedDeck"] = true.into();
            }
            file
        };
        let v17 = v16_to_v17(v16(1, true), &CARDS).unwrap();
        assert_eq!(v17["formatVersion"], 17);
        assert_eq!(v17["agents"], json!([[0, "greedy"]]));
        assert_eq!(v17["format"], "sharedDeck");
        assert!(v17.get("opponent").is_none() && v17.get("sharedDeck").is_none());
        let file = to_current(v16(0, false), &CARDS).unwrap();
        assert_eq!(file.agents, [(1, "greedy".to_owned())]);
        assert_eq!(file.human, Some(0));
        assert_eq!(file.format, vellum_engine::Format::CONSTRUCTED);
        assert_eq!(file.decks.len(), 2);
    }
}

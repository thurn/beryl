//! Upgrading old saves (architecture §14). A replay file names its format
//! ([`ReplayFile::format_version`]); loading one runs it up a chain of migrations, each
//! upgrading a file of one version to the next as JSON, until it is in the format this build
//! writes ([`FORMAT_VERSION`]). The rest of the session sees only that format.
//!
//! Most migrations are pure rewrites of the JSON. The first two replay the file on this build
//! instead, because what the newer format records (what each answer did, then what chance
//! produced) is not in the older file: version 1 to 2 re-records each answer by what it does,
//! and version 2 to 3 records the cards and coin flips its seed produced. They fail where the
//! old file no longer replays on this build, which is why those formats were fragile.
//!
//! # Policy
//!
//! A change that breaks a save, a change to the format or one that makes an old save replay
//! differently, comes in the same commit as either
//!
//! - a migration: bump [`FORMAT_VERSION`], add the step from the old version to the end of the
//!   chain with a test of its own, and leave the steps before it alone; or
//! - an entry in the breaks list, `data/save-breaks.json` ([`Break`]), for each save of the
//!   frozen corpus that no migration can carry past the change: where it stops matching and
//!   why (a rules fix cites the Comprehensive Rules). The corpus test holds a listed save to
//!   that entry instead of to its end.

use serde::Deserialize;
use serde_json::Value;
use vellum_engine::CardTable;
use vellum_messages::Msg;

use crate::replay::{Entry, FORMAT_VERSION, ReplayFile};
use crate::save::KindBeforeV10;
use crate::{Game, SessionError, SessionId};

mod seats;
use seats::{seats_to_lists, v16_to_v17, v17_to_v18};

/// One migration: a file of version `n`, upgraded to version `n + 1`.
pub type Step = fn(Value, &'static CardTable) -> Result<Value, SessionError>;

/// The migrations, in order: the first upgrades a version 1 file to version 2. Its length is
/// [`FORMAT_VERSION`] less one.
pub const CHAIN: [Step; FORMAT_VERSION as usize - 1] = [
    v1_to_v2, v2_to_v3, v3_to_v4, v4_to_v5, v5_to_v6, v6_to_v7, v7_to_v8, v8_to_v9, v9_to_v10,
    v10_to_v11, v11_to_v12, v12_to_v13, v13_to_v14, v14_to_v15, v15_to_v16, v16_to_v17, v17_to_v18,
];

/// `file`, a replay file of any version this build knows, in the format it writes. `cards`
/// are the cards its games are played with, which the migrations that replay need.
pub fn to_current(file: Value, cards: &'static CardTable) -> Result<ReplayFile, SessionError> {
    serde_json::from_value(upgrade(file, cards, &CHAIN)?).map_err(|e| bad(&e))
}

/// `file` run up `chain`, whose step `i` upgrades version `i + 1`, to the version after its
/// last step. Fails on a version newer than that, a step that fails, or a step that does not
/// leave the file one version newer.
pub fn upgrade(
    mut file: Value,
    cards: &'static CardTable,
    chain: &[Step],
) -> Result<Value, SessionError> {
    let current = chain.len() + 1;
    let mut version = version_of(&file)?;
    if version > current {
        return Err(SessionError::NewerFormat {
            found: u32::try_from(version).unwrap_or(u32::MAX),
            supported: u32::try_from(current).unwrap_or(u32::MAX),
        });
    }
    while version < current {
        file = chain[version - 1](file, cards)?;
        let next = version_of(&file)?;
        if next != version + 1 {
            return Err(SessionError::BadReplay {
                reason: Msg::error_replay_upgrade_left(version as i64, next as i64),
            });
        }
        version = next;
    }
    Ok(file)
}

/// The version of `file`: its `formatVersion`, or 1 where it has none.
fn version_of(file: &Value) -> Result<usize, SessionError> {
    match file.get("formatVersion") {
        None => Ok(1),
        Some(v) => v
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .filter(|&v| v >= 1)
            .ok_or_else(|| SessionError::BadReplay {
                reason: Msg::error_replay_no_version(v.to_string()),
            }),
    }
}

fn bad(e: &serde_json::Error) -> SessionError {
    SessionError::BadReplay {
        reason: Msg::error_cause(e.to_string()),
    }
}

/// Version 1 to 2: each answer, recorded by its index alone, replayed on this build and
/// recorded again by what it does ([`crate::save`]).
fn v1_to_v2(file: Value, cards: &'static CardTable) -> Result<Value, SessionError> {
    rerecord(file, cards, 1, false)
}

/// Version 2 to 3: replayed from its seed, with what chance produced recorded: each card a
/// player first learned, each coin flip and who won the flip to play first
/// ([`vellum_engine::chance`]).
fn v2_to_v3(file: Value, cards: &'static CardTable) -> Result<Value, SessionError> {
    rerecord(file, cards, 2, true)
}

/// Version 3 to 4: a version 3 file is a version 4 file without turn-start checkpoints
/// ([`crate::checkpoint`]), which a replay checks only where the record has them.
fn v3_to_v4(mut file: Value, _: &'static CardTable) -> Result<Value, SessionError> {
    set_version(&mut file, 4)?;
    Ok(file)
}

/// Version 4 to 5: version 5 names an object's owner where another player controls it, and
/// whether the other player knows a card in a hand or library. Each object a version 4 answer
/// names is marked as named before version 5 ([`crate::save::Obj::before_v5`]), which replay
/// matches with an object either way, as version 4 did.
fn v4_to_v5(mut file: Value, _: &'static CardTable) -> Result<Value, SessionError> {
    mark_objects(&mut file, "beforeV5");
    set_version(&mut file, 5)?;
    Ok(file)
}

/// Version 5 to 6: version 6 names whether a permanent is a token or summoning sick, its
/// counters, its damage and its place in combat, and which of its source's triggered abilities a trigger is. Each
/// object a version 5 answer names is marked as named before version 6
/// ([`crate::save::Obj::before_v6`]), which replay matches with a permanent whatever they are,
/// as version 5 did; a trigger without its ability matches either of its source's.
fn v5_to_v6(mut file: Value, _: &'static CardTable) -> Result<Value, SessionError> {
    mark_objects(&mut file, "beforeV6");
    set_version(&mut file, 6)?;
    Ok(file)
}

/// Version 6 to 7: mana payment now precedes exile costs. Keep every recorded payment
/// choice, moving it before the same cast's exile choices. A partially selected old cost
/// with no payment chosen yet resumes at that payment decision (see `Game::replay_log`),
/// with the unfinished exile selections restored. Preserve older descriptor compatibility
/// markers instead of re-recording unrelated choices.
fn v6_to_v7(mut file: Value, cards: &'static CardTable) -> Result<Value, SessionError> {
    fn cost(entry: &Value) -> Option<&Value> {
        let answer = entry.get("choice").or_else(|| entry.get("auto"))?;
        matches!(
            answer["kind"].as_str(),
            Some("exileCost" | "paymentPlan" | "manaPayment")
        )
        .then_some(answer)
    }
    let mut unfinished = None;
    if let Some(log) = file.get_mut("log").and_then(Value::as_array_mut) {
        let mut start = 0;
        while start < log.len() {
            let Some(first) = cost(&log[start]) else {
                start += 1;
                continue;
            };
            let same_cast = |entry: &Value| {
                cost(entry).is_some_and(|answer| {
                    ["player", "turn", "step"]
                        .iter()
                        .all(|key| answer[key] == first[key])
                })
            };
            let end = start + log[start..].iter().take_while(|e| same_cast(e)).count();
            let exiles = log[start..end]
                .iter()
                .any(|e| cost(e).unwrap()["kind"] == "exileCost");
            if exiles {
                if end == log.len()
                    && log[start..end]
                        .iter()
                        .all(|e| cost(e).unwrap()["kind"] == "exileCost")
                {
                    unfinished = Some(start);
                }
                // Group boundaries belong to positions, not the cost moved there: an
                // automatic plan after a user exile pick must not join the preceding cast
                // and leave that exile pick as an independent Undo after reordering.
                let groups: Vec<_> = log[start..end]
                    .iter()
                    .map(|e| cost(e).unwrap().get("continuation").cloned())
                    .collect();
                log[start..end].sort_by_key(|e| cost(e).unwrap()["kind"] == "exileCost");
                for (entry, group) in log[start..end].iter_mut().zip(groups) {
                    let key = if entry.get("choice").is_some() {
                        "choice"
                    } else {
                        "auto"
                    };
                    let answer = entry[key].as_object_mut().expect("a cost answer");
                    if let Some(group) = group {
                        answer.insert("continuation".to_owned(), group);
                    } else {
                        answer.remove("continuation");
                    }
                }
            }
            start = end;
        }
    }
    if let Some(start) = unfinished {
        let old: ReplayFile = serde_json::from_value(file.clone()).map_err(|e| bad(&e))?;
        let (_, view) = Game::replay_exactly(cards, &old, SessionId(0))?;
        if matches!(view.status, crate::Status::Deciding { decision }
            if matches!(decision.kind, crate::protocol::Kind::PaymentPlan | crate::protocol::Kind::ManaPayment))
        {
            file["log"]
                .as_array_mut()
                .expect("a cost log")
                .truncate(start);
        }
    }
    set_version(&mut file, 7)?;
    Ok(file)
}

/// Version 7 silently answered singleton waterbend decisions. The replay reconstructs
/// those answers where they fell and records them as continuations in its new log.
fn v7_to_v8(mut file: Value, _: &'static CardTable) -> Result<Value, SessionError> {
    set_version(&mut file, 8)?;
    file["legacyWaterbend"] = true.into();
    Ok(file)
}

/// Version 8 offered manual mana only from lands during Waterbend.
fn v8_to_v9(mut file: Value, _: &'static CardTable) -> Result<Value, SessionError> {
    set_version(&mut file, 9)?;
    file["legacyWaterbendMana"] = true.into();
    Ok(file)
}

/// Version 9 to 10: version 10 has no kind of decision for one rule's or one cost's pick (the
/// card a mulligan puts on the bottom, a discard, the legend rule's permanent, the life a land
/// asks, a crew, waterbend or exile cost). Each such answer takes the general kind this build
/// asks the question as ([`KindBeforeV10::now`]) and keeps the kind it had as
/// `kindBeforeV10`, which replay reads where an old file's answers were recorded otherwise
/// (`Game::replay_log`).
fn v9_to_v10(mut file: Value, _: &'static CardTable) -> Result<Value, SessionError> {
    if let Some(log) = file.get_mut("log").and_then(Value::as_array_mut) {
        for entry in log.iter_mut().filter_map(Value::as_object_mut) {
            for key in ["choice", "auto"] {
                let Some(answer) = entry.get_mut(key).and_then(Value::as_object_mut) else {
                    continue;
                };
                let Some(before) = answer
                    .get("kind")
                    .and_then(|kind| KindBeforeV10::deserialize(kind).ok())
                else {
                    continue;
                };
                let now = serde_json::to_value(before.now()).map_err(|e| bad(&e))?;
                let was = answer.insert("kind".to_owned(), now).expect("a kind");
                answer.insert("kindBeforeV10".to_owned(), was);
            }
        }
    }
    set_version(&mut file, 10)?;
    Ok(file)
}

/// Version 10 to 11: version 10 said a token copy that is 1/1 by exception as `"oneOne": true`,
/// and version 11 names each exception a copy was made with, by the card whose face lists it
/// and its place there. Offspring made every such copy, a copy of the card with the ability,
/// which lists the 1/1 exception first: so a permanent with `oneOne` has its own card's
/// first exception.
fn v10_to_v11(mut file: Value, _: &'static CardTable) -> Result<Value, SessionError> {
    fn rewrite(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                if fields.remove("oneOne") == Some(Value::Bool(true))
                    && let Some(card) = fields.get("card").cloned()
                {
                    let except = serde_json::json!([{ "card": card, "except": 0 }]);
                    fields.insert("excepts".to_owned(), except);
                }
                fields.values_mut().for_each(rewrite);
            }
            Value::Array(items) => items.iter_mut().for_each(rewrite),
            _ => {}
        }
    }
    rewrite(&mut file);
    set_version(&mut file, 11)?;
    Ok(file)
}

/// Version 12 records who answered each decision where another player than its own did, one
/// player controlling another ([`crate::save::Described::decider`]; CR 724.5). Every answer
/// before it was its own player's, which an answer with no decider means: the file is
/// unchanged but for its version.
fn v11_to_v12(mut file: Value, _: &'static CardTable) -> Result<Value, SessionError> {
    set_version(&mut file, 12)?;
    Ok(file)
}

/// Version 12 to 13: version 13 names the card a copy really is and its copy exceptions, and a
/// copy of a spell on the stack as a token ([`crate::save::Obj::card`]). Each object a version
/// 12 answer names is marked as named before version 13 ([`crate::save::Obj::before_v13`]),
/// which replay matches with an object whatever they are, as version 12 did.
fn v12_to_v13(mut file: Value, _: &'static CardTable) -> Result<Value, SessionError> {
    mark_objects(&mut file, "beforeV13");
    set_version(&mut file, 13)?;
    Ok(file)
}

/// Version 13 to 14: version 14 names the face up of an object whose front is not up and a
/// permanent's Class level, solved and prepared designations ([`crate::save::Obj::face`],
/// [`crate::save::Obj::designations`]). Each object a version 13 answer names is marked as
/// named before version 14 ([`crate::save::Obj::before_v14`]), which replay matches with an
/// object whatever they are, as version 13 did.
fn v13_to_v14(mut file: Value, _: &'static CardTable) -> Result<Value, SessionError> {
    mark_objects(&mut file, "beforeV14");
    set_version(&mut file, 14)?;
    Ok(file)
}

/// Version 14 to 15: version 15 dates each answer by the turns begun across the playthrough
/// as well as by its turn's number, which starts again in a game Karn Liberated restarted and
/// in a subgame ([`crate::save::Described::elapsed`]). An older answer cannot say that count,
/// so each is marked as before version 15, and replay orders it by its turn's number, as
/// version 14 did.
fn v14_to_v15(mut file: Value, _: &'static CardTable) -> Result<Value, SessionError> {
    if let Some(log) = file.get_mut("log").and_then(Value::as_array_mut) {
        for entry in log.iter_mut().filter_map(Value::as_object_mut) {
            for kind in ["choice", "auto"] {
                if let Some(answer) = entry.get_mut(kind).and_then(Value::as_object_mut) {
                    answer.insert("beforeV15".to_owned(), true.into());
                }
            }
        }
    }
    set_version(&mut file, 15)?;
    Ok(file)
}

/// Version 15 to 16: from version 16 the session's automatic answers each follow a switch of
/// the stops (`autoTap`, `autoOrder`, `autoReplacement`), which a file without them reads as
/// on. Before, the session paid and ordered triggers for the human exactly when full control
/// was off, and never chose among replacement effects for them. So each stops value of the
/// file, the one the game began with and each change, gets those two switches as "not full
/// control" and the replacement switch off: replay then makes the answers the old game made.
fn v15_to_v16(mut file: Value, _: &'static CardTable) -> Result<Value, SessionError> {
    switches_before_v16(&mut file);
    set_version(&mut file, 16)?;
    Ok(file)
}

/// Gives each stops value of `file`, a file before version 16, the automatic-answer switches
/// that say what the session did then ([`v15_to_v16`]).
fn switches_before_v16(file: &mut Value) {
    fn set(stops: &mut Value) {
        if let Some(fields) = stops.as_object_mut() {
            let full = fields.get("fullControl").and_then(Value::as_bool) == Some(true);
            fields.insert("autoTap".to_owned(), (!full).into());
            fields.insert("autoOrder".to_owned(), (!full).into());
            fields.insert("autoReplacement".to_owned(), false.into());
        }
    }
    if let Some(stops) = file.get_mut("stops") {
        set(stops);
    }
    if let Some(log) = file.get_mut("log").and_then(Value::as_array_mut) {
        for entry in log.iter_mut() {
            if let Some(stops) = entry.get_mut("stops") {
                set(stops);
            }
        }
    }
}

/// Marks each object `file`'s answers name, what has a zone and a controller, with `field`.
fn mark_objects(file: &mut Value, field: &str) {
    fn mark(value: &mut Value, field: &str) {
        match value {
            Value::Object(fields) => {
                if fields.contains_key("zone") && fields.contains_key("controller") {
                    fields.insert(field.to_owned(), true.into());
                }
                fields.values_mut().for_each(|v| mark(v, field));
            }
            Value::Array(items) => items.iter_mut().for_each(|v| mark(v, field)),
            _ => {}
        }
    }
    if let Some(log) = file.get_mut("log").and_then(Value::as_array_mut) {
        for entry in log.iter_mut().filter_map(Value::as_object_mut) {
            for kind in ["choice", "auto"] {
                if let Some(answer) = entry.get_mut(kind) {
                    mark(answer, field);
                }
            }
        }
    }
}

/// `file`, of version `from`, replayed on this build and recorded again as version `from + 1`:
/// the log the replay recorded, without what that version lacks (the outcomes of chance unless
/// `chance`, and turn-start checkpoints).
fn rerecord(
    file: Value,
    cards: &'static CardTable,
    from: u8,
    chance: bool,
) -> Result<Value, SessionError> {
    // The file is read as this build's format, whose seats are lists.
    let mut file = file;
    seats_to_lists(&mut file);
    let old: ReplayFile = serde_json::from_value(file).map_err(|e| bad(&e))?;
    if old.format_version != from {
        return Err(SessionError::BadReplay {
            reason: Msg::error_replay_upgrade_mismatch(
                i64::from(from),
                i64::from(old.format_version),
            ),
        });
    }
    let (game, _) = Game::from_replay(cards, &old, SessionId(0)).map_err(|e| match e {
        SessionError::BadReplay { reason } => SessionError::BadReplay {
            reason: Msg::error_replay_does_not_replay(i64::from(from), reason),
        },
        e => e,
    })?;
    let replayed = game.replay();
    let keep = |e: &&Entry| match e {
        Entry::Reveal { .. }
        | Entry::Flip { .. }
        | Entry::SubgameStarter(_)
        | Entry::Pick { .. } => chance,
        Entry::Checkpoint(_) => false,
        _ => true,
    };
    let new = ReplayFile {
        format_version: from + 1,
        chooser: replayed.chooser.filter(|_| chance),
        log: replayed.log.iter().filter(keep).cloned().collect(),
        ..old
    };
    serde_json::to_value(new).map_err(|e| bad(&e))
}

fn set_version(file: &mut Value, version: u8) -> Result<(), SessionError> {
    let Some(fields) = file.as_object_mut() else {
        return Err(SessionError::BadReplay {
            reason: Msg::error_replay_not_an_object(),
        });
    };
    fields.insert("formatVersion".to_owned(), version.into());
    Ok(())
}

/// Which frozen save corpus an entry belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveKind {
    #[default]
    Replay,
    Table,
}

/// A save of the frozen corpus that no migration carries past a change: the breaks list,
/// `data/save-breaks.json` ([`breaks`]), has one for each.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Break {
    #[serde(default)]
    pub kind: SaveKind,
    /// The save's file name in the corpus.
    pub save: String,
    /// The zero-based index of the first log entry that no longer replays as recorded.
    pub entry: usize,
    /// Why: what changed, and what the replay does there now.
    pub reason: String,
    /// The rule the change follows, as "CR <number> (<link>): "<quotation>"", where it fixed
    /// the rules.
    #[serde(default)]
    pub cr: Option<String>,
    /// The commit that made the change. An entry is added in that same commit, which cannot
    /// name itself, so this is filled in once it lands.
    #[serde(default)]
    pub commit: Option<String>,
}

const BREAKS: &str = include_str!("../../../../data/save-breaks.json");

/// The breaks list.
pub fn breaks() -> Result<Vec<Break>, serde_json::Error> {
    serde_json::from_str(BREAKS)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::save::Chosen;

    use super::*;

    /// The migrations under test never read a card, so the table has none.
    static CARDS: CardTable = CardTable::new(&[]);

    /// A synthetic version 1 to 2 for the chain's own test: `name` renamed `title`.
    const RENAME: Step = |mut file, _| {
        let fields = file.as_object_mut().unwrap();
        let name = fields.remove("name").unwrap();
        fields.insert("title".to_owned(), name);
        fields.insert("formatVersion".to_owned(), 2.into());
        Ok(file)
    };

    /// A synthetic version 2 to 3: `turns` added.
    const ADD_TURNS: Step = |mut file, _| {
        let fields = file.as_object_mut().unwrap();
        fields.insert("turns".to_owned(), 0.into());
        fields.insert("formatVersion".to_owned(), 3.into());
        Ok(file)
    };

    /// A step that leaves the version as it was.
    const FORGETS_THE_VERSION: Step = |file, _| Ok(file);

    #[test]
    fn a_file_runs_up_the_chain_from_its_version() {
        let chain: [Step; 2] = [RENAME, ADD_TURNS];
        let v1 = json!({ "name": "x" });
        assert_eq!(
            upgrade(v1, &CARDS, &chain).unwrap(),
            json!({ "formatVersion": 3, "title": "x", "turns": 0 })
        );
        let v2 = json!({ "formatVersion": 2, "title": "y" });
        assert_eq!(
            upgrade(v2, &CARDS, &chain).unwrap(),
            json!({ "formatVersion": 3, "title": "y", "turns": 0 })
        );
        let v3 = json!({ "formatVersion": 3, "title": "z", "turns": 4 });
        assert_eq!(upgrade(v3.clone(), &CARDS, &chain).unwrap(), v3);
    }

    #[test]
    fn a_newer_file_or_a_step_that_skips_a_version_fails() {
        let chain: [Step; 2] = [RENAME, ADD_TURNS];
        let newer = json!({ "formatVersion": 4 });
        assert_eq!(
            upgrade(newer, &CARDS, &chain),
            Err(SessionError::NewerFormat {
                found: 4,
                supported: 3
            })
        );
        let chain: [Step; 1] = [FORGETS_THE_VERSION];
        assert!(upgrade(json!({}), &CARDS, &chain).is_err());
        assert!(upgrade(json!({ "formatVersion": 0 }), &CARDS, &chain).is_err());
    }

    #[test]
    fn version_3_to_4_changes_only_the_version() {
        let v3 = json!({ "formatVersion": 3, "seed": 1, "log": [{ "flip": { "player": 0, "won": true } }] });
        let v4 = v3_to_v4(v3.clone(), &CARDS).unwrap();
        let mut expected = v3;
        expected["formatVersion"] = 4.into();
        assert_eq!(v4, expected);
    }

    /// An answer of a version 11 file is its own player's; one of version 12 may name
    /// another player who answered it, and is written back the same.
    #[test]
    fn version_11_to_12_reads_every_old_answer_as_its_own_players() {
        let answer = json!({ "index": 0, "player": 1, "turn": 0, "step": "untap",
            "kind": "playOrDraw", "act": { "act": "play" } });
        let v11 = json!({ "formatVersion": 11, "seed": 1, "log": [{ "choice": answer }] });
        let v12 = v11_to_v12(v11.clone(), &CARDS).unwrap();
        let mut expected = v11;
        expected["formatVersion"] = 12.into();
        assert_eq!(v12, expected);

        let old: Chosen = serde_json::from_value(answer.clone()).unwrap();
        assert_eq!(
            old.what.as_ref().map(|w| (w.player, w.decider)),
            Some((1, None))
        );
        let mut controlled = answer;
        controlled["decider"] = 0.into();
        let new: Chosen = serde_json::from_value(controlled.clone()).unwrap();
        assert_eq!(
            new.what.as_ref().map(|w| (w.player, w.decider)),
            Some((1, Some(0)))
        );
        assert_eq!(serde_json::to_value(new).unwrap(), controlled);
    }

    #[test]
    fn version_4_to_5_marks_the_objects_answers_name() {
        let island = json!({ "name": "Island", "zone": "hand", "controller": 0 });
        let v4 = json!({ "formatVersion": 4, "seed": 1, "log": [
            { "flip": { "player": 0, "won": true } },
            { "choice": { "index": 1, "player": 0, "turn": 1, "step": "precombatMain",
                "kind": "priority", "act": { "act": "playLand", "card": island } } },
        ] });
        let v5 = v4_to_v5(v4.clone(), &CARDS).unwrap();
        let mut expected = v4;
        expected["formatVersion"] = 5.into();
        expected["log"][1]["choice"]["act"]["card"]["beforeV5"] = true.into();
        assert_eq!(v5, expected);
    }

    #[test]
    fn version_5_to_6_marks_the_objects_answers_name() {
        let bear = json!({ "name": "Grizzly Bears", "zone": "battlefield", "controller": 0,
            "beforeV5": true });
        let v5 = json!({ "formatVersion": 5, "seed": 1, "log": [
            { "choice": { "index": 0, "player": 0, "turn": 3, "step": "declareAttackers",
                "kind": "attacker", "act": { "act": "attack", "creature": bear } } },
        ] });
        let v6 = v5_to_v6(v5.clone(), &CARDS).unwrap();
        let mut expected = v5;
        expected["formatVersion"] = 6.into();
        expected["log"][0]["choice"]["act"]["creature"]["beforeV6"] = true.into();
        assert_eq!(v6, expected);
    }

    #[test]
    fn version_12_to_13_marks_the_objects_answers_name() {
        let bear = json!({ "name": "Grizzly Bears", "zone": "battlefield", "controller": 0 });
        let v12 = json!({ "formatVersion": 12, "seed": 1, "log": [
            { "choice": { "index": 0, "player": 0, "turn": 3, "step": "declareAttackers",
                "kind": "attacker", "act": { "act": "attack", "creature": bear } } },
        ] });
        let v13 = v12_to_v13(v12.clone(), &CARDS).unwrap();
        let mut expected = v12;
        expected["formatVersion"] = 13.into();
        expected["log"][0]["choice"]["act"]["creature"]["beforeV13"] = true.into();
        assert_eq!(v13, expected);
    }

    #[test]
    fn version_13_to_14_marks_the_objects_answers_name() {
        let bear = json!({ "name": "Grizzly Bears", "zone": "battlefield", "controller": 0 });
        let v13 = json!({ "formatVersion": 13, "seed": 1, "log": [
            { "choice": { "index": 0, "player": 0, "turn": 3, "step": "declareAttackers",
                "kind": "attacker", "act": { "act": "attack", "creature": bear } } },
        ] });
        let v14 = v13_to_v14(v13.clone(), &CARDS).unwrap();
        let mut expected = v13;
        expected["formatVersion"] = 14.into();
        expected["log"][0]["choice"]["act"]["creature"]["beforeV14"] = true.into();
        assert_eq!(v14, expected);
    }

    #[test]
    fn version_9_to_10_renames_the_kinds_version_10_dropped_and_keeps_their_names() {
        let answer = |kind: &str| {
            json!({ "index": 0, "player": 0, "turn": 2, "step": "precombatMain", "kind": kind,
                "act": { "act": "done" } })
        };
        let renamed = [
            ("putOnBottom", "chooseObject"),
            ("discard", "chooseObject"),
            ("legendRule", "chooseObject"),
            ("crew", "chooseObject"),
            ("exileCost", "chooseObject"),
            ("payLife", "yesNo"),
            ("waterbend", "manaPayment"),
        ];
        assert_eq!(renamed.len(), KindBeforeV10::ALL.len());
        let mut log = vec![
            json!({ "flip": { "player": 0, "won": true } }),
            json!({ "choice": answer("priority") }),
            json!({ "auto": answer("manaPayment") }),
        ];
        log.extend(
            renamed
                .iter()
                .map(|(old, _)| json!({ "choice": answer(old) })),
        );
        log.extend(
            renamed
                .iter()
                .map(|(old, _)| json!({ "auto": answer(old) })),
        );
        let v9 = json!({ "formatVersion": 9, "seed": 1, "legacyWaterbend": true, "log": log });
        let v10 = v9_to_v10(v9.clone(), &CARDS).unwrap();
        let mut expected = v9;
        expected["formatVersion"] = 10.into();
        for (i, (old, new)) in renamed.iter().enumerate() {
            for (entry, key) in [(3 + i, "choice"), (3 + renamed.len() + i, "auto")] {
                expected["log"][entry][key]["kind"] = (*new).into();
                expected["log"][entry][key]["kindBeforeV10"] = (*old).into();
            }
        }
        assert_eq!(v10, expected);
        // An answer reads the same from a file of either version: the migrations before this
        // one read version 9's names.
        let read = |file: &Value, entry: usize| -> crate::save::Chosen {
            serde_json::from_value(file["log"][entry]["choice"].clone()).unwrap()
        };
        for entry in 3..3 + renamed.len() {
            assert_eq!(read(&expected, entry), read(&v10, entry));
            let what = read(&v10, entry).what.unwrap();
            assert_eq!(what.before_v10.map(KindBeforeV10::now), Some(what.kind));
        }
        assert_eq!(read(&v10, 1).what.unwrap().before_v10, None);
    }

    #[test]
    fn version_10_to_11_names_the_exception_of_a_one_one_copy() {
        let permanent = |extra: Value| {
            let mut p = json!({ "card": "Thundertrap Trainer", "owner": 1, "controller": 1,
                "token": true });
            p.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            p
        };
        let board = |p: Value| json!({ "checkpoint": { "turn": 3, "battlefield": [p] } });
        let v10 = json!({ "formatVersion": 10, "seed": 1, "log": [
            board(permanent(json!({ "oneOne": true }))),
            board(permanent(json!({}))),
        ] });
        let v11 = v10_to_v11(v10, &CARDS).unwrap();
        let excepted = permanent(json!({ "excepts": [{ "card": "Thundertrap Trainer",
            "except": 0 }] }));
        let expected = json!({ "formatVersion": 11, "seed": 1, "log": [
            board(excepted),
            board(permanent(json!({}))),
        ] });
        assert_eq!(v11, expected);
    }

    /// A version 15 file played under full control has every automatic answer off once
    /// migrated, and one played under the smart stops pays and orders automatically but never
    /// chooses a replacement effect, in the stops it began with and in each change of them.
    #[test]
    fn version_15_to_16_gives_old_stops_the_switches_full_control_meant() {
        use crate::protocol::StopsSetting;
        let v15 = json!({ "formatVersion": 15, "seed": 1,
            "stops": { "fullControl": true, "yours": [], "theirs": [] },
            "log": [{ "stops": { "fullControl": false, "yours": [], "theirs": [] } }, "halt"] });
        let v16 = v15_to_v16(v15, &CARDS).unwrap();
        assert_eq!(v16["formatVersion"], 16);
        let switches = |stops: &Value| {
            let s: StopsSetting = serde_json::from_value(stops.clone()).unwrap();
            (s.full_control, s.auto_tap, s.auto_order, s.auto_replacement)
        };
        assert_eq!(switches(&v16["stops"]), (true, false, false, false));
        assert_eq!(
            switches(&v16["log"][0]["stops"]),
            (false, true, true, false)
        );
        assert_eq!(v16["log"][1], "halt");
    }

    #[test]
    fn a_break_without_a_kind_names_a_replay() {
        let entry: Break = serde_json::from_value(json!({
            "save": "game.json.gz",
            "entry": 3,
            "reason": "This action now has a different effect."
        }))
        .unwrap();
        assert_eq!(entry.kind, SaveKind::Replay);
    }

    #[test]
    fn the_breaks_list_parses_with_one_entry_per_save() {
        let breaks = breaks().unwrap();
        let saves: std::collections::HashSet<_> =
            breaks.iter().map(|b| (b.kind, b.save.as_str())).collect();
        assert_eq!(saves.len(), breaks.len(), "a save listed twice");
        assert!(breaks.iter().all(|b| !b.reason.is_empty()));
    }
}

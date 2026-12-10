//! The family files' reader: what a misspelled or misplaced key does, and what it generates.

use std::collections::BTreeMap;

use crate::families::{REMOVED_TABLE, families_source, parse};

/// A key the reader doesn't know fails the build rather than being ignored, as a misspelled
/// `fuzz-alone` would otherwise give the family a test it was meant not to have.
#[test]
fn a_misspelled_key_or_a_keyword_name_fails() {
    let err = parse("evoke", "cards = [\"Fury\"]\nfuzz-alon = false\n").unwrap_err();
    assert!(err.contains("fuzz-alon"), "{err}");
    assert!(parse("move", "cards = [\"Fury\"]\n").is_err());
    assert!(parse("Evoke", "cards = [\"Fury\"]\n").is_err());
    assert!(parse("evoke", "fuzz-alone = false\n").is_err());
}

/// A leftover table of the removed gate fails the build with a message saying the gate was removed.
#[test]
fn a_table_of_the_removed_gate_fails_the_build() {
    let text = format!("cards = [\"Fury\"]\n[{REMOVED_TABLE}]\nratio = 1.25\n");
    let err = parse("evoke", &text).unwrap_err();
    assert!(err.contains("was removed"), "{err}");
}

/// A family with cards appears in the keystone table and the fuzz tests; one with
/// `fuzz-alone = false` in no fuzz test; a card with no constant is an error naming it.
#[test]
fn the_source_lists_each_family_where_its_keys_put_it() {
    let both = parse(
        "exile-casts",
        "cards = [\"Fury\"]\nfuzz-sideboard = [\"Grief\"]\n",
    )
    .unwrap();
    let session = parse("meld", "cards = [\"Grief\"]\nfuzz-alone = false\n").unwrap();
    let constants = BTreeMap::from([("Fury", "FURY".to_string()), ("Grief", "GRIEF".to_string())]);
    let source = families_source(&[both, session], &constants).unwrap();
    assert!(
        source.contains("(\"exile-casts\", &[names::FURY]),"),
        "{source}"
    );
    assert!(source.contains("(\"meld\", &[names::GRIEF]),"), "{source}");
    assert!(
        source.contains("(exile_casts, \"exile-casts\", [$crate::names::GRIEF]),"),
        "{source}"
    );
    assert!(!source.contains("(meld, "), "{source}");
    let unknown = parse("evoke", "cards = [\"Furry\"]\n").unwrap();
    let err = families_source(&[unknown], &constants).unwrap_err();
    assert!(err.contains("Furry"), "{err}");
}

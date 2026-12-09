use std::path::PathBuf;

use vellum_card_store::{STORE, is_loaded, load};

fn record(name: &str, id: &str) -> String {
    format!(
        r#"{{"name":"{name}","oracle_id":"o","scryfall_id":"{id}","set":"s","collector_number":"1","layout":"normal","faces":[{{"name":"{name}","type_line":"Creature","colors":[],"side":"front"}}]}}"#
    )
}

fn temp_store(tag: &str, lines: &[String]) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "vellum-card-store-{}-{tag}.tsv",
        std::process::id()
    ));
    let mut sorted = lines.to_vec();
    sorted.sort_unstable();
    let contents = format!("{}\n", sorted.join("\n"));
    std::fs::write(&path, contents).expect("the temporary store file writes");
    path
}

#[test]
fn loads_a_store_file_finds_records_and_rejects_a_second_load() {
    let missing = std::env::temp_dir().join(format!(
        "vellum-card-store-{}-missing.tsv",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&missing);
    assert!(
        load(&missing).is_err(),
        "loading a missing file returns an error"
    );
    assert!(!is_loaded(), "a failed load leaves the store unloaded");

    let first = temp_store(
        "first",
        &[
            format!("card:Alpha Wolf\t{}", record("Alpha Wolf", "alpha-1")),
            format!("token:Wolf\t{}", record("Wolf", "wolf-1")),
        ],
    );
    let second = temp_store(
        "second",
        &[format!("card:Beta Bear\t{}", record("Beta Bear", "beta-1"))],
    );

    load(&first).expect("the first store file loads");
    assert!(is_loaded());

    let found = STORE.card("Alpha Wolf").expect("finds the loaded card");
    assert_eq!(found.scryfall_id, "alpha-1");
    assert_eq!(
        STORE
            .card_ignoring_case("alpha wolf")
            .map(|r| r.scryfall_id),
        Some("alpha-1".to_owned())
    );
    assert_eq!(STORE.tokens("Wolf").len(), 1);
    assert!(STORE.card("Beta Bear").is_none());

    let error = load(&second).expect_err("a second load returns an error");
    assert!(
        error.contains("already loaded"),
        "unexpected error: {error}"
    );
    assert_eq!(
        STORE.card("Alpha Wolf").map(|r| r.scryfall_id),
        Some("alpha-1".to_owned()),
        "the first store stays active after a rejected second load"
    );
    assert!(STORE.card("Beta Bear").is_none());

    let _ = std::fs::remove_file(&first);
    let _ = std::fs::remove_file(&second);
}

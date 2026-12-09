//! A deck or a table profile that cannot be written is returned as an error and reported as a
//! failed write (`vellum_session::journal::write_failed`) of its kind, without a panic. Each test
//! puts a regular file where a folder must be and finds its own journal record by that path.

use vellum_protocol::SessionIds;
use vellum_protocol::ipc::TableSettings;
use vellum_protocol::ipc::decks::DeckImportRequest;
use vellum_session::journal;
use vellum_table::deck::Decks;
use vellum_table_session::connections::TableConnections;
use vellum_table_session::decks;

fn reported(kind: &str, needle: &str) -> bool {
    journal::recent(journal::CAPACITY).iter().any(|record| {
        record.source == "write"
            && record.data["kind"] == kind
            && record.data["error"]
                .as_str()
                .is_some_and(|error| error.contains(needle))
    })
}

#[test]
fn a_deck_that_cannot_be_saved_is_returned_and_reported() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("deck-blocked-by-a-file");
    std::fs::write(&file, b"not a folder").unwrap();
    let result = decks::import(
        &Decks::new(&file),
        DeckImportRequest {
            name: "deck-blocked-by-a-file".to_owned(),
            text: Some("1 Brainstorm".to_owned()),
            cod: None,
        },
    );
    assert!(result.is_err());
    assert!(reported("deck", "deck-blocked-by-a-file"));
}

#[test]
fn a_table_profile_that_cannot_be_written_is_returned_and_reported() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("profile-blocked-by-a-file");
    std::fs::write(&file, b"not a folder").unwrap();
    let connections = TableConnections::new(SessionIds::default(), file.clone(), |_| {}, |_| {});
    let result = connections.set_settings(&TableSettings { relay: None });
    assert!(result.is_err());
    assert!(reported("table", "profile-blocked-by-a-file"));
}

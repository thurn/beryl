//! The image addresses built for every printing in the card store are well formed and are
//! accepted by the art cache's downloader. Nothing here contacts the network.

use beryl_art::is_image_path;
use beryl_card_store::{Record, STORE};
use beryl_protocol::card_records::{CARD_BACK_ID, NAMELESS_TOKEN_ID, back, image};

const VERSIONS: [&str; 3] = ["art_crop", "normal", "large"];

/// Whether `id` is a lower-case hyphenated UUID (8-4-4-4-12 hex digits).
fn is_uuid(id: &str) -> bool {
    id.len() == 36
        && id.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_digit() || ('a'..='f').contains(&c),
        })
}

/// Checks the address of one image: its scheme, host and path shape, and that the downloader
/// accepts the path. `host` is the expected host and `dir` the path before the id's first
/// character, such as `/normal/front`.
fn check_address(url: &str, host: &str, dir: &str, id: &str, accepted: &str) {
    assert!(is_uuid(id), "{id:?} is not a lower-case hyphenated UUID");
    let rest = url
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("{url} is not https"));
    let (found, path) = rest
        .split_once('/')
        .unwrap_or_else(|| panic!("{url} has no path"));
    assert_eq!(found, host, "{url}");
    assert_eq!(
        format!("/{path}"),
        format!("{dir}/{}/{}/{id}.jpg", &id[0..1], &id[1..2]),
        "{url}"
    );
    assert!(
        is_image_path(accepted),
        "the downloader refuses {accepted} for {url}"
    );
}

/// Checks every face's three addresses of the printing `record`.
fn check_record(record: &Record) {
    assert!(!record.faces.is_empty(), "{} has no faces", record.name);
    for face in &record.faces {
        let side = face.side.as_str();
        for version in VERSIONS {
            let url = image(version, side, &record.scryfall_id);
            let dir = format!("/{version}/{side}");
            let path = url.strip_prefix("https://cards.scryfall.io").unwrap();
            check_address(
                &url,
                "cards.scryfall.io",
                &dir,
                &record.scryfall_id,
                path,
            );
        }
    }
}

/// Checks the card back's address: on its own host, and accepted under the `/backs` prefix
/// the client asks for it with.
fn check_back(id: &str) {
    let url = back(id);
    let path = url.strip_prefix("https://backs.scryfall.io").unwrap();
    check_address(&url, "backs.scryfall.io", "/large", id, &format!("/backs{path}"));
}

#[test]
fn every_printing_in_the_card_store_has_well_formed_image_addresses() {
    let text = beryl_test_files::read_to_string("data/card-store.tsv").unwrap();
    let mut records = 0;
    for line in text.lines() {
        let (_, value) = line.split_once('\t').unwrap();
        // An alias line only points at another key's record, which is checked on its own line.
        if value.starts_with("{\"alias\"") {
            continue;
        }
        let record: Record = serde_json::from_str(value).unwrap();
        check_record(&record);
        if let Some(id) = &record.card_back_id {
            check_back(id);
        }
        records += 1;
    }
    assert!(records > 30_000, "read only {records} records");
}

#[test]
fn every_pinned_printing_has_well_formed_image_addresses() {
    let text = beryl_test_files::read_to_string("data/card-printings.csv").unwrap();
    let mut rows = 0;
    for line in text.lines().skip(1).filter(|l| !l.is_empty()) {
        // `name,set,collector_number`, with a name containing a comma in quotes.
        let (name, rest) = match line.strip_prefix('"') {
            Some(quoted) => quoted.split_once("\",").unwrap(),
            None => line.split_once(',').unwrap(),
        };
        let (set, collector_number) = rest.split_once(',').unwrap();
        let record = STORE
            .card(name)
            .unwrap_or_else(|| panic!("the card store has no card {name}"));
        assert_eq!(
            (record.set.as_str(), record.collector_number.as_str()),
            (set, collector_number),
            "the store's printing of {name} is not the one card-printings.csv pins"
        );
        check_record(&record);
        rows += 1;
    }
    assert!(rows > 100, "read only {rows} rows");
}

#[test]
fn the_fixed_ids_have_well_formed_addresses() {
    check_back(CARD_BACK_ID);
    assert!(is_uuid(NAMELESS_TOKEN_ID));
}

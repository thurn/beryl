//! Lookup tables mapping English Scryfall printing ids to localized printing ids.
//!
//! Each `cards-<lang>.bin` file (`ja`, `fr`, `it`, `de`, `es`) holds packed 32-byte records
//! with no header, sorted in ascending bytewise order of the first 16 bytes. Each record is
//! `(english_id, localized_id)` as two raw 16-byte UUIDs.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use app_client::settings::Locale;

/// Scryfall's card image host prefix for front and back card faces.
const CARDS_PREFIX: &str = "https://cards.scryfall.io/";
/// Bytes per `(english_id, localized_id)` record.
const RECORD_BYTES: usize = 32;

/// A sorted table of `(english_id, localized_id)` printing pairs read once from
/// `cards-<lang>.bin`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageTable {
    bytes: Vec<u8>,
}

impl LanguageTable {
    /// Reads and validates a local `cards-<lang>.bin` table. Download callers must verify the
    /// file against the signed update manifest first.
    #[must_use]
    pub fn open(path: &Path) -> Option<Self> {
        let bytes = fs::read(path).ok()?;
        Self::from_bytes(bytes)
    }

    /// Wraps packed 32-byte `(english_id, localized_id)` records. Returns `None` for a partial
    /// record or if the English ids are out of order or repeated.
    #[must_use]
    pub fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        let (records, remainder) = bytes.as_chunks::<RECORD_BYTES>();
        let sorted = records.windows(2).all(|pair| pair[0][..16] < pair[1][..16]);
        (remainder.is_empty() && sorted).then_some(Self { bytes })
    }

    /// Builds a table from `(english_id, localized_id)` pairs, sorting them by `english_id`.
    #[must_use]
    pub fn from_pairs(mut pairs: Vec<([u8; 16], [u8; 16])>) -> Self {
        pairs.sort_by_key(|(english, _)| *english);
        pairs.dedup_by_key(|(english, _)| *english);
        let mut bytes = Vec::with_capacity(pairs.len() * RECORD_BYTES);
        for (english, localized) in pairs {
            bytes.extend_from_slice(&english);
            bytes.extend_from_slice(&localized);
        }
        Self { bytes }
    }

    /// Looks up `english_id` by binary search over the 32-byte records.
    #[must_use]
    pub fn find(&self, english_id: [u8; 16]) -> Option<[u8; 16]> {
        let (records, _) = self.bytes.as_chunks::<RECORD_BYTES>();
        let index = records
            .binary_search_by(|record| record[..16].cmp(&english_id))
            .ok()?;
        records[index][16..].try_into().ok()
    }

    /// Builds the localized Scryfall image URL for a front face's English URL, or returns `None`
    /// when the URL is a back face, a card back, or has no entry in this table.
    ///
    /// A Scryfall image path includes two folder segments taken from the first two characters of
    /// the printing id (`.../front/<a>/<b>/<id>.jpg`), so the localized URL is built from the
    /// localized id rather than by replacing the id in place.
    #[must_use]
    pub fn localize_image_url(&self, english_url: &str) -> Option<String> {
        let rest = english_url.strip_prefix(CARDS_PREFIX)?;
        let mut parts = rest.split('/');
        let version = parts.next()?;
        let side = parts.next()?;
        let first = parts.next()?;
        let second = parts.next()?;
        let file = parts.next()?;
        if parts.next().is_some() || side != "front" {
            return None;
        }
        let id = file.strip_suffix(".jpg")?;
        let english_uuid = parse_uuid(id)?;
        if first != &id[0..1] || second != &id[1..2] {
            return None;
        }
        let localized_uuid = self.find(english_uuid)?;
        if localized_uuid == english_uuid {
            return None;
        }
        let localized_id = format_uuid(localized_uuid);
        Some(format!(
            "{CARDS_PREFIX}{version}/front/{}/{}/{localized_id}.jpg",
            &localized_id[0..1],
            &localized_id[1..2],
        ))
    }
}

/// The two-letter file code in `cards-<lang>.bin` for a non-English [`Locale`].
#[must_use]
pub const fn language_code(locale: Locale) -> Option<&'static str> {
    match locale {
        Locale::English => None,
        Locale::Japanese => Some("ja"),
        Locale::French => Some("fr"),
        Locale::Italian => Some("it"),
        Locale::German => Some("de"),
        Locale::Spanish => Some("es"),
    }
}

/// Opens a developer-generated printing table in the checkout's `data/` directory. The update
/// downloader registers its tables separately after verifying them.
#[must_use]
pub fn open_language_table(locale: Locale) -> Option<LanguageTable> {
    let code = language_code(locale)?;
    let filename = format!("cards-{code}.bin");
    let checkout = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../data")
        .join(&filename);
    LanguageTable::open(&checkout)
}

/// Parses a hyphenated lowercase hexadecimal UUID (`xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`) into
/// its 16 raw bytes.
#[must_use]
pub fn parse_uuid(id: &str) -> Option<[u8; 16]> {
    let bytes = id.as_bytes();
    if bytes.len() != 36 {
        return None;
    }
    if bytes[8] != b'-' || bytes[13] != b'-' || bytes[18] != b'-' || bytes[23] != b'-' {
        return None;
    }
    let mut out = [0u8; 16];
    let mut at = 0usize;
    let mut i = 0usize;
    while i < 36 {
        if matches!(i, 8 | 13 | 18 | 23) {
            i += 1;
            continue;
        }
        let hi = hex_nibble(bytes[i])?;
        let lo = hex_nibble(bytes[i + 1])?;
        out[at] = (hi << 4) | lo;
        at += 1;
        i += 2;
    }
    Some(out)
}

/// Formats 16 raw UUID bytes as a hyphenated lowercase hexadecimal string.
#[must_use]
pub fn format_uuid(bytes: [u8; 16]) -> String {
    let mut out = String::with_capacity(36);
    for (i, byte) in bytes.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        let _ = write!(out, "{byte:02x}");
    }
    out
}

const fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EN_A: &str = "1850d1d5-f506-4e50-9d51-408f987bbbbd";
    const JA_A: &str = "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d";
    const EN_B: &str = "43ab3ed2-2b50-4488-a21f-60965222970a";
    const JA_B: &str = "0f1e2d3c-4b5a-4968-8776-655443322110";
    const MISSING: &str = "c8817585-0d32-4d56-9142-0d29512e86a9";

    #[test]
    fn uuid_round_trips_and_rejects_bad_input() {
        let raw = parse_uuid(EN_A).expect("valid UUID");
        assert_eq!(format_uuid(raw), EN_A);
        assert_eq!(parse_uuid("not-a-uuid"), None);
        assert_eq!(parse_uuid(&EN_A.to_ascii_uppercase()), None);
    }

    #[test]
    fn from_bytes_rejects_truncated_or_misordered_records() {
        let table = LanguageTable::from_pairs(vec![([1; 16], [3; 16]), ([2; 16], [4; 16])]);
        assert_eq!(
            LanguageTable::from_bytes(table.bytes.clone()),
            Some(table.clone())
        );
        for length in 0..table.bytes.len() {
            let truncated = LanguageTable::from_bytes(table.bytes[..length].to_vec());
            assert_eq!(truncated.is_some(), length.is_multiple_of(RECORD_BYTES));
        }
        let reversed = [&table.bytes[32..], &table.bytes[..32]].concat();
        assert!(LanguageTable::from_bytes(reversed).is_none());
        let duplicated = table.bytes[..32].repeat(2);
        assert!(LanguageTable::from_bytes(duplicated).is_none());
    }

    #[test]
    fn find_locates_entries_by_binary_search() {
        let en_a = parse_uuid(EN_A).unwrap();
        let ja_a = parse_uuid(JA_A).unwrap();
        let en_b = parse_uuid(EN_B).unwrap();
        let ja_b = parse_uuid(JA_B).unwrap();
        let missing = parse_uuid(MISSING).unwrap();
        // Pass unsorted to verify `from_pairs` sorts by English id.
        let table = LanguageTable::from_pairs(vec![(en_b, ja_b), (en_a, ja_a)]);
        assert_eq!(table.find(en_a), Some(ja_a));
        assert_eq!(table.find(en_b), Some(ja_b));
        assert_eq!(table.find(missing), None);
        assert_eq!(LanguageTable::from_pairs(Vec::new()).find(en_a), None);
    }

    #[test]
    fn localize_image_url_rebuilds_front_folders_and_leaves_backs_alone() {
        let table =
            LanguageTable::from_pairs(vec![(parse_uuid(EN_A).unwrap(), parse_uuid(JA_A).unwrap())]);
        let front = format!("https://cards.scryfall.io/large/front/1/8/{EN_A}.jpg");
        assert_eq!(
            table.localize_image_url(&front),
            Some(format!(
                "https://cards.scryfall.io/large/front/a/1/{JA_A}.jpg"
            ))
        );
        // Back faces of double-faced cards stay unchanged.
        let back_face = format!("https://cards.scryfall.io/large/back/1/8/{EN_A}.jpg");
        assert_eq!(table.localize_image_url(&back_face), None);
        // Card backs stay unchanged.
        let card_back =
            "https://backs.scryfall.io/large/0/a/0aeebaf5-8c7d-4636-9e82-8c27447861f7.jpg";
        assert_eq!(table.localize_image_url(card_back), None);
        // Printings absent from the table stay unchanged.
        let absent = format!("https://cards.scryfall.io/large/front/c/8/{MISSING}.jpg");
        assert_eq!(table.localize_image_url(&absent), None);
    }

    #[test]
    fn open_language_table_skips_english() {
        assert!(open_language_table(Locale::English).is_none());
    }
}

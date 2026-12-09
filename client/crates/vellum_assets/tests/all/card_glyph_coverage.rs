//! Every drawn card-store field and language name has a glyph in each text font's chain.

use kit_base::typography::fonts::{Font, LOCALE_NAMES};
use swash::FontRef;

// The subset covers both previously missing characters, U+A789 and U+02E3. This list
// may only shrink: a new missing character must be added to a bundled font instead.
const KNOWN_MISSING: &[char] = &[];

#[test]
fn card_fields_and_language_names_have_glyphs() {
    // Card frames use Crimson Pro and interface text can use the bundled serif or other
    // faces. Check card fields in Crimson Pro’s chain and language names in each chain,
    // including whichever serif face is bundled.
    let fonts = [Font::CrimsonPro, Font::Cinzel, Font::OpenSans, Font::Serif];
    let chains: Vec<_> = fonts
        .iter()
        .map(|font| {
            font.chain()
                .iter()
                .map(|link| FontRef::from_index(link.file().data, 0).unwrap())
                .collect::<Vec<_>>()
        })
        .collect();
    let mut missing = std::collections::BTreeSet::new();
    let mut check = |name: &str, field: &str, value: &str, card: bool| {
        for character in value.chars().filter(|c| !c.is_control()) {
            for (font, chain) in fonts.iter().zip(&chains) {
                if card && *font != Font::CrimsonPro {
                    continue;
                }
                if !chain.iter().any(|face| face.charmap().map(character) != 0)
                    && !KNOWN_MISSING.contains(&character)
                {
                    missing.insert(format!(
                        "{name}: {field}: {character:?} (U+{:04X}) in {font:?}",
                        u32::from(character)
                    ));
                }
            }
        }
    };
    for name in LOCALE_NAMES {
        check(name, "language name", name, false);
    }
    let store = vellum_test_files::read_to_string("data/card-store.tsv").unwrap();
    for line in store.lines() {
        let (_, json) = line.split_once('\t').expect("card store record has a tab");
        let record: serde_json::Value =
            serde_json::from_str(json).expect("card store record is JSON");
        let name = record["name"].as_str().unwrap_or("unknown card");
        if let Some(faces) = record["faces"].as_array() {
            for face in faces {
                for field in [
                    "name",
                    "type_line",
                    "oracle_text",
                    "mana_cost",
                    "power",
                    "toughness",
                    "loyalty",
                ] {
                    if let Some(value) = face[field].as_str() {
                        check(name, field, value, true);
                    }
                }
            }
        }
    }
    assert!(
        missing.is_empty(),
        "no font in the fallback chain draws:\n{}",
        missing.into_iter().collect::<Vec<_>>().join("\n")
    );
}

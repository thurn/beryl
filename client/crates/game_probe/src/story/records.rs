//! Placeholder card records for authored stories.

use vellum_protocol::card_records::{CardEntry, CardFace, CardImages, CardRecords};
use vellum_protocol::protocol::PlayerView;

/// Placeholder faces for the cards of `views`, one per name.
#[must_use]
pub fn placeholder_records(views: &[PlayerView]) -> CardRecords {
    let names = views
        .iter()
        .flat_map(|view| &view.objects)
        .filter_map(|object| object.name.as_deref());
    let mut records =
        vellum_card_records::card_records_among(names, vellum_card_records::TokenMakers::NONE);
    for object in views.iter().flat_map(|view| &view.objects) {
        let Some(name) = &object.name else { continue };
        // Each printing is a face of its own, as in a game.
        if let Some(ix) = object.printing {
            records.printings.entry(ix).or_insert_with(|| {
                // The printing's real art when the card store has one, which draws once the
                // art is in the cache; its frame, as every placeholder is, until then.
                vellum_card_records::printing_entry(ix)
                    .unwrap_or_else(|| placeholder(name, &format!("stress-printing-{}", ix.0)))
            });
        }
        let entries = if object.token {
            &mut records.tokens
        } else {
            &mut records.cards
        };
        entries
            .entry(name.clone())
            .or_insert_with(|| placeholder(name, &format!("stress-{}", object.slot.0)));
    }
    records
}

/// A card named `name` whose only face has the image `large`, which names no scan.
fn placeholder(name: &str, large: &str) -> CardEntry {
    CardEntry {
        name: name.to_owned(),
        scryfall_id: String::new(),
        set: String::new(),
        collector_number: String::new(),
        layout: "normal".to_owned(),
        rarity: String::new(),
        artist: String::new(),
        faces: vec![CardFace {
            name: name.to_owned(),
            mana_cost: None,
            type_line: String::new(),
            oracle_text: None,
            power: None,
            toughness: None,
            loyalty: None,
            colors: Vec::new(),
            images: CardImages {
                art_crop: String::new(),
                normal: String::new(),
                large: large.to_owned(),
            },
        }],
    }
}

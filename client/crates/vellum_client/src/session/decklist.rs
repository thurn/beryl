//! The card records of a game's decklists.

use std::collections::BTreeSet;

use vellum_session::card_records::{
    CardRecords, CardRecordsRequest, card_records, token_record_key,
};

/// The card store's records for every card of `decks`, main decks and sideboards alike, and
/// every token or emblem those cards make.
#[must_use]
pub fn decklist_records(decks: &[Vec<(u8, String)>]) -> CardRecords {
    let mut names = BTreeSet::new();
    let tokens_of = |name: &str, names: &mut BTreeSet<String>| {
        let Some(card) = vellum_cards::CARDS.get(name) else {
            return;
        };
        for &token in card.tokens {
            if let Some(key) = token_record_key(&vellum_cards::CARDS, token) {
                names.insert(key.into_string());
            } else {
                names.extend(
                    token
                        .face_ixs()
                        .map(|face| token.face_name(face).to_owned()),
                );
            }
        }
    };
    for (_, name) in decks.iter().flatten() {
        names.insert(name.clone());
        tokens_of(name, &mut names);
    }
    // A dungeon is never in a decklist: a card ventures into it from outside the game, and its
    // rooms make tokens (Lost Mine of Phandelver's Goblin) that no deck card lists. Without
    // their records those tokens draw as a card back.
    for &card in vellum_cards::CARDS.cards() {
        let name = card.name;
        let is_dungeon = vellum_card_store::STORE.card(name).is_some_and(|record| {
            (record.faces.first())
                .is_some_and(|face| face.type_line.split_whitespace().next() == Some("Dungeon"))
        });
        if is_dungeon {
            tokens_of(name, &mut names);
        }
    }
    card_records(
        &CardRecordsRequest {
            names: names.into_iter().collect(),
        },
        &vellum_cards::CARDS,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game whose decklists hold no dungeon still gets the record of the Goblin that Lost Mine of
    /// Phandelver's Goblin Lair makes, which the player saw drawn as a card back.
    #[test]
    fn decklist_records_include_the_tokens_dungeon_rooms_make() {
        let records = decklist_records(&[vec![(1, "Island".to_owned())]]);
        let goblin = vellum_card_store::STORE
            .card("Lost Mine of Phandelver")
            .and_then(|record| {
                record
                    .tokens
                    .into_iter()
                    .find(|link| link.name == "Goblin Token")
            })
            .expect("the store links the dungeon's Goblin");
        let key =
            vellum_session::card_records::token_printing_key(&goblin.name, &goblin.scryfall_id);
        assert!(records.tokens.contains_key(&key), "no record for {key}");
    }
}

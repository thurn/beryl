//! The prompts of the filmed M6 mechanics, in Arena's words (`wording.rs` cites each
//! recording): connive's discard, modular's question, the play of a hidden card and
//! landcycling's search.

use super::*;

/// What `card`'s scenarios ask with `purpose`, each as its title, then its subtitle.
fn said(card: &str, purpose: Purpose) -> Vec<(String, String)> {
    let (_, scenarios) = vellum_cards::scenarios()
        .iter()
        .find(|(name, _)| *name == card)
        .unwrap_or_else(|| panic!("{card} has scenarios"));
    let mut seen = Vec::new();
    for (decision, _) in asked_in(scenarios) {
        if decision.prompt.is(purpose) {
            let words = (
                english(&decision.prompt.title),
                english(&decision.prompt.subtitle),
            );
            if !seen.contains(&words) {
                seen.push(words);
            }
        }
    }
    seen
}

#[test]
fn a_connive_discard_says_what_a_nonland_card_gets() {
    // `_IBqPx0gcag` 7:59.5.
    assert_eq!(
        said("Ledger Shredder", Purpose::Discard),
        [(
            "Discard a card. (If you discard a nonland card, put a +1/+1 counter on the \
             conniving creature.)"
                .to_owned(),
            String::new()
        )]
    );
}

#[test]
fn modular_asks_to_put_its_counters_on_a_creature() {
    // `fCpA9w_6hI0` 3:40.5.
    assert_eq!(
        said("Arcbound Ravager", Purpose::May),
        [(
            "(Arcbound Ravager) Put +1/+1 counters on target creature?".to_owned(),
            String::new()
        )]
    );
}

#[test]
fn the_play_of_a_hidden_card_is_offered_as_arena_offers_it() {
    // `SN9QFe2kM4Y` 28:26.0, `jD7VqaT8VC8` 41:50.0.
    assert_eq!(
        said("Shelldock Isle", Purpose::CastOffer),
        [(
            "Select Card to Cast".to_owned(),
            "Play the exiled card without paying its mana cost?".to_owned()
        )]
    );
}

#[test]
fn landcycling_searches_for_the_land_type() {
    // `krskVfn2v5Q` 41:43.0.
    assert_eq!(
        said("Generous Ent", Purpose::Search),
        [(
            "Choose Up To One".to_owned(),
            "(Generous Ent) Search for a Forest card.".to_owned()
        )]
    );
}

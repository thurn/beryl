use super::{Deck, validate_commander};
use crate::names;

/// A commander (mono-white) and `rest`, topped up to 100 cards with Plains.
fn deck_of(commander: &str, rest: &[(u8, &str)]) -> Result<(), Vec<String>> {
    let others: u8 = rest.iter().map(|&(n, _)| n).sum();
    let mut list = rest.to_vec();
    list.push((99 - others, names::PLAINS));
    validate_commander(&Deck {
        commander,
        list: &list,
    })
}

fn rules(result: Result<(), Vec<String>>) -> Vec<String> {
    result
        .unwrap_err()
        .into_iter()
        .map(|message| message.split(':').next().unwrap().to_owned())
        .collect()
}

#[test]
fn a_legal_deck_passes() {
    let rest = [(1, names::SOL_RING), (1, names::SWORDS_TO_PLOWSHARES)];
    assert_eq!(deck_of(names::ADELINE_RESPLENDENT_CATHAR, &rest), Ok(()));
}

#[test]
fn too_few_cards_break_903_5a() {
    let list = [(10, names::PLAINS)];
    let deck = Deck {
        commander: names::ADELINE_RESPLENDENT_CATHAR,
        list: &list,
    };
    assert_eq!(rules(validate_commander(&deck)), ["903.5a"]);
}

#[test]
fn a_duplicate_nonbasic_breaks_903_5b() {
    let rest = [(2, names::SOL_RING)];
    assert_eq!(
        rules(deck_of(names::ADELINE_RESPLENDENT_CATHAR, &rest)),
        ["903.5b"]
    );
}

#[test]
fn an_off_color_card_breaks_903_5c() {
    let rest = [(1, names::COUNTERSPELL)];
    assert_eq!(
        rules(deck_of(names::ADELINE_RESPLENDENT_CATHAR, &rest)),
        ["903.5c"]
    );
}

#[test]
fn an_off_color_basic_breaks_903_5c_and_903_5d() {
    let rest = [(1, names::ISLAND)];
    assert_eq!(
        rules(deck_of(names::ADELINE_RESPLENDENT_CATHAR, &rest)),
        ["903.5c", "903.5d"]
    );
}

#[test]
fn a_commander_that_is_not_legendary_breaks_903_3() {
    assert_eq!(rules(deck_of(names::SAVANNAH_LIONS, &[])), ["903.3"]);
}

/// Every Commander test-bed deck is legal. The decks arrive with their own tickets, so a key
/// that names none yet is skipped.
#[test]
fn every_commander_deck_is_legal() {
    for key in [
        "commander-adeline",
        "commander-urza",
        "commander-reki",
        "commander-griselbrand",
    ] {
        let Some(named) = crate::decks::named(key) else {
            continue;
        };
        let commander = named
            .commander
            .expect("a Commander deck names its commander");
        let deck = Deck {
            commander,
            list: named.list,
        };
        assert_eq!(validate_commander(&deck), Ok(()), "{key}");
    }
}

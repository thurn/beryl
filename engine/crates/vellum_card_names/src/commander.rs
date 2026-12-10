//! Commander deck validation.
//!
//! Implements: CR 903.3, CR 903.5a, CR 903.5b, CR 903.5c, CR 903.5d.

use std::collections::HashSet;

use vellum_card_store::facts::is_legendary_type_line;
use vellum_card_store::{Color, ColorSet, Record, STORE};

/// A Commander deck: its commander and the other cards.
#[derive(Clone, Copy, Debug)]
pub struct Deck<'a> {
    /// The card designated as the commander, which is not in `list`.
    pub commander: &'a str,
    /// The other cards, as counts of card names.
    pub list: &'a [(u8, &'a str)],
}

/// Checks a Commander deck against the deck construction rules, and returns a message for every
/// rule it breaks.
///
/// # Errors
///
/// Returns every violation found, one message each.
pub fn validate_commander(deck: &Deck<'_>) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();

    // CR 903.5a: "Each deck must contain exactly 100 cards, including its commander. In other
    // words, the minimum deck size and the maximum deck size are both 100."
    let size: usize = 1 + deck
        .list
        .iter()
        .map(|&(n, _)| usize::from(n))
        .sum::<usize>();
    if size != 100 {
        errors.push(format!("903.5a: the deck has {size} cards, not 100"));
    }

    let Some(commander) = STORE.card(deck.commander) else {
        errors.push(format!("unknown commander {}", deck.commander));
        return Err(errors);
    };
    check_commander(&commander, &mut errors);
    let identity = commander.color_identity();

    let mut seen: HashSet<&str> = HashSet::new();
    seen.insert(deck.commander);
    for &(count, name) in deck.list {
        let Some(card) = STORE.card(name) else {
            errors.push(format!("unknown card {name}"));
            continue;
        };
        let type_line = type_line(&card);
        let basic = is_basic(type_line);
        // CR 903.5b: "Other than basic lands, each card in a Commander deck must have a
        // different English name."
        if !basic && (count > 1 || !seen.insert(name)) {
            errors.push(format!("903.5b: {name} appears more than once"));
        }
        // CR 903.5c: "A card can be included in a Commander deck only if every color in its
        // color identity is also found in the color identity of the deck's commander."
        if !card.color_identity().is_subset_of(identity) {
            errors.push(format!(
                "903.5c: {name} is outside the commander's color identity"
            ));
        }
        // CR 903.5d: "A card with a basic land type may be included in a Commander deck only if
        // each color of mana it could produce is included in the commander's color identity."
        let off_color = !land_type_colors(type_line).is_subset_of(identity);
        if off_color {
            errors.push(format!(
                "903.5d: {name} has a basic land type for a color outside the commander's"
            ));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// CR 903.3: "Each deck has a legendary card designated as its commander. That card must be
/// either (a) a creature card, (b) a Vehicle card, or (c) a Spacecraft card with one or more
/// power/toughness boxes."
fn check_commander(card: &Record, errors: &mut Vec<String>) {
    let Some(face) = card.faces.first() else {
        return;
    };
    let types = types(&face.type_line);
    let has = |word: &str| types.contains(&word);
    let legal_type = has("Creature")
        || has("Vehicle")
        || (has("Spacecraft") && face.power.is_some() && face.toughness.is_some());
    if !is_legendary_type_line(&face.type_line) || !legal_type {
        errors.push(format!(
            "903.3: {} is not a legendary creature, Vehicle or Spacecraft",
            card.name
        ));
    }
}

fn type_line(card: &Record) -> &str {
    card.faces
        .first()
        .map_or("", |face| face.type_line.as_str())
}

/// The words of a type line, supertypes, types and subtypes together.
fn types(type_line: &str) -> Vec<&str> {
    type_line
        .split(|c: char| c.is_whitespace() || c == '—' || c == '/')
        .filter(|word| !word.is_empty())
        .collect()
}

fn is_basic(type_line: &str) -> bool {
    types(type_line).contains(&"Basic")
}

/// The colors of the basic land types in a type line (CR 305.6: each basic land type gives the
/// ability to tap for its color of mana).
fn land_type_colors(type_line: &str) -> ColorSet {
    types(type_line)
        .into_iter()
        .filter_map(|word| match word {
            "Plains" => Some(Color::White),
            "Island" => Some(Color::Blue),
            "Swamp" => Some(Color::Black),
            "Mountain" => Some(Color::Red),
            "Forest" => Some(Color::Green),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests;

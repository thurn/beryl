//! Alternatives that read as one phrase rather than a list of nouns: "with power or toughness 2
//! or less", "with a basic land type" and "a green or white creature".

use super::{Ctx, Noun};
use crate::BasicLandTypes;
use crate::filter::Filter;
use crate::render::words::{colors, list};

impl Ctx {
    /// Adds the one phrase that `filters`, read as "any of", say together, and returns whether
    /// it did. Returns false for alternatives that are plain nouns.
    pub(super) fn add_special_alternatives(&mut self, noun: &mut Noun, filters: &[Filter]) -> bool {
        if let [
            Filter::PowerAtMost(power),
            Filter::ToughnessAtMost(toughness),
        ]
        | [
            Filter::ToughnessAtMost(toughness),
            Filter::PowerAtMost(power),
        ] = filters
            && power == toughness
        {
            noun.suffix(format!("with power or toughness {power} or less"));
            return true;
        }
        if filters.len() == BasicLandTypes::SUBTYPES.len()
            && BasicLandTypes::SUBTYPES
                .iter()
                .all(|&(_, subtype)| filters.contains(&Filter::Subtype(subtype)))
            && !self.words.changes_subtypes()
        {
            noun.suffix("with a basic land type".to_owned());
            return true;
        }
        // "A green or white creature": alternative colors are one adjective, in the order the
        // card lists them (Oracle text does not always put colors in WUBRG order).
        if let Some(each) = filters
            .iter()
            .map(|f| {
                if let Filter::ColorWords(set) = f {
                    Some(colors(set.read(&self.words)))
                } else {
                    None
                }
            })
            .collect::<Option<Vec<_>>>()
            && !each.is_empty()
        {
            let names: Vec<String> = each.into_iter().flatten().collect();
            noun.adjectives.push(list(&names, "or"));
            return true;
        }
        false
    }
}

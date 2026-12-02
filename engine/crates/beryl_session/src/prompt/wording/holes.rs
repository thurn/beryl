//! Filling the wording table's templates.

use beryl_engine::Zone;

use super::{Worded, Wording};

/// What fills a template's holes (the module comment lists them): the record's numbers and
/// cost, and the names and places the view gives.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Holes<'a> {
    pub count: u16,
    pub most: u16,
    /// The record's mana cost, if it has one.
    pub cost: Option<&'a str>,
    pub source: Option<&'a str>,
    pub name: Option<&'a str>,
    /// One card the filter of the asking spell or ability describes, with its article.
    pub what: Option<&'a str>,
    /// The zone the card asked about lies in.
    pub from: Option<Zone>,
}

/// Small numbers in words, as rules text writes them.
const NUMBERS: [&str; 11] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
];

impl Holes<'_> {
    /// `template` with its holes filled, or None if it has a hole with nothing to fill it: a
    /// card that has no name here, a cost of no mana.
    pub(crate) fn fill(&self, template: &str) -> Option<String> {
        let mut out = String::with_capacity(template.len());
        let mut rest = template;
        while let Some(open) = rest.find('{') {
            let (before, hole) = rest.split_at(open);
            out.push_str(before);
            let close = hole.find('}')?;
            let (name, after) = (&hole[1..close], &hole[close + 1..]);
            match name {
                "count" => out.push_str(&self.count.to_string()),
                "most" => out.push_str(&self.most.to_string()),
                "most:words" => match NUMBERS.get(usize::from(self.most)) {
                    Some(word) => out.push_str(word),
                    None => out.push_str(&self.most.to_string()),
                },
                "cost" => out.push_str(self.cost?),
                "source" => out.push_str(self.source?),
                "name" => out.push_str(self.name?),
                "what" => out.push_str(self.what?),
                "from" => {
                    let zone = match self.from {
                        Some(Zone::Graveyard) => " from your graveyard",
                        Some(Zone::Hand) => " from your hand",
                        Some(Zone::Library) => " from your library",
                        Some(Zone::Exile) => " from your exile",
                        Some(Zone::Stack) => " from your stack",
                        Some(Zone::Battlefield | Zone::Nowhere | Zone::Merged) | None => "",
                    };
                    out.push_str(zone);
                }
                // The prompt's state, for whoever holds it; and a mana symbol, which is
                // written in braces too.
                _ => out.push_str(&hole[..=close]),
            }
            rest = after;
        }
        out.push_str(rest);
        Some(out)
    }

    /// A button's label, empty if it has a hole with nothing to fill it.
    pub(crate) fn label(&self, template: Worded) -> String {
        self.fill(template.text).unwrap_or_default()
    }

    /// The title of `wording`: its own, or the unnamed one where a hole of it has nothing to
    /// fill it.
    pub(crate) fn title(&self, wording: &Wording) -> String {
        self.fill(wording.title.text)
            .or_else(|| self.fill(wording.unnamed.text))
            .unwrap_or_default()
    }

    /// The subtitle of `wording`: its own, or the unnamed fallback where a hole of it has
    /// nothing to fill it.
    pub(crate) fn subtitle(&self, wording: &Wording) -> String {
        if wording.subtitle.text.is_empty() {
            return String::new();
        }
        self.fill(wording.subtitle.text)
            .or_else(|| self.fill(wording.unnamed.text))
            .unwrap_or_default()
    }
}

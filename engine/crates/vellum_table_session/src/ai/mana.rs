//! Fixed mana costs and one-mana tap abilities used by the manual-table opponent.

use vellum_table::state::ObjectId;

use super::oracle::Printed;

const COLORS: u8 = 0b1_1111;
const COLORLESS: u8 = 0b10_0000;

fn symbol(text: &str) -> Option<u8> {
    let index = ["w", "u", "b", "r", "g", "c"]
        .iter()
        .position(|&symbol| symbol == text)?;
    Some(1 << index)
}

pub(super) fn production(card: &Printed) -> u8 {
    let mut colors = 0;
    if card.is_land()
        && let Some((_, subtypes)) = card.face().type_line.split_once('—')
    {
        for subtype in subtypes.split_whitespace() {
            colors |= match subtype {
                "Plains" => 1,
                "Island" => 2,
                "Swamp" => 4,
                "Mountain" => 8,
                "Forest" => 16,
                _ => 0,
            };
        }
    }
    for line in card.lines() {
        let Some(mana) = line
            .strip_prefix("{t}: add ")
            .and_then(|s| s.strip_suffix('.'))
        else {
            continue;
        };
        if matches!(
            mana,
            "one mana of any color" | "one mana of any color of your choice"
        ) {
            colors |= COLORS;
        } else if let Some(fixed) = fixed_production(mana) {
            colors |= fixed;
        }
    }
    colors
}

fn fixed_production(text: &str) -> Option<u8> {
    let mut options = text.split(" or ");
    let first = options.next()?;
    let Some(last) = options.next() else {
        return braced_symbol(first);
    };
    if options.next().is_some() {
        return None;
    }
    let first = first.strip_suffix(',').unwrap_or(first);
    first
        .split(", ")
        .try_fold(braced_symbol(last)?, |colors, option| {
            Some(colors | braced_symbol(option)?)
        })
}

fn braced_symbol(text: &str) -> Option<u8> {
    symbol(text.strip_prefix('{')?.strip_suffix('}')?)
}

#[derive(Debug)]
pub(super) struct Cost {
    generic: usize,
    symbols: Vec<u8>,
}

impl Cost {
    pub(super) fn parse(cost: &str) -> Option<Self> {
        let cost = cost.to_ascii_lowercase();
        let mut rest = cost.as_str();
        let mut generic = 0_usize;
        let mut symbols = Vec::new();
        if rest.is_empty() {
            return None;
        }
        while !rest.is_empty() {
            let (part, tail) = rest.strip_prefix('{')?.split_once('}')?;
            rest = tail;
            if !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()) {
                generic = generic.checked_add(part.parse().ok()?)?;
            } else if let Some(fixed) = symbol(part) {
                symbols.push(fixed);
            } else if let Some(color) = part.strip_suffix("/p").and_then(symbol) {
                // A Phyrexian symbol, paid here with mana of its color: the manual table's
                // opponent pays no life for one.
                if color & COLORLESS != 0 {
                    return None;
                }
                symbols.push(color);
            } else {
                let (a, b) = part.split_once('/')?;
                let hybrid = symbol(a)? | symbol(b)?;
                if hybrid & COLORLESS != 0 || hybrid.count_ones() != 2 {
                    return None;
                }
                symbols.push(hybrid);
            }
        }
        Some(Self { generic, symbols })
    }

    pub(super) fn value(&self) -> usize {
        self.generic.saturating_add(self.symbols.len())
    }

    pub(super) fn pay(&self, sources: &[Source]) -> Option<Vec<ObjectId>> {
        if self.value() > sources.len() {
            return None;
        }
        // Find a distinct source for each fixed or hybrid symbol. A source already
        // matched can be reassigned when another source can pay its old symbol.
        let mut assigned = vec![None; sources.len()];
        for index in 0..self.symbols.len() {
            let mut visited = vec![false; sources.len()];
            if !self.assign(index, sources, &mut assigned, &mut visited) {
                return None;
            }
        }
        let mut generic = self.generic;
        Some(
            sources
                .iter()
                .zip(assigned)
                .filter_map(|(source, assigned)| {
                    if assigned.is_some() {
                        Some(source.id)
                    } else if generic > 0 {
                        generic -= 1;
                        Some(source.id)
                    } else {
                        None
                    }
                })
                .collect(),
        )
    }

    fn assign(
        &self,
        index: usize,
        sources: &[Source],
        assigned: &mut [Option<usize>],
        visited: &mut [bool],
    ) -> bool {
        for (at, source) in sources.iter().enumerate() {
            if visited[at] || source.colors & self.symbols[index] == 0 {
                continue;
            }
            visited[at] = true;
            if assigned[at].is_none_or(|old| self.assign(old, sources, assigned, visited)) {
                assigned[at] = Some(index);
                return true;
            }
        }
        false
    }
}

#[derive(Clone, Copy)]
pub(super) struct Source {
    pub id: ObjectId,
    pub colors: u8,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flexible_source_is_reassigned_to_pay_a_later_symbol() {
        let sources = [
            Source {
                id: ObjectId(1),
                colors: 0b00011,
            },
            Source {
                id: ObjectId(2),
                colors: 0b00001,
            },
            Source {
                id: ObjectId(3),
                colors: COLORLESS,
            },
        ];
        for cost in ["{1}{W}{U}", "{W/R}{U}{C}"] {
            assert_eq!(
                Cost::parse(cost).unwrap().pay(&sources),
                Some(vec![ObjectId(1), ObjectId(2), ObjectId(3)])
            );
        }
        assert!(Cost::parse("{U}{U}").unwrap().pay(&sources).is_none());
        assert!(Cost::parse("{C}{C}").unwrap().pay(&sources).is_none());
        assert_eq!(
            Cost::parse("{W/P}").unwrap().pay(&sources[1..]),
            Some(vec![ObjectId(2)])
        );
        assert!(Cost::parse("{X}").is_none());
    }
}

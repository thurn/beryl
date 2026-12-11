//! A small regular expression matcher for `[classify] test_path_regex`, so that the crate needs no
//! regular expression library. It knows literals, `.`, `\` escapes, `[...]` classes with ranges
//! and `^` negation, groups with `|`, the quantifiers `?`, `*` and `+`, and the anchors `^` and
//! `$`. [`Pattern::is_match`] finds a match anywhere in the text, by backtracking.

use crate::snapshot::SnapshotError;

#[derive(Clone, Debug, PartialEq)]
enum Node {
    Char(char),
    Any,
    Class {
        ranges: Vec<(char, char)>,
        negated: bool,
    },
    Start,
    End,
    /// Alternatives, each a sequence.
    Group(Vec<Vec<Node>>),
    Repeat {
        node: Box<Node>,
        min: u32,
        max: Option<u32>,
    },
}

/// A parsed pattern.
#[derive(Clone, Debug, PartialEq)]
pub struct Pattern {
    alternatives: Vec<Vec<Node>>,
}

impl Pattern {
    pub fn parse(text: &str) -> Result<Pattern, SnapshotError> {
        let chars: Vec<char> = text.chars().collect();
        let mut at = 0;
        let alternatives = alternatives(&chars, &mut at)?;
        if at != chars.len() {
            return Err(error(text, "unmatched `)`"));
        }
        Ok(Pattern { alternatives })
    }

    /// Whether the pattern matches some part of `text`.
    pub fn is_match(&self, text: &str) -> bool {
        let chars: Vec<char> = text.chars().collect();
        let whole = [Node::Group(self.alternatives.clone())];
        (0..=chars.len()).any(|start| sequence(&whole, &chars, start, &mut |_| true))
    }
}

fn error(text: &str, why: &str) -> SnapshotError {
    SnapshotError(format!("pattern {text:?}: {why}"))
}

fn alternatives(chars: &[char], at: &mut usize) -> Result<Vec<Vec<Node>>, SnapshotError> {
    let mut all = vec![Vec::new()];
    while let Some(&c) = chars.get(*at) {
        match c {
            ')' => break,
            '|' => {
                *at += 1;
                all.push(Vec::new());
            }
            _ => {
                let node = atom(chars, at)?;
                let node = quantified(chars, at, node);
                all.last_mut().expect("never empty").push(node);
            }
        }
    }
    Ok(all)
}

fn atom(chars: &[char], at: &mut usize) -> Result<Node, SnapshotError> {
    let text: String = chars.iter().collect();
    let c = chars[*at];
    *at += 1;
    Ok(match c {
        '.' => Node::Any,
        '^' => Node::Start,
        '$' => Node::End,
        '\\' => {
            let escaped = *chars
                .get(*at)
                .ok_or_else(|| error(&text, "trailing `\\`"))?;
            *at += 1;
            Node::Char(escaped)
        }
        '(' => {
            let inner = alternatives(chars, at)?;
            if chars.get(*at) != Some(&')') {
                return Err(error(&text, "unclosed `(`"));
            }
            *at += 1;
            Node::Group(inner)
        }
        '[' => class(chars, at).ok_or_else(|| error(&text, "unclosed `[`"))?,
        other => Node::Char(other),
    })
}

fn class(chars: &[char], at: &mut usize) -> Option<Node> {
    let negated = chars.get(*at) == Some(&'^');
    if negated {
        *at += 1;
    }
    let mut ranges = Vec::new();
    loop {
        let mut c = *chars.get(*at)?;
        *at += 1;
        if c == ']' && !ranges.is_empty() {
            return Some(Node::Class { ranges, negated });
        }
        if c == '\\' {
            c = *chars.get(*at)?;
            *at += 1;
        }
        if chars.get(*at) == Some(&'-') && chars.get(*at + 1).is_some_and(|&e| e != ']') {
            let end = chars[*at + 1];
            *at += 2;
            ranges.push((c, end));
        } else {
            ranges.push((c, c));
        }
    }
}

fn quantified(chars: &[char], at: &mut usize, node: Node) -> Node {
    let (min, max) = match chars.get(*at) {
        Some('?') => (0, Some(1)),
        Some('*') => (0, None),
        Some('+') => (1, None),
        _ => return node,
    };
    *at += 1;
    Node::Repeat {
        node: Box::new(node),
        min,
        max,
    }
}

/// Whether `nodes` match from `pos` in a way that `rest` accepts the position after.
fn sequence(
    nodes: &[Node],
    text: &[char],
    pos: usize,
    rest: &mut dyn FnMut(usize) -> bool,
) -> bool {
    let Some((first, after)) = nodes.split_first() else {
        return rest(pos);
    };
    match first {
        Node::Group(alternatives) => alternatives.iter().any(|alternative| {
            sequence(alternative, text, pos, &mut |p| {
                sequence(after, text, p, rest)
            })
        }),
        Node::Repeat { node, min, max } => repeat(node, (*min, *max), 0, text, pos, &mut |p| {
            sequence(after, text, p, rest)
        }),
        Node::Start => pos == 0 && sequence(after, text, pos, rest),
        Node::End => pos == text.len() && sequence(after, text, pos, rest),
        single => {
            text.get(pos).is_some_and(|&c| one(single, c)) && sequence(after, text, pos + 1, rest)
        }
    }
}

/// Greedy repetition: one more of `node` first, then what follows.
fn repeat(
    node: &Node,
    (min, max): (u32, Option<u32>),
    count: u32,
    text: &[char],
    pos: usize,
    rest: &mut dyn FnMut(usize) -> bool,
) -> bool {
    if max.is_none_or(|max| count < max)
        && sequence(std::slice::from_ref(node), text, pos, &mut |p| {
            p != pos && repeat(node, (min, max), count + 1, text, p, rest)
        })
    {
        return true;
    }
    count >= min && rest(pos)
}

fn one(node: &Node, c: char) -> bool {
    match node {
        Node::Char(want) => c == *want,
        Node::Any => c != '\n',
        Node::Class { ranges, negated } => {
            ranges.iter().any(|&(lo, hi)| (lo..=hi).contains(&c)) != *negated
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::Pattern;

    const TESTS: &str = r"(^|/)tests?(/|\.rs$)|_tests?\.(rs|py)$|/fixtures?/|/goldens?/";

    #[test]
    fn the_baseline_test_pattern_finds_test_files_only() {
        let p = Pattern::parse(TESTS).unwrap();
        for path in [
            "engine/crates/x/tests/all.rs",
            "tests/a.py",
            "engine/src/test.rs",
            "engine/src/foo_tests.rs",
            "tools/vl/bar_test.py",
            "data/fixtures/board.json",
            "client/goldens/a.png",
        ] {
            assert!(p.is_match(path), "{path}");
        }
        for path in [
            "engine/src/contests.rs",
            "engine/src/testing.rs",
            "client/src/test_helpers.rs",
            "data/efficiency-changes.json",
            "engine/src/foo_tests.rsx",
        ] {
            assert!(!p.is_match(path), "{path}");
        }
    }

    #[test]
    fn classes_quantifiers_and_anchors() {
        let p = Pattern::parse("^a[0-9]+b?$").unwrap();
        assert!(p.is_match("a12"));
        assert!(p.is_match("a1b"));
        assert!(!p.is_match("ab"));
        assert!(!p.is_match("xa1"));
        let p = Pattern::parse("[^a-c]x*").unwrap();
        assert!(p.is_match("ax"));
        assert!(!p.is_match("abc"));
        assert!(Pattern::parse("(a").is_err());
        assert!(Pattern::parse("a)").is_err());
    }
}

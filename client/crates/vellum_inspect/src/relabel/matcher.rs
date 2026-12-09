//! Finds the messages whose English formatting is a given text, with the arguments that format
//! to it. Each candidate comes from matching the text against a message's shapes, and is kept
//! only if `Words` formats it to the text character for character.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use vellum_messages::{Arg, ArgName, Msg};
use vellum_words::Words;

use super::patterns::{self, Hole, Message, Piece, Shape};

/// More ways to split one text between a shape's holes than any real text needs.
const SPLIT_LIMIT: usize = 64;
/// More combinations of argument values than any real message needs.
const COMBINATION_LIMIT: usize = 64;

/// A message that formats to a text, with what ranks it against the others that do.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub msg: Msg,
    /// The message's own text is only spaces and punctuation, and an argument is plain text,
    /// as `{ $card }: { $cost }` with a card's name: such a message fits nearly any text, so
    /// it is taken only for a field of its id's area, and never as another message's argument.
    pub loose: bool,
    /// How many letters and digits the message's own text has: more means a closer fit.
    pub letters: usize,
    /// The text its first variable took, by which a composition such as `{ $card }: { $cost }`
    /// is told from `{ $first }, { $rest }` on a card's ability: a card's name holds no mana
    /// symbol, and the longest name that fits is the card's whole name.
    pub first: String,
}

impl Candidate {
    /// Whether the message only adds punctuation around one other message, as a log line's
    /// `{ $text }.` does: such a message is taken only as the outermost one, never nested.
    #[must_use]
    pub fn wraps(&self) -> bool {
        self.letters == 0 && matches!(&self.msg, Msg::Id(_, args) if args.len() == 1)
    }

    /// How many arguments, nested ones included, are plain text: fewer means more of the text
    /// is known wording.
    #[must_use]
    pub fn texts(&self) -> usize {
        fn count(msg: &Msg) -> usize {
            match msg {
                Msg::Literal(_) => 1,
                Msg::Id(_, args) => args
                    .iter()
                    .map(|(_, arg)| match arg {
                        Arg::Text(_) => 1,
                        Arg::Number(_) => 0,
                        Arg::Msg(nested) => count(nested),
                    })
                    .sum(),
            }
        }
        count(&self.msg)
    }
}

/// The English messages, ready to match texts against.
pub struct Matcher {
    words: Words,
    messages: Vec<Message>,
    /// The messages that take no variables, by their formatted text.
    exact: HashMap<String, Vec<usize>>,
    found: RefCell<HashMap<String, Vec<Candidate>>>,
    /// The texts being matched, so that a text is never matched again as its own argument.
    open: RefCell<HashSet<String>>,
}

impl Matcher {
    /// The matcher of the English files compiled into `vellum_words`.
    #[must_use]
    pub fn english() -> Self {
        let words = Words::english();
        let messages = patterns::english(&words);
        let mut exact: HashMap<String, Vec<usize>> = HashMap::new();
        for (index, message) in messages.iter().enumerate() {
            let fixed = message.shapes.iter().all(|shape| {
                shape
                    .pieces
                    .iter()
                    .all(|piece| matches!(piece, Piece::Text(_)))
                    && shape.selected.is_empty()
            });
            if fixed {
                exact
                    .entry(words.format(&Msg::Id(message.id, Vec::new())))
                    .or_default()
                    .push(index);
            }
        }
        Self {
            words,
            messages,
            exact,
            found: RefCell::default(),
            open: RefCell::default(),
        }
    }

    /// The formatter the matcher checks candidates with.
    #[must_use]
    pub fn words(&self) -> &Words {
        &self.words
    }

    /// Every message, with its arguments, that formats to `text`. A message with client
    /// variables whose text still holds their holes (`Submit {picked}`) formats to `text` once
    /// the client adds them.
    pub fn messages(&self, text: &str) -> Vec<Candidate> {
        if text.trim().is_empty() {
            return Vec::new();
        }
        if let Some(found) = self.found.borrow().get(text) {
            return found.clone();
        }
        if !self.open.borrow_mut().insert(text.to_owned()) {
            return Vec::new();
        }
        let mut found: Vec<Candidate> = self.templates(text);
        for &index in self.exact.get(text).into_iter().flatten() {
            found.push(Candidate {
                msg: Msg::Id(self.messages[index].id, Vec::new()),
                loose: false,
                letters: letters(text),
                first: String::new(),
            });
        }
        for message in &self.messages {
            let seen =
                |candidate: &Candidate| matches!(candidate.msg, Msg::Id(id, _) if id == message.id);
            if found.iter().any(seen) {
                continue;
            }
            if let Some(candidate) = self.match_message(message, text) {
                found.push(candidate);
            }
        }
        self.open.borrow_mut().remove(text);
        self.found
            .borrow_mut()
            .insert(text.to_owned(), found.clone());
        found
    }

    /// The messages that take only client variables and format as `text` would once the client
    /// filled its holes: the old client wrote `{picked}` and `{of}` as the counts and `{s}` as
    /// `s` unless one is picked, as in `{picked} Blocker{s}`. A message fits when it formats
    /// as the filled text for every count tried.
    fn templates(&self, text: &str) -> Vec<Candidate> {
        if !["{picked}", "{of}", "{s}"]
            .iter()
            .any(|hole| text.contains(hole))
        {
            return Vec::new();
        }
        let Some(picked) = ArgName::parse("picked") else {
            return Vec::new();
        };
        // No message may use `of`, so it has no name to give.
        let of = ArgName::parse("of");
        let counts = [(0, 1), (1, 1), (2, 3), (3, 3), (5, 7)];
        let mut out = Vec::new();
        for message in &self.messages {
            if message.client.is_empty() || !only_client(message) {
                continue;
            }
            let msg = Msg::Id(message.id, Vec::new());
            let fits = counts.iter().all(|&(n, m)| {
                let filled = text
                    .replace("{picked}", &n.to_string())
                    .replace("{of}", &m.to_string())
                    .replace("{s}", if n == 1 { "" } else { "s" });
                let mut extra = vec![(picked, Arg::Number(n))];
                extra.extend(of.map(|of| (of, Arg::Number(m))));
                self.words.format_with(&msg, &extra) == filled
            });
            if fits {
                out.push(Candidate {
                    msg,
                    loose: false,
                    letters: letters(text),
                    first: String::new(),
                });
            }
        }
        out
    }

    /// The first way `message` formats to `text`, if there is one.
    fn match_message(&self, message: &Message, text: &str) -> Option<Candidate> {
        for shape in &message.shapes {
            if !shape.has_text() && shape.pieces.len() < 2 && !has_function(shape) {
                continue;
            }
            let own = shape_letters(shape);
            // `{ $first }{ $rest }` with no text between fits any text split anywhere.
            let joiner = !shape.has_text() && !has_function(shape);
            if shape
                .pieces
                .iter()
                .all(|piece| matches!(piece, Piece::Text(_)))
            {
                // Fixed text with a select: only the selector's value is unknown.
                if !shape_text_is(shape, text) {
                    continue;
                }
            }
            let mut splits = Vec::new();
            split(&shape.pieces, text, &mut Vec::new(), &mut splits);
            for captures in splits {
                let Some(msg) = self.try_split(message, shape, &captures, text) else {
                    continue;
                };
                let texts = Candidate {
                    msg: msg.clone(),
                    loose: false,
                    letters: 0,
                    first: String::new(),
                }
                .texts();
                let loose = own == 0 && !has_function(shape) && texts > 0;
                if joiner && texts > 0 {
                    continue;
                }
                return Some(Candidate {
                    msg,
                    loose,
                    letters: own,
                    first: captures
                        .first()
                        .map_or_else(String::new, |(_, part)| (*part).to_owned()),
                });
            }
        }
        None
    }

    /// Builds arguments from the text each hole took, and returns the message if they format
    /// to `text`.
    fn try_split(
        &self,
        message: &Message,
        shape: &Shape,
        captures: &[(&Hole, &str)],
        text: &str,
    ) -> Option<Msg> {
        // The candidate values of each variable, in the order the message first uses them.
        let mut values: Vec<(String, Vec<Arg>)> = Vec::new();
        let mut taken: HashMap<String, String> = HashMap::new();
        for &(hole, captured) in captures {
            for (var, raw) in hole_values(hole, captured)? {
                if let Some(seen) = taken.get(&var) {
                    if *seen != raw {
                        return None;
                    }
                    continue;
                }
                taken.insert(var.clone(), raw.clone());
                let numeric = matches!(hole, Hole::Number(_))
                    || shape.selected.iter().any(|(selector, _)| *selector == var);
                values.push((var, self.arg_values(&raw, numeric, message.id.as_str())));
            }
        }
        for (selector, key) in &shape.selected {
            if taken.contains_key(selector) || values.iter().any(|(var, _)| var == selector) {
                continue;
            }
            values.push((selector.clone(), selector_values(key)));
        }
        let mut combination = Vec::new();
        let mut tried = 0;
        self.combine(message, &values, &mut combination, &mut tried, text)
    }

    fn combine(
        &self,
        message: &Message,
        values: &[(String, Vec<Arg>)],
        combination: &mut Vec<(String, Arg)>,
        tried: &mut usize,
        text: &str,
    ) -> Option<Msg> {
        if *tried >= COMBINATION_LIMIT {
            return None;
        }
        let Some(((var, options), rest)) = values.split_first() else {
            *tried += 1;
            return self.check(message, combination, text);
        };
        for option in options {
            combination.push((var.clone(), option.clone()));
            let found = self.combine(message, rest, combination, tried, text);
            combination.pop();
            if found.is_some() {
                return found;
            }
        }
        None
    }

    /// The message with these arguments, if it formats to `text` and no single argument is
    /// the whole text (which would make any text a message).
    fn check(&self, message: &Message, args: &[(String, Arg)], text: &str) -> Option<Msg> {
        let mut own = Vec::new();
        let mut extra = Vec::new();
        for (var, arg) in args {
            let name = ArgName::parse(var)?;
            // A client variable whose hole the recorded text kept is added by the client.
            if message.client.contains(var) && *arg == Arg::Text(format!("{{{var}}}")) {
                extra.push((name, arg.clone()));
                continue;
            }
            let whole = match arg {
                Arg::Text(value) => value == text,
                Arg::Number(number) => number.to_string() == text,
                Arg::Msg(nested) => self.words.format(nested) == text,
            };
            if whole {
                return None;
            }
            own.push((name, arg.clone()));
        }
        own.sort_by_key(|(name, _)| name.as_str());
        let msg = Msg::Id(message.id, own);
        (self.words.format_with(&msg, &extra) == text).then_some(msg)
    }

    /// The values a variable of the message `outer` that took `raw` may have: a number if it
    /// looks like one, then each message it is the text of, then the text itself.
    fn arg_values(&self, raw: &str, numeric: bool, outer: &str) -> Vec<Arg> {
        let mut out = Vec::new();
        if let Some(number) = parse_number(raw) {
            out.push(Arg::Number(number));
        }
        if numeric && out.is_empty() {
            return out;
        }
        let mut nested: Vec<Candidate> = self
            .messages(raw)
            .into_iter()
            .filter(|candidate| !candidate.loose || same_area(&candidate.msg, outer))
            .filter(|candidate| !candidate.wraps())
            .collect();
        nested.sort_by_key(|candidate| (!same_area(&candidate.msg, outer), rank(candidate)));
        for candidate in nested {
            out.push(Arg::Msg(Box::new(candidate.msg)));
        }
        out.push(Arg::Text(raw.to_owned()));
        out
    }
}

/// The order to prefer messages that fit the same text, field aside: fewest arguments that are
/// plain text, most text of the message's own, a first part with no mana symbol and then the
/// longest, the fewest arguments, and the shortest id, which names the most general message.
#[must_use]
pub fn rank(
    candidate: &Candidate,
) -> (
    usize,
    std::cmp::Reverse<usize>,
    bool,
    std::cmp::Reverse<usize>,
    usize,
    usize,
) {
    let (args, id) = match &candidate.msg {
        Msg::Id(id, args) => (args.len(), id.as_str().len()),
        Msg::Literal(_) => (usize::MAX, usize::MAX),
    };
    (
        candidate.texts(),
        std::cmp::Reverse(candidate.letters),
        candidate.first.contains('{'),
        std::cmp::Reverse(candidate.first.len()),
        args,
        id,
    )
}

/// Whether `msg`'s id is in the same area as the id `outer`, by their first two words
/// (`prompt-candidate-`), so that a loose composition may nest in another of its kind.
fn same_area(msg: &Msg, outer: &str) -> bool {
    let area = |id: &str| id.splitn(3, '-').take(2).collect::<Vec<_>>().join("-");
    matches!(msg, Msg::Id(id, _) if area(id.as_str()) == area(outer))
}

/// Whether every variable `message` uses is one the client adds.
fn only_client(message: &Message) -> bool {
    message.shapes.iter().all(|shape| {
        let vars = shape.pieces.iter().flat_map(|piece| match piece {
            Piece::Hole(Hole::Var(var) | Hole::Number(var) | Hole::Possessive(var)) => {
                vec![var.clone()]
            }
            Piece::Hole(Hole::List(vars)) => vars.clone(),
            Piece::Hole(Hole::Any) => vec![String::new()],
            Piece::Text(_) => Vec::new(),
        });
        vars.chain(shape.selected.iter().map(|(var, _)| var.clone()))
            .all(|var| message.client.contains(&var))
    })
}

fn letters(text: &str) -> usize {
    text.chars().filter(|c| c.is_alphanumeric()).count()
}

fn shape_letters(shape: &Shape) -> usize {
    shape
        .pieces
        .iter()
        .map(|piece| match piece {
            Piece::Text(text) => letters(text),
            Piece::Hole(_) => 0,
        })
        .sum()
}

fn has_function(shape: &Shape) -> bool {
    shape.pieces.iter().any(|piece| {
        matches!(
            piece,
            Piece::Hole(Hole::Possessive(_) | Hole::List(_) | Hole::Number(_))
        )
    })
}

fn shape_text_is(shape: &Shape, text: &str) -> bool {
    let mut joined = String::new();
    for piece in &shape.pieces {
        if let Piece::Text(part) = piece {
            joined.push_str(part);
        }
    }
    joined == text
}

/// Every way to give each hole of `pieces` a part of `text`, up to `SPLIT_LIMIT`.
fn split<'p, 't>(
    pieces: &'p [Piece],
    text: &'t str,
    captures: &mut Vec<(&'p Hole, &'t str)>,
    out: &mut Vec<Vec<(&'p Hole, &'t str)>>,
) {
    if out.len() >= SPLIT_LIMIT {
        return;
    }
    let Some((first, rest)) = pieces.split_first() else {
        if text.is_empty() {
            out.push(captures.clone());
        }
        return;
    };
    match first {
        Piece::Text(literal) => {
            if let Some(after) = text.strip_prefix(literal.as_str()) {
                split(rest, after, captures, out);
            }
        }
        Piece::Hole(hole) => {
            // The hole takes the shortest part first. A hole followed by text ends where that
            // text begins; a hole at the end takes the rest.
            let ends: Vec<usize> = match rest.first() {
                None => vec![text.len()],
                Some(Piece::Text(next)) => text
                    .match_indices(next.as_str())
                    .map(|(at, _)| at)
                    .collect(),
                Some(Piece::Hole(_)) => text
                    .char_indices()
                    .map(|(at, _)| at)
                    .chain([text.len()])
                    .collect(),
            };
            for end in ends {
                captures.push((hole, &text[..end]));
                split(rest, &text[end..], captures, out);
                captures.pop();
            }
        }
    }
}

/// The variables a hole sets from the text it took, each with its value as text.
fn hole_values(hole: &Hole, captured: &str) -> Option<Vec<(String, String)>> {
    Some(match hole {
        Hole::Var(var) => vec![(var.clone(), captured.to_owned())],
        Hole::Number(var) => vec![(var.clone(), captured.replace(',', ""))],
        Hole::Possessive(var) => {
            let owner = ["'s", "’s", "'", "’"]
                .iter()
                .find_map(|suffix| captured.strip_suffix(suffix))?;
            vec![(var.clone(), owner.to_owned())]
        }
        Hole::List(vars) => {
            let items = list_items(captured);
            if items.len() > vars.len() {
                return None;
            }
            vars.iter()
                .enumerate()
                .map(|(index, var)| (var.clone(), items.get(index).cloned().unwrap_or_default()))
                .collect()
        }
        Hole::Any => Vec::new(),
    })
}

/// The items of an English list: `a`, `a and b`, `a, b and c` or the same with `or`.
fn list_items(text: &str) -> Vec<String> {
    for joiner in [" and ", " or "] {
        if let Some((head, last)) = text.rsplit_once(joiner) {
            let mut items: Vec<String> = head
                .trim_end_matches(',')
                .split(", ")
                .map(str::to_owned)
                .collect();
            items.push(last.to_owned());
            return items;
        }
    }
    vec![text.to_owned()]
}

/// The values a selector that set no hole may have had, to choose the variant `key`.
fn selector_values(key: &str) -> Vec<Arg> {
    if let Ok(number) = key.parse::<i64>() {
        return vec![Arg::Number(number)];
    }
    match key {
        "zero" => vec![Arg::Number(0)],
        "one" => vec![Arg::Number(1)],
        "two" => vec![Arg::Number(2)],
        "few" | "many" | "other" => vec![Arg::Number(2), Arg::Number(0), Arg::Number(5)],
        _ => vec![Arg::Text(key.to_owned())],
    }
}

/// A whole number as a message would write it: digits, maybe with a minus sign.
fn parse_number(text: &str) -> Option<i64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if digits.len() > 1 && digits.starts_with('0') {
        return None;
    }
    text.parse().ok()
}

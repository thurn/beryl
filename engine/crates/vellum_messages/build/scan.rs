//! Reads the English Fluent files far enough to generate the message ids: each message's id,
//! its attributes, the `$variables` each uses, which variables select a plural, and which other
//! messages each refers to with `{ message-id }`. It is not a Fluent parser: the formatter crate
//! parses the files properly, and this scanner only needs what the generated Rust names.

use std::collections::BTreeMap;

/// One Fluent message: its value and attributes, and the variables declared above it with
/// `# client: picked, of`, which the client adds when it formats instead of the constructor.
#[derive(Debug, Default)]
pub struct Message {
    pub id: String,
    pub client: Vec<String>,
    pub value: Option<Pattern>,
    pub attributes: Vec<(String, Pattern)>,
}

/// What one pattern (a message's value or one attribute) uses.
#[derive(Debug, Default)]
pub struct Pattern {
    /// Variables in order of first use.
    pub vars: Vec<String>,
    /// Variables that select a variant (`{ $count -> ... }`), which are numbers.
    pub selectors: Vec<String>,
    /// Referenced messages, as `id` or `id.attribute`.
    pub refs: Vec<String>,
}

/// One id the generator writes: a message's value (`id`) or one attribute (`id.attribute`),
/// with the variables its constructor takes, each marked `true` when it is a number.
#[derive(Debug)]
pub struct Constructor {
    pub key: String,
    pub params: Vec<(String, bool)>,
}

/// A message being read, with its value text and its attributes' names and texts.
type Entry = (Message, String, Vec<(String, String)>);

/// Scans one file's text. `file` names it in errors.
pub fn scan(file: &str, text: &str) -> Result<Vec<Message>, String> {
    // Each entry is a message with its value text and attribute texts, scanned once it ends.
    let mut entries: Vec<Entry> = Vec::new();
    let mut comments: Vec<String> = Vec::new();
    let mut open = false;
    for (number, line) in text.lines().enumerate() {
        let at = || format!("{file}:{}", number + 1);
        if line.starts_with('#') {
            open = false;
            comments.push(line.to_owned());
        } else if line.trim().is_empty() {
            comments.clear();
            if let Some(entry) = entries.last_mut().filter(|_| open) {
                push_line(entry, "");
            }
        } else if line.starts_with([' ', '\t']) {
            let Some(entry) = entries.last_mut().filter(|_| open) else {
                return Err(format!("{}: an indented line belongs to no message", at()));
            };
            let trimmed = line.trim_start();
            match trimmed
                .strip_prefix('.')
                .and_then(|rest| rest.split_once('='))
            {
                Some((name, rest)) if is_ident(name.trim()) => {
                    entry.2.push((name.trim().to_owned(), rest.to_owned()));
                }
                _ => push_line(entry, trimmed),
            }
        } else {
            let Some((id, rest)) = line.split_once('=') else {
                return Err(format!("{}: expected `id = text`", at()));
            };
            let id = id.trim();
            // A term (`-brand = ...`) is private to the files and has no id of its own.
            open = !id.starts_with('-');
            if !open {
                continue;
            }
            if !is_ident(id) {
                return Err(format!("{}: `{id}` is not a Fluent identifier", at()));
            }
            let client = comments
                .iter()
                .filter_map(|comment| comment.strip_prefix("# client:"))
                .flat_map(|names| names.split(','))
                .map(|name| name.trim().trim_start_matches('$').to_owned())
                .filter(|name| !name.is_empty())
                .collect();
            let message = Message {
                id: id.to_owned(),
                client,
                ..Message::default()
            };
            entries.push((message, rest.to_owned(), Vec::new()));
        }
        if !line.starts_with('#') {
            comments.clear();
        }
    }
    entries
        .into_iter()
        .map(|(mut message, value, attributes)| {
            let at = |part: &str| format!("{file}: `{}{part}`", message.id);
            if !value.trim().is_empty() {
                message.value =
                    Some(pattern(&value).map_err(|error| format!("{}: {error}", at("")))?);
            }
            for (name, text) in attributes {
                let scanned = pattern(&text).map_err(|error| format!("{}: {error}", at(&name)))?;
                message.attributes.push((name, scanned));
            }
            Ok(message)
        })
        .collect()
}

/// Works out each id's constructor from every file's messages, or says which message uses a
/// variable that nobody supplies, refers to a message that does not exist, or declares a client
/// variable that it never uses.
pub fn constructors(messages: &[Message]) -> Result<Vec<Constructor>, String> {
    let mut by_key: BTreeMap<String, (&Message, &Pattern)> = BTreeMap::new();
    for message in messages {
        let parts = message
            .value
            .iter()
            .map(|value| (message.id.clone(), value));
        let attributes = message
            .attributes
            .iter()
            .map(|(name, attribute)| (format!("{}.{name}", message.id), attribute));
        for (key, pattern) in parts.chain(attributes) {
            if by_key.insert(key.clone(), (message, pattern)).is_some() {
                return Err(format!("`{key}` is defined twice"));
            }
        }
    }
    let mut out = Vec::new();
    for message in messages {
        let mut used = Vec::new();
        let keys = message.value.iter().map(|_| message.id.clone()).chain(
            message
                .attributes
                .iter()
                .map(|(name, _)| format!("{}.{name}", message.id)),
        );
        for key in keys {
            let mut vars = Vec::new();
            resolve(&by_key, &key, &mut vars, &mut Vec::new())?;
            used.extend(vars.iter().map(|(name, _, _)| name.clone()));
            let mut params = Vec::new();
            for (name, numeric, owner) in vars {
                if message.client.contains(&name) {
                    continue;
                }
                if owner != message.id && by_key[&owner].0.client.contains(&name) {
                    return Err(format!(
                        "`{key}` uses `${name}` through `{{ {owner} }}`, where only the client \
                         supplies it, so no caller of `{key}`'s constructor can: declare it with \
                         `# client: {name}` above `{}`",
                        message.id
                    ));
                }
                params.push((name, numeric));
            }
            out.push(Constructor { key, params });
        }
        if let Some(name) = message.client.iter().find(|name| !used.contains(name)) {
            return Err(format!(
                "`{}` declares the client variable `${name}`, which it does not use",
                message.id
            ));
        }
    }
    Ok(out)
}

/// Adds the variables `key` uses, directly or through the messages it refers to, to `vars` as
/// (name, selects a plural, key of the message that uses it).
fn resolve(
    by_key: &BTreeMap<String, (&Message, &Pattern)>,
    key: &str,
    vars: &mut Vec<(String, bool, String)>,
    path: &mut Vec<String>,
) -> Result<(), String> {
    let Some((_, pattern)) = by_key.get(key) else {
        let from = path
            .last()
            .map_or(String::new(), |from| format!("`{from}` refers to "));
        return Err(format!("{from}`{key}`, which no file defines"));
    };
    if path.iter().any(|seen| seen == key) {
        return Err(format!(
            "`{key}` refers to itself through {}",
            path.join(", ")
        ));
    }
    for name in &pattern.vars {
        let numeric = pattern.selectors.contains(name);
        match vars.iter_mut().find(|(seen, _, _)| seen == name) {
            Some(seen) => seen.1 |= numeric,
            None => vars.push((name.clone(), numeric, key.to_owned())),
        }
    }
    path.push(key.to_owned());
    for target in &pattern.refs {
        resolve(by_key, target, vars, path)?;
    }
    path.pop();
    Ok(())
}

fn push_line(entry: &mut Entry, line: &str) {
    let text = entry.2.last_mut().map_or(&mut entry.1, |(_, text)| text);
    text.push('\n');
    text.push_str(line);
}

fn is_ident(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Scans one pattern's text: plain text with `{ placeables }` in it.
fn pattern(text: &str) -> Result<Pattern, String> {
    let mut cursor = Cursor {
        chars: text.chars().collect(),
        at: 0,
    };
    let mut out = Pattern::default();
    cursor.text(&mut out, false)?;
    Ok(out)
}

struct Cursor {
    chars: Vec<char>,
    at: usize,
}

impl Cursor {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn next(&mut self) -> Option<char> {
        let next = self.peek();
        self.at += 1;
        next
    }

    fn skip_space(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.at += 1;
        }
    }

    fn ident(&mut self) -> String {
        let start = self.at;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            self.at += 1;
        }
        self.chars[start..self.at].iter().collect()
    }

    /// Text up to the end, or, in a variant, up to the select's `}` or the next variant key.
    fn text(&mut self, out: &mut Pattern, variant: bool) -> Result<(), String> {
        let mut line_start = true;
        while let Some(c) = self.peek() {
            match c {
                '}' if variant => return Ok(()),
                '[' | '*' if variant && line_start => return Ok(()),
                '{' => {
                    self.at += 1;
                    self.placeable(out)?;
                }
                '\n' => line_start = true,
                c if c.is_whitespace() => {}
                _ => line_start = false,
            }
            if c != '{' {
                self.at += 1;
            }
            if c == '{' || c == '}' {
                line_start = false;
            }
        }
        if variant {
            Err("a select has no closing `}`".into())
        } else {
            Ok(())
        }
    }

    /// One placeable, after its `{`, through its `}`.
    fn placeable(&mut self, out: &mut Pattern) -> Result<(), String> {
        let mut last_var = None;
        loop {
            self.skip_space();
            match self.next().ok_or("a placeable has no closing `}`")? {
                '}' => return Ok(()),
                '{' => self.placeable(out)?,
                '"' => loop {
                    match self.next().ok_or("a string has no closing `\"`")? {
                        '\\' => self.at += 1,
                        '"' => break,
                        _ => {}
                    }
                },
                '$' => {
                    let name = self.ident();
                    if !out.vars.contains(&name) {
                        out.vars.push(name.clone());
                    }
                    last_var = Some(name);
                }
                '-' if self.peek() == Some('>') => {
                    self.at += 1;
                    if let Some(name) = last_var.take().filter(|name| !out.selectors.contains(name))
                    {
                        out.selectors.push(name);
                    }
                    return self.variants(out);
                }
                // A term reference (`-brand`) or a negative number.
                '-' => {
                    self.ident();
                }
                c if c.is_ascii_alphabetic() => {
                    self.at -= 1;
                    let mut name = self.ident();
                    if self.peek() == Some('.') {
                        self.at += 1;
                        name = format!("{name}.{}", self.ident());
                    }
                    self.skip_space();
                    // A function (`NUMBER(...)`) or a named argument (`style: "percent"`).
                    if !matches!(self.peek(), Some('(' | ':')) && !out.refs.contains(&name) {
                        out.refs.push(name);
                    }
                }
                _ => {}
            }
        }
    }

    /// The variants of a select, after its `->`, through its `}`.
    fn variants(&mut self, out: &mut Pattern) -> Result<(), String> {
        loop {
            self.skip_space();
            match self.next().ok_or("a select has no closing `}`")? {
                '}' => return Ok(()),
                '*' => {}
                '[' => {
                    while self.next().ok_or("a variant key has no closing `]`")? != ']' {}
                    self.text(out, true)?;
                }
                c => return Err(format!("expected a variant key, found `{c}`")),
            }
        }
    }
}

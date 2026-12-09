//! The shapes of the English messages, read from the Fluent files' syntax tree: for each message
//! and attribute, one shape per combination of select-expression variants, as a list of literal
//! texts and holes where a variable's value goes.

use fluent_syntax::ast::{Expression, InlineExpression, Pattern, PatternElement, VariantKey};
use vellum_messages::MessageId;
use vellum_words::Words;

/// More shapes than any one message has: a message whose selects multiply past it is matched
/// by its first shapes only.
const SHAPE_LIMIT: usize = 256;

/// One message or attribute, with every shape its text can take.
pub(super) struct Message {
    pub id: MessageId,
    /// The variables the client adds when it formats (`# client: picked, of` above the
    /// message), which a rewritten message leaves out of its arguments.
    pub client: Vec<String>,
    pub shapes: Vec<Shape>,
}

/// The text of one combination of variants.
#[derive(Clone, Default)]
pub(super) struct Shape {
    pub pieces: Vec<Piece>,
    /// The variant each select took: its selector variable and the variant's key.
    pub selected: Vec<(String, String)>,
}

impl Shape {
    /// Whether the shape has text of its own, beyond the values of its variables.
    pub fn has_text(&self) -> bool {
        self.pieces
            .iter()
            .any(|piece| matches!(piece, Piece::Text(text) if !text.is_empty()))
    }
}

#[derive(Clone)]
pub(super) enum Piece {
    Text(String),
    Hole(Hole),
}

/// Where text that depends on the arguments goes.
#[derive(Clone)]
pub(super) enum Hole {
    /// A variable's value, as itself.
    Var(String),
    /// `NUMBER($var)`: a number with grouping separators.
    Number(String),
    /// `POSSESSIVE($var)`: the value with `'s` after it in English.
    Possessive(String),
    /// `LIST($a, $b, ...)`: the non-empty values joined as a list.
    List(Vec<String>),
    /// Text the matcher cannot tie to one variable, such as a reference to a message that
    /// takes variables. Formatting the candidate decides whether it fits.
    Any,
}

/// Every message and attribute in the English files.
pub(super) fn english(words: &Words) -> Vec<Message> {
    let mut messages = Vec::new();
    for (file, source) in Words::english_sources() {
        let resource = fluent_syntax::parser::parse(source)
            .unwrap_or_else(|(_, errors)| panic!("{file} is not valid Fluent: {errors:?}"));
        for entry in resource.body {
            let fluent_syntax::ast::Entry::Message(message) = entry else {
                continue;
            };
            let client: Vec<String> = message
                .comment
                .iter()
                .flat_map(|comment| &comment.content)
                .filter_map(|line| line.trim().strip_prefix("client:"))
                .flat_map(|names| names.split(','))
                .map(|name| name.trim().trim_start_matches('$').to_owned())
                .filter(|name| !name.is_empty())
                .collect();
            let name = message.id.name;
            let parts =
                message
                    .value
                    .as_ref()
                    .map(|value| (name.to_owned(), value))
                    .into_iter()
                    .chain(message.attributes.iter().map(|attribute| {
                        (format!("{name}.{}", attribute.id.name), &attribute.value)
                    }));
            for (key, pattern) in parts {
                let Some(id) = MessageId::parse(&key) else {
                    continue;
                };
                messages.push(Message {
                    id,
                    client: client.clone(),
                    shapes: shapes(words, pattern),
                });
            }
        }
    }
    messages
}

fn shapes(words: &Words, pattern: &Pattern<&str>) -> Vec<Shape> {
    let mut out = vec![Shape::default()];
    for element in &pattern.elements {
        match element {
            PatternElement::TextElement { value } => {
                for shape in &mut out {
                    push_text(shape, value);
                }
            }
            PatternElement::Placeable { expression } => {
                let options = expression_shapes(words, expression);
                out = product(&out, &options);
            }
        }
    }
    out
}

fn product(left: &[Shape], right: &[Shape]) -> Vec<Shape> {
    let mut out = Vec::new();
    for a in left {
        for b in right {
            if out.len() >= SHAPE_LIMIT {
                return out;
            }
            let mut shape = a.clone();
            for piece in &b.pieces {
                match piece {
                    Piece::Text(text) => push_text(&mut shape, text),
                    Piece::Hole(hole) => shape.pieces.push(Piece::Hole(hole.clone())),
                }
            }
            shape.selected.extend(b.selected.iter().cloned());
            out.push(shape);
        }
    }
    out
}

fn push_text(shape: &mut Shape, text: &str) {
    if let Some(Piece::Text(last)) = shape.pieces.last_mut() {
        last.push_str(text);
    } else {
        shape.pieces.push(Piece::Text(text.to_owned()));
    }
}

fn expression_shapes(words: &Words, expression: &Expression<&str>) -> Vec<Shape> {
    match expression {
        Expression::Inline(inline) => vec![inline_shape(words, inline)],
        Expression::Select { selector, variants } => {
            let selector = variable_in(selector);
            let mut out = Vec::new();
            for variant in variants {
                let key = match variant.key {
                    VariantKey::Identifier { name } | VariantKey::NumberLiteral { value: name } => {
                        name.to_owned()
                    }
                };
                for mut shape in shapes(words, &variant.value) {
                    if let Some(selector) = &selector {
                        shape.selected.insert(0, (selector.clone(), key.clone()));
                    }
                    out.push(shape);
                }
            }
            out
        }
    }
}

fn inline_shape(words: &Words, inline: &InlineExpression<&str>) -> Shape {
    let piece = match inline {
        InlineExpression::StringLiteral { value } => {
            Piece::Text(fluent_syntax::unicode::unescape_unicode_to_string(value).into_owned())
        }
        InlineExpression::NumberLiteral { value } => Piece::Text((*value).to_owned()),
        InlineExpression::VariableReference { id } => Piece::Hole(Hole::Var(id.name.to_owned())),
        InlineExpression::FunctionReference { id, arguments } => {
            let vars: Vec<String> = arguments
                .positional
                .iter()
                .filter_map(|argument| match argument {
                    InlineExpression::VariableReference { id } => Some(id.name.to_owned()),
                    _ => None,
                })
                .collect();
            Piece::Hole(match (id.name, vars.as_slice()) {
                ("NUMBER", [var]) => Hole::Number(var.clone()),
                ("POSSESSIVE", [var]) => Hole::Possessive(var.clone()),
                ("LIST", [_, ..]) => Hole::List(vars),
                _ => Hole::Any,
            })
        }
        InlineExpression::MessageReference { id, attribute } => {
            let key = match attribute {
                Some(attribute) => format!("{}.{}", id.name, attribute.name),
                None => id.name.to_owned(),
            };
            // A referenced message is its own text where it takes no variables.
            match MessageId::parse(&key) {
                Some(id) => {
                    let text = words.format(&vellum_messages::Msg::Id(id, Vec::new()));
                    if text.contains('{') {
                        Piece::Hole(Hole::Any)
                    } else {
                        Piece::Text(text)
                    }
                }
                None => Piece::Hole(Hole::Any),
            }
        }
        InlineExpression::TermReference { .. } => Piece::Hole(Hole::Any),
        InlineExpression::Placeable { expression } => {
            return expression_shapes(words, expression)
                .into_iter()
                .next()
                .unwrap_or_default();
        }
    };
    Shape {
        pieces: vec![piece],
        selected: Vec::new(),
    }
}

/// The variable a selector reads, as in `{ $count -> ... }` or `{ NUMBER($count) -> ... }`.
fn variable_in(inline: &InlineExpression<&str>) -> Option<String> {
    match inline {
        InlineExpression::VariableReference { id } => Some(id.name.to_owned()),
        InlineExpression::FunctionReference { arguments, .. } => {
            arguments.positional.iter().find_map(variable_in)
        }
        _ => None,
    }
}

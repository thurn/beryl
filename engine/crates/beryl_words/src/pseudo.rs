//! Test locales produced from the English Fluent files, compiled only behind the `pseudo`
//! feature for tools and tests.

use fluent_syntax::ast::{
    Attribute, CallArguments, Comment, Entry, Expression, Identifier, InlineExpression, Message,
    NamedArgument, Pattern, PatternElement, Resource, Term, Variant, VariantKey,
};

/// Transforms English Fluent files into the doubled-length test locale: every word in text
/// elements is followed by a copy of itself with accented vowels, while variables, selectors,
/// nested messages and quoted symbols (such as `{ "{T}" }`) are left alone.
///
/// # Panics
///
/// When an input file is not valid Fluent.
pub fn doubled<'a>(
    en_files: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<(String, String)> {
    en_files
        .into_iter()
        .map(|(name, source)| {
            let resource = fluent_syntax::parser::parse(source)
                .unwrap_or_else(|(_, errors)| panic!("{name} is not valid Fluent: {errors:?}"));
            let transformed = transform_resource(resource);
            (
                name.to_owned(),
                fluent_syntax::serializer::serialize(&transformed),
            )
        })
        .collect()
}

/// Follows every word in `text` with a copy of itself whose vowels are accented, leaving
/// punctuation, numbers and symbols unchanged.
#[must_use]
pub fn double_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    let mut chars = text.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        if !ch.is_alphabetic() {
            out.push(ch);
            continue;
        }
        let mut end = start + ch.len_utf8();
        while let Some(&(idx, next)) = chars.peek() {
            if next.is_alphabetic() {
                end = idx + next.len_utf8();
                chars.next();
            } else if matches!(next, '\'' | '\u{2019}') {
                let after = &text[idx + next.len_utf8()..];
                if after.chars().next().is_some_and(char::is_alphabetic) {
                    end = idx + next.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        let word = &text[start..end];
        out.push_str(word);
        out.push(' ');
        for c in word.chars() {
            out.push(accent_vowel(c));
        }
    }
    out
}

fn accent_vowel(ch: char) -> char {
    match ch {
        'a' => 'á',
        'e' => 'é',
        'i' => 'í',
        'o' => 'ó',
        'u' => 'ú',
        'A' => 'Á',
        'E' => 'É',
        'I' => 'Í',
        'O' => 'Ó',
        'U' => 'Ú',
        other => other,
    }
}

fn transform_resource(resource: Resource<&str>) -> Resource<String> {
    Resource {
        body: resource.body.into_iter().map(transform_entry).collect(),
    }
}

fn transform_entry(entry: Entry<&str>) -> Entry<String> {
    match entry {
        Entry::Message(msg) => Entry::Message(Message {
            id: own_id(&msg.id),
            value: msg.value.map(transform_pattern),
            attributes: msg.attributes.into_iter().map(transform_attr).collect(),
            comment: msg.comment.map(own_comment),
        }),
        Entry::Term(term) => Entry::Term(Term {
            id: own_id(&term.id),
            value: transform_pattern(term.value),
            attributes: term.attributes.into_iter().map(transform_attr).collect(),
            comment: term.comment.map(own_comment),
        }),
        Entry::Comment(comment) => Entry::Comment(own_comment(comment)),
        Entry::GroupComment(comment) => Entry::GroupComment(own_comment(comment)),
        Entry::ResourceComment(comment) => Entry::ResourceComment(own_comment(comment)),
        Entry::Junk { content } => Entry::Junk {
            content: content.to_owned(),
        },
    }
}

fn transform_attr(attr: Attribute<&str>) -> Attribute<String> {
    Attribute {
        id: own_id(&attr.id),
        value: transform_pattern(attr.value),
    }
}

fn transform_pattern(pattern: Pattern<&str>) -> Pattern<String> {
    Pattern {
        elements: pattern
            .elements
            .into_iter()
            .map(transform_element)
            .collect(),
    }
}

fn transform_element(element: PatternElement<&str>) -> PatternElement<String> {
    match element {
        PatternElement::TextElement { value } => PatternElement::TextElement {
            value: double_text(value),
        },
        PatternElement::Placeable { expression } => PatternElement::Placeable {
            expression: transform_expression(expression),
        },
    }
}

fn transform_expression(expression: Expression<&str>) -> Expression<String> {
    match expression {
        Expression::Select { selector, variants } => Expression::Select {
            selector: own_inline(selector),
            variants: variants
                .into_iter()
                .map(|variant| Variant {
                    key: own_variant_key(&variant.key),
                    value: transform_pattern(variant.value),
                    default: variant.default,
                })
                .collect(),
        },
        Expression::Inline(inline) => Expression::Inline(own_inline(inline)),
    }
}

fn own_inline(inline: InlineExpression<&str>) -> InlineExpression<String> {
    match inline {
        InlineExpression::StringLiteral { value } => InlineExpression::StringLiteral {
            value: value.to_owned(),
        },
        InlineExpression::NumberLiteral { value } => InlineExpression::NumberLiteral {
            value: value.to_owned(),
        },
        InlineExpression::FunctionReference { id, arguments } => {
            InlineExpression::FunctionReference {
                id: own_id(&id),
                arguments: own_call_args(arguments),
            }
        }
        InlineExpression::MessageReference { id, attribute } => {
            InlineExpression::MessageReference {
                id: own_id(&id),
                attribute: attribute.as_ref().map(own_id),
            }
        }
        InlineExpression::TermReference {
            id,
            attribute,
            arguments,
        } => InlineExpression::TermReference {
            id: own_id(&id),
            attribute: attribute.as_ref().map(own_id),
            arguments: arguments.map(own_call_args),
        },
        InlineExpression::VariableReference { id } => {
            InlineExpression::VariableReference { id: own_id(&id) }
        }
        InlineExpression::Placeable { expression } => InlineExpression::Placeable {
            expression: Box::new(transform_expression(*expression)),
        },
    }
}

fn own_call_args(args: CallArguments<&str>) -> CallArguments<String> {
    CallArguments {
        positional: args.positional.into_iter().map(own_inline).collect(),
        named: args
            .named
            .into_iter()
            .map(|arg| NamedArgument {
                name: own_id(&arg.name),
                value: own_inline(arg.value),
            })
            .collect(),
    }
}

fn own_variant_key(key: &VariantKey<&str>) -> VariantKey<String> {
    match key {
        VariantKey::Identifier { name } => VariantKey::Identifier {
            name: (*name).to_owned(),
        },
        VariantKey::NumberLiteral { value } => VariantKey::NumberLiteral {
            value: (*value).to_owned(),
        },
    }
}

fn own_id(id: &Identifier<&str>) -> Identifier<String> {
    Identifier {
        name: id.name.to_owned(),
    }
}

fn own_comment(comment: Comment<&str>) -> Comment<String> {
    Comment {
        content: comment.content.into_iter().map(str::to_owned).collect(),
    }
}

#[cfg(test)]
mod tests {
    use beryl_messages::Msg;

    use crate::Words;

    #[test]
    fn doubled_doubles_words_and_keeps_variables_nested_and_symbols() {
        let english = Words::english();
        let doubled = Words::doubled();

        let plain = Msg::hud_library();
        let en_plain = english.format(&plain);
        let db_plain = doubled.format(&plain);
        assert_eq!(en_plain, "Library");
        assert_eq!(db_plain, "Library Líbráry");
        assert!(db_plain.chars().count() >= en_plain.chars().count() * 2);

        let with_var = Msg::prompt_discard_cards(2);
        let en_var = english.format(&with_var);
        let db_var = doubled.format(&with_var);
        assert_eq!(en_var, "Discard 2 cards.");
        assert_eq!(db_var, "Discard Díscárd 2 cards cárds.");

        let nested = Msg::hud_for_opponent_asks(with_var);
        let db_nested = doubled.format(&nested);
        assert_eq!(
            db_nested,
            "For Fór opponent óppónént: Discard Díscárd 2 cards cárds."
        );

        let sample = [("symbols.ftl", "mana-tap = { \"{T}\" }: Add { \"{W}\" }.\n")];
        let files = super::doubled(sample);
        assert_eq!(
            files[0].1.trim(),
            "mana-tap = { \"{T}\" }: Add Ádd { \"{W}\" }."
        );
    }
}

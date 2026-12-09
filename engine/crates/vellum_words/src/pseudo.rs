//! Test locales produced from the English Fluent files, compiled only behind the `pseudo`
//! feature for tools and tests.

use fluent_syntax::ast::{
    CallArguments, Entry, Expression, InlineExpression, Pattern, PatternElement,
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
    transform_files(en_files, doubled_word)
}

/// The kana and kanji covered by the inspector's Japanese subset font.
pub const JAPANESE_CHARACTERS: &str = concat!(
    "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわをん",
    "アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲン",
    "日本語山川花木水火風空海月星光",
);

/// Replaces words in the English Fluent files with the same number of Japanese characters.
/// Fluent variables, selectors, nested messages and quoted symbols stay unchanged.
///
/// # Panics
///
/// When an input file is not valid Fluent.
pub fn japanese<'a>(
    en_files: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Vec<(String, String)> {
    transform_files(en_files, japanese_word)
}

type TransformWord = fn(&str, usize, &mut String);

fn transform_files<'a>(
    en_files: impl IntoIterator<Item = (&'a str, &'a str)>,
    word: TransformWord,
) -> Vec<(String, String)> {
    en_files
        .into_iter()
        .map(|(name, source)| {
            let mut resource = fluent_syntax::parser::parse(source.to_owned())
                .unwrap_or_else(|(_, errors)| panic!("{name} is not valid Fluent: {errors:?}"));
            for entry in &mut resource.body {
                match entry {
                    Entry::Message(message) => {
                        if let Some(value) = &mut message.value {
                            transform_pattern(value, word);
                        }
                        for attribute in &mut message.attributes {
                            transform_pattern(&mut attribute.value, word);
                        }
                    }
                    Entry::Term(term) => {
                        transform_pattern(&mut term.value, word);
                        for attribute in &mut term.attributes {
                            transform_pattern(&mut attribute.value, word);
                        }
                    }
                    _ => {}
                }
            }
            (
                name.to_owned(),
                fluent_syntax::serializer::serialize(&resource),
            )
        })
        .collect()
}

/// Follows every word in `text` with a copy of itself whose vowels are accented, leaving
/// punctuation, numbers and symbols unchanged.
#[must_use]
pub fn double_text(text: &str) -> String {
    transform_text(text, &mut 0, doubled_word)
}

fn doubled_word(word: &str, _: usize, out: &mut String) {
    out.push_str(word);
    out.push(' ');
    out.extend(word.chars().map(accent_vowel));
}

/// Replaces words in a label with the Japanese pseudo-locale characters.
#[must_use]
pub fn japanese_text(text: &str) -> String {
    transform_text(text, &mut 0, japanese_word)
}

fn japanese_word(word: &str, index: usize, out: &mut String) {
    // Use the source letters as well as their positions so equal-length button labels
    // still have distinct locators. Every character in the table is three bytes.
    let table = JAPANESE_CHARACTERS;
    let count = table.len() / 3;
    for (position, ch) in word.chars().enumerate() {
        let start = (ch as usize + index * 31 + position * 7) % count * 3;
        out.push_str(&table[start..start + 3]);
    }
}

fn transform_text(text: &str, index: &mut usize, word: TransformWord) -> String {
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
        word(&text[start..end], *index, &mut out);
        *index += 1;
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

fn transform_pattern(pattern: &mut Pattern<String>, word: TransformWord) {
    let mut index = 0;
    for element in &mut pattern.elements {
        match element {
            PatternElement::TextElement { value } => {
                *value = transform_text(value, &mut index, word);
            }
            PatternElement::Placeable { expression } => transform_expression(expression, word),
        }
    }
}

fn transform_expression(expression: &mut Expression<String>, word: TransformWord) {
    match expression {
        Expression::Select { selector, variants } => {
            transform_inline(selector, word);
            for variant in variants {
                transform_pattern(&mut variant.value, word);
            }
        }
        Expression::Inline(inline) => transform_inline(inline, word),
    }
}

fn transform_inline(inline: &mut InlineExpression<String>, word: TransformWord) {
    match inline {
        InlineExpression::FunctionReference { arguments, .. }
        | InlineExpression::TermReference {
            arguments: Some(arguments),
            ..
        } => transform_arguments(arguments, word),
        InlineExpression::Placeable { expression } => transform_expression(expression, word),
        _ => {}
    }
}

fn transform_arguments(arguments: &mut CallArguments<String>, word: TransformWord) {
    for value in &mut arguments.positional {
        transform_inline(value, word);
    }
    for argument in &mut arguments.named {
        transform_inline(&mut argument.value, word);
    }
}

#[cfg(test)]
mod tests {
    use vellum_messages::Msg;

    use crate::Words;

    #[test]
    fn japanese_replaces_words_and_keeps_variables_nested_and_symbols() {
        let japanese = Words::japanese();
        let plain = japanese.format(&Msg::hud_library());
        assert_eq!(plain, super::japanese_text("Library"));
        assert_eq!(plain.chars().count(), 7);
        assert!(
            plain
                .chars()
                .all(|ch| super::JAPANESE_CHARACTERS.contains(ch))
        );

        let discard = Msg::prompt_discard_cards(2);
        let formatted = japanese.format(&discard);
        assert!(formatted.contains(" 2 "), "{formatted}");
        assert!(formatted.ends_with('.'));
        assert_eq!(
            formatted.chars().count(),
            "Discard 2 cards.".chars().count()
        );
        let nested = japanese.format(&Msg::hud_for_opponent_asks(discard));
        assert!(nested.ends_with(&formatted), "{nested}");

        let sample = [("symbols.ftl", "mana-tap = { \"{T}\" }: Add { \"{W}\" }.\n")];
        let files = super::japanese(sample);
        assert_eq!(files, super::japanese(sample));
        assert_eq!(
            files[0].1.trim(),
            format!(
                "mana-tap = {{ \"{{T}}\" }}: {} {{ \"{{W}}\" }}.",
                super::japanese_text("Add")
            )
        );
        let repeated = super::japanese_text("Add Add");
        let (first, second) = repeated.split_once(' ').unwrap();
        assert_ne!(first, second);
        assert_ne!(super::japanese_text("Play"), super::japanese_text("Done"));
    }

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

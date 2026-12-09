//! Fluent bundles: one locale's messages, with the functions `LIST`, `POSSESSIVE` and `NUMBER`
//! that the messages can call.

use std::path::Path;
use std::sync::Arc;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

use crate::WordsError;
use crate::locale::LocaleOps;

pub(crate) type Bundle = FluentBundle<FluentResource>;

/// The English files in `data/words/en-US`, compiled in. A test holds this list to the one
/// `vellum_messages` generates its ids from.
pub(crate) const ENGLISH: &[(&str, &str)] = &[
    (
        "errors-session.ftl",
        include_str!("../../../../data/words/en-US/errors-session.ftl"),
    ),
    (
        "errors-table.ftl",
        include_str!("../../../../data/words/en-US/errors-table.ftl"),
    ),
    (
        "errors.ftl",
        include_str!("../../../../data/words/en-US/errors.ftl"),
    ),
    (
        "hud-banner.ftl",
        include_str!("../../../../data/words/en-US/hud-banner.ftl"),
    ),
    (
        "hud-counts.ftl",
        include_str!("../../../../data/words/en-US/hud-counts.ftl"),
    ),
    (
        "hud-for-opponent.ftl",
        include_str!("../../../../data/words/en-US/hud-for-opponent.ftl"),
    ),
    (
        "hud-game-over.ftl",
        include_str!("../../../../data/words/en-US/hud-game-over.ftl"),
    ),
    (
        "hud-inspector.ftl",
        include_str!("../../../../data/words/en-US/hud-inspector.ftl"),
    ),
    (
        "hud-notices.ftl",
        include_str!("../../../../data/words/en-US/hud-notices.ftl"),
    ),
    (
        "hud-opening.ftl",
        include_str!("../../../../data/words/en-US/hud-opening.ftl"),
    ),
    (
        "hud-piles.ftl",
        include_str!("../../../../data/words/en-US/hud-piles.ftl"),
    ),
    (
        "hud-progress.ftl",
        include_str!("../../../../data/words/en-US/hud-progress.ftl"),
    ),
    (
        "hud-remaining.ftl",
        include_str!("../../../../data/words/en-US/hud-remaining.ftl"),
    ),
    (
        "hud-steps.ftl",
        include_str!("../../../../data/words/en-US/hud-steps.ftl"),
    ),
    (
        "hud-viewer.ftl",
        include_str!("../../../../data/words/en-US/hud-viewer.ftl"),
    ),
    (
        "hud.ftl",
        include_str!("../../../../data/words/en-US/hud.ftl"),
    ),
    (
        "log.ftl",
        include_str!("../../../../data/words/en-US/log.ftl"),
    ),
    (
        "prompts-candidates.ftl",
        include_str!("../../../../data/words/en-US/prompts-candidates.ftl"),
    ),
    (
        "prompts-picks.ftl",
        include_str!("../../../../data/words/en-US/prompts-picks.ftl"),
    ),
    (
        "prompts-purposes.ftl",
        include_str!("../../../../data/words/en-US/prompts-purposes.ftl"),
    ),
    (
        "prompts-ways.ftl",
        include_str!("../../../../data/words/en-US/prompts-ways.ftl"),
    ),
    (
        "prompts.ftl",
        include_str!("../../../../data/words/en-US/prompts.ftl"),
    ),
    (
        "screens-agents.ftl",
        include_str!("../../../../data/words/en-US/screens-agents.ftl"),
    ),
    (
        "screens-keys.ftl",
        include_str!("../../../../data/words/en-US/screens-keys.ftl"),
    ),
    (
        "screens-lobby.ftl",
        include_str!("../../../../data/words/en-US/screens-lobby.ftl"),
    ),
    (
        "screens-remaining.ftl",
        include_str!("../../../../data/words/en-US/screens-remaining.ftl"),
    ),
    (
        "screens.ftl",
        include_str!("../../../../data/words/en-US/screens.ftl"),
    ),
    (
        "table-assists.ftl",
        include_str!("../../../../data/words/en-US/table-assists.ftl"),
    ),
    (
        "table-commands.ftl",
        include_str!("../../../../data/words/en-US/table-commands.ftl"),
    ),
    (
        "table-labels.ftl",
        include_str!("../../../../data/words/en-US/table-labels.ftl"),
    ),
    (
        "table-log.ftl",
        include_str!("../../../../data/words/en-US/table-log.ftl"),
    ),
    (
        "table-menus.ftl",
        include_str!("../../../../data/words/en-US/table-menus.ftl"),
    ),
    (
        "table-remaining.ftl",
        include_str!("../../../../data/words/en-US/table-remaining.ftl"),
    ),
    (
        "table-screens.ftl",
        include_str!("../../../../data/words/en-US/table-screens.ftl"),
    ),
    (
        "table.ftl",
        include_str!("../../../../data/words/en-US/table.ftl"),
    ),
];

/// A bundle of `files` (name and text) in `language`, whose functions use `ops`.
pub(crate) fn bundle(
    language: LanguageIdentifier,
    ops: &Arc<LocaleOps>,
    files: impl IntoIterator<Item = (String, String)>,
) -> Result<Bundle, WordsError> {
    let mut bundle = Bundle::new_concurrent(vec![language]);
    // Fluent otherwise wraps each variable's value in U+2068 and U+2069, so the English text
    // would no longer be the client's old text character for character.
    bundle.set_use_isolating(false);
    for (name, text) in files {
        let resource = FluentResource::try_new(text).map_err(|(_, errors)| WordsError::Parse {
            file: name.clone(),
            errors: errors.iter().map(ToString::to_string).collect(),
        })?;
        bundle
            .add_resource(resource)
            .map_err(|errors| WordsError::Parse {
                file: name,
                errors: errors.iter().map(ToString::to_string).collect(),
            })?;
    }
    functions(&mut bundle, ops);
    Ok(bundle)
}

/// The `*.ftl` files in `folder`, by name, sorted.
pub(crate) fn read_folder(folder: &Path) -> Result<Vec<(String, String)>, WordsError> {
    let io = |error| WordsError::Io {
        path: folder.display().to_string(),
        error,
    };
    let mut files = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(io)? {
        let path = entry.map_err(io)?.path();
        if path.extension().is_some_and(|ext| ext == "ftl") {
            let text = std::fs::read_to_string(&path).map_err(|error| WordsError::Io {
                path: path.display().to_string(),
                error,
            })?;
            let name = path
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
            files.push((name, text));
        }
    }
    files.sort();
    Ok(files)
}

/// Registers the locale's functions:
///
/// - `LIST(a, b, ...)` joins its arguments as the locale writes a list ("a, b and c"), and
///   `LIST(a, b, ..., type: "or")` as a list of alternatives ("a, b or c"). An argument whose
///   text is empty is left out, so a message can take a fixed number of items and the caller
///   leave the ones it does not need empty.
/// - `POSSESSIVE(name)` or `POSSESSIVE(name, "’")` is the name as an owner ("Opponent's").
/// - `NUMBER(n)` writes a whole number with the locale's digits and separators. It returns
///   text, so a plural selector takes the variable itself, `{ $count -> ... }`.
fn functions(bundle: &mut Bundle, ops: &Arc<LocaleOps>) {
    let list = Arc::clone(ops);
    let possessive = Arc::clone(ops);
    let number = Arc::clone(ops);
    let added = [
        bundle.add_function("LIST", move |positional, named| {
            let items: Vec<String> = positional
                .iter()
                .map(text)
                .filter(|item| !item.is_empty())
                .collect();
            let or = named.get("type").is_some_and(|kind| text(kind) == "or");
            FluentValue::from(if or {
                list.list_or(&items)
            } else {
                list.list(&items)
            })
        }),
        bundle.add_function("POSSESSIVE", move |positional, _| {
            let name = positional.first().map(text).unwrap_or_default();
            let apostrophe = positional
                .get(1)
                .and_then(|value| text(value).chars().next())
                .unwrap_or('\'');
            FluentValue::from(possessive.possessive(&name, apostrophe))
        }),
        bundle.add_function("NUMBER", move |positional, _| match positional.first() {
            Some(FluentValue::Number(n)) => FluentValue::from(number.number(n.value as i64)),
            Some(other) => other.clone(),
            None => FluentValue::None,
        }),
    ];
    for result in added {
        result.expect("a new bundle has no functions yet");
    }
}

/// A Fluent value as text: a string as itself and a number in Fluent's plain form.
fn text(value: &FluentValue) -> String {
    match value {
        FluentValue::String(text) => text.to_string(),
        FluentValue::Number(number) => number.as_string().into_owned(),
        _ => String::new(),
    }
}

/// The value of `name.attribute` or `name` in `bundle`, formatted with `args`, if the bundle
/// has it.
pub(crate) fn format(bundle: &Bundle, id: &str, args: &FluentArgs) -> Option<String> {
    let (name, attribute) = match id.split_once('.') {
        Some((name, attribute)) => (name, Some(attribute)),
        None => (id, None),
    };
    let message = bundle.get_message(name)?;
    let pattern = match attribute {
        Some(attribute) => message.get_attribute(attribute)?.value(),
        None => message.value()?,
    };
    // A missing variable or message writes its name in braces in the text, which a test of
    // that message's output shows; there is no better text to show a player.
    let mut errors = Vec::new();
    Some(
        bundle
            .format_pattern(pattern, Some(args), &mut errors)
            .into_owned(),
    )
}

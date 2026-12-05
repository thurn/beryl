//! The Input tab: every keyboard shortcut the client's features declare, with its keys, as a
//! list to read. Until keys can be bound here, nothing on it can be changed.

use super::super::Inputs;
use super::small;
use beryl_messages::Msg;
use game_manual::manual::bindings::{Bindings, TABLE};
use game_manual::manual::commands::{self, COMMANDS, Scope};
use game_table::words::describe_key;
use kit_base::tokens::{space, type_style};
use kit_scene::Keys;
use kit_ui::element::{Align, Element, Justify, column, row, text};

/// One row for each thing a key does, with every key that does it, in the order the features
/// declare them.
pub(super) fn rows(input: &Inputs) -> Vec<Element> {
    let mac = input.mac;
    let describe = |binding: &str| describe_key(&input.words, binding, mac);
    let bindings = Bindings::from_input(&input.input);
    let mut table = Vec::new();
    let mut shortcuts: Vec<(String, Vec<String>)> = Vec::new();
    let mut add = |label: &str, keys: String| {
        if let Some((_, all)) = shortcuts.iter_mut().find(|(seen, _)| seen == label) {
            if !keys.is_empty() && !all.contains(&keys) {
                all.push(keys);
            }
        } else {
            shortcuts.push((
                label.to_owned(),
                Vec::from_iter((!keys.is_empty()).then_some(keys)),
            ));
        }
    };
    for shortcut in input.shortcuts {
        let label = shortcut
            .label
            .text(|id| input.words.format(&Msg::Id(id, Vec::new())));
        match shortcut.keys {
            Keys::Binding(binding) => add(&label, describe(binding)),
            Keys::Command(id) => {
                let keys = commands::command(id)
                    .and_then(|(_, command)| bindings.get(command, mac))
                    .map(describe)
                    .unwrap_or_default();
                add(&label, keys);
            }
            Keys::Commands(TABLE) => {
                for command in COMMANDS
                    .iter()
                    .filter(|command| command.scope == Scope::Table)
                {
                    let key = bindings.get(command, mac);
                    if command.key.is_some() || key.is_some() {
                        let label = command.label_text(&input.words);
                        let keys = key
                            .into_iter()
                            .chain(bindings.keys(command).skip(1))
                            .map(describe)
                            .collect::<Vec<_>>()
                            .join(", ");
                        table.push(shortcut_row(&label, &keys));
                    }
                }
            }
            Keys::Commands(_) => {}
        }
    }
    let mut rows: Vec<_> = shortcuts
        .into_iter()
        .map(|(label, keys)| shortcut_row(&label, &keys.join(", ")))
        .collect();
    if !table.is_empty() {
        let title = input.words.format(&Msg::table_command_group_table());
        rows.push(
            column()
                .name(&title)
                .gap(space::M)
                .child(text(&title).style(type_style::TITLE))
                .children(table),
        );
    }
    rows
}

fn shortcut_row(label: &str, keys: &str) -> Element {
    row()
        .name(label)
        .gap(space::M)
        .align_items(Align::Center)
        .justify_content(Justify::SpaceBetween)
        .child(text(label).shrink(1.0))
        .child(small(keys))
}

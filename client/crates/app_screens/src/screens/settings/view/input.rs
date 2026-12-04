//! The Input tab: every keyboard shortcut the client's features declare, with its keys, as a
//! list to read. Until keys can be bound here, nothing on it can be changed.

use super::super::Inputs;
use super::small;
use beryl_messages::Msg;
use game_manual::manual::commands::COMMANDS;
use game_table::words::describe_key;
use kit_base::tokens::space;
use kit_scene::Keys;
use kit_ui::element::{Align, Element, Justify, row, text};

/// One row for each thing a key does, with every key that does it, in the order the features
/// declare them.
pub(super) fn rows(input: &Inputs) -> Vec<Element> {
    let mac = input.mac;
    let describe = |binding: &str| describe_key(&input.words, binding, mac);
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
                let keys = COMMANDS
                    .iter()
                    .find(|command| command.id == id)
                    .and_then(|command| command.key)
                    .map(|key| describe(if mac { key.mac } else { key.other }))
                    .unwrap_or_default();
                add(&label, keys);
            }
            // A group of commands is listed command by command, each on its own keys.
            Keys::Commands(group) => {
                let group = format!("table-command-group-{group}");
                for command in COMMANDS
                    .iter()
                    .filter(|command| command.group.as_str() == group)
                {
                    if let Some(key) = command.key {
                        add(
                            &command.label_text(&input.words),
                            describe(if mac { key.mac } else { key.other }),
                        );
                    }
                }
            }
        }
    }
    shortcuts
        .into_iter()
        .map(|(label, keys)| {
            row()
                .name(&label)
                .gap(space::M)
                .align_items(Align::Center)
                .justify_content(Justify::SpaceBetween)
                .child(text(&label).shrink(1.0))
                .child(small(&keys.join(", ")))
        })
        .collect()
}

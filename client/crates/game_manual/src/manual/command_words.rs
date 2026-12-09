//! The commands' names live in `data/words/en-US/table-commands.ftl`, not in
//! `data/table-commands.json`. A message the formatter does not have is written as its own id,
//! so each name here must be something other than its id.

use game_table::words::Words;
use vellum_messages::MessageId;

use super::commands::{COMMANDS, say};

#[test]
fn every_command_and_group_has_its_english_name() {
    let words = Words::english();
    let named = |id: MessageId| {
        let text = say(&words, id);
        assert!(
            !text.is_empty() && text != id.as_str(),
            "{} has no English message",
            id.as_str()
        );
    };
    for command in COMMANDS {
        named(command.label);
        named(command.group);
        let placements = (command.menu.iter()).chain(
            command
                .also_applies_to
                .iter()
                .filter_map(|(_, p)| p.as_ref()),
        );
        for placement in placements {
            placement.group.map(named);
            placement.submenu.map(named);
        }
    }
}

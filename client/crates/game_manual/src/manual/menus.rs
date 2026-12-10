//! The manual table's context menu (docs/manual-multiplayer.md, "Context menus"): the
//! commands of a target that have a menu placement, as the web's `menuRows`
//! (`ui/src/table/menuRows.ts`) lays them out, in order of placement, in groups, with rows
//! that share a submenu folded under one row, each with its key at its end.

use game_hud::inspect::Viewed;
use game_table::words::Words;
use glam::Vec2;
use vellum_messages::{MessageId, Msg};
use vellum_protocol::PlayerView;
use vellum_protocol::protocol::table_action::{Flow, SeenObject};
use vellum_protocol::protocol::{Answer, Side, TableAction, TableObjectRef, ZoneName};

use super::commands::{self, Asks, Command, Entry, Values};
use super::{Context, Target, viewers};

use crate::features::context_menu::Message;
use kit_ui::element::Action;
use kit_ui::widgets::{MenuGroup, MenuPage, MenuRow};
use vellum_protocol::script::Subject;

/// What giving a command does: send these table actions, leave the table, open the ask prompt
/// for the command at this index of `COMMANDS` (`super::ask`), open the token search for it
/// (`super::tokens`), open the command list (`super::palette`), open it with the row that
/// resets the keys at its top (Shortcuts), open a pile's viewer (`super::viewers`), wait for a
/// click on the object or player the command at this index acts toward (`super::arrows`), or
/// nothing yet (a command the client has not built, or one that makes no action for this
/// target).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Actions(Vec<TableAction>),
    Leave,
    Ask(u16),
    Tokens(u16),
    Palette,
    Shortcuts,
    View(Viewed),
    /// Act on the open pile viewer (`viewers::ViewerControl`).
    Viewer(viewers::ViewerControl),
    Pick(u16),
    /// Answer the table: an ability from the permanent's menu (`card_rows`).
    Answer(Answer),
    /// Ask for X, then activate the ability at this row of the permanent the reference names.
    AskX(TableObjectRef, usize),
    Nothing,
}

/// What `command` does for `target` at `view`, with what the client knows (`context`): Create
/// another token makes the last token made again, with its note (`tokenChoice` in
/// `ui/src/table/commandActions.ts`). A card target among the selected cards (`context.selected`)
/// stands for all of them (`commands::actions_for`).
#[must_use]
pub fn act(
    command: &Command,
    target: Target,
    view: &PlayerView,
    context: &Context,
    shift: bool,
) -> Act {
    if let Some(answer) = super::turn::ai_answer(view, command.id) {
        return Act::Answer(answer);
    }
    match command.client {
        Some("leave_table") => return Act::Leave,
        Some("open_command_list") => return Act::Palette,
        Some("open_shortcuts") => return Act::Shortcuts,
        Some(client) => {
            if let Some(control) = viewers::control(client) {
                return Act::Viewer(control);
            }
            return viewers::opens(client, target).map_or(Act::Nothing, Act::View);
        }
        None => {}
    }
    if command.id == "token.repeat" {
        let Some(last) = context.last_token else {
            return Act::Nothing;
        };
        let actions = commands::actions_with(command, target, view, &last.values(shift));
        return if actions.is_empty() {
            Act::Nothing
        } else {
            Act::Actions(actions)
        };
    }
    match command.asks {
        Asks::Number | Asks::Text | Asks::TextAndNumber | Asks::Stats => {
            return Act::Ask(commands::index_of(command));
        }
        Asks::Token => return Act::Tokens(commands::index_of(command)),
        Asks::Target => {
            return if matches!(target, Target::Card(_)) {
                Act::Pick(commands::index_of(command))
            } else {
                Act::Nothing
            };
        }
        Asks::None => {}
    }
    let values = Values {
        face_down: shift,
        ..Default::default()
    };
    let actions = commands::actions_for(command, target, context.selected, view, &values);
    if actions.is_empty() {
        Act::Nothing
    } else {
        Act::Actions(actions)
    }
}

/// An open context menu and the phone page it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenMenu {
    pub at: Vec2,
    pub target: Target,
    pub title: String,
    /// Whose the target is, under the title (`whose`).
    pub whose: String,
    pub groups: Vec<MenuGroup>,
    pub page: Option<MenuPage>,
}

/// A run of a menu's rows under one heading, or none, each with what it does.
type Section = (Option<MessageId>, Vec<MenuRow>);

/// The groups whose name the web shows no heading for: they are separated only by a line.
const UNHEADED: [Option<MessageId>; 8] = [
    Some(MessageId::TableCommandMenuPrimary),
    Some(MessageId::TableCommandMenuCard),
    Some(MessageId::TableCommandMenuLibrary),
    Some(MessageId::TableCommandMenuLife),
    Some(MessageId::TableCommandMenuHand),
    Some(MessageId::TableCommandMenuGraveyard),
    Some(MessageId::TableCommandMenuExile),
    None,
];

/// The context menu of `target` at `view`, opened at `at`, with each row's key as the player
/// bound it, written for the platform (`context`). A row is enabled when giving its command
/// does something here (`act`).
#[must_use]
pub fn open(
    target: Target,
    view: &PlayerView,
    at: Vec2,
    context: &Context,
    words: &Words,
) -> OpenMenu {
    let kind = target.applies_to(view);
    let mut entries: Vec<Entry> = commands::commands_for(kind, view, context)
        .into_iter()
        .chain(commands::card_entries(kind, view))
        .filter(|entry| entry.menu.is_some())
        .collect();
    entries.sort_by_key(|entry| entry.menu.map_or(0, |menu| menu.order));
    // Each section: its heading, its rows with what each does, and its submenus' rows.
    let mut sections: Vec<Section> = Vec::new();
    let mut folders: Vec<(usize, usize, MessageId)> = Vec::new();
    for entry in &entries {
        let Some(placement) = entry.menu else {
            continue;
        };
        let heading = (!UNHEADED.contains(&placement.group))
            .then_some(placement.group)
            .flatten();
        let new_section = sections
            .last()
            .is_none_or(|(last, _)| *last != heading || entry.command.id == "table.every_action");
        if new_section {
            sections.push((heading, Vec::new()));
        }
        let section = sections.len() - 1;
        let rows = card_rows(entry.command, target, view, words).unwrap_or_else(|| {
            let act = act(entry.command, target, view, context, false);
            let mut row = MenuRow::new(&label(entry.command, target, view, words));
            row.key = context.key(entry.command);
            vec![(row, act)]
        });
        for (mut row, act) in rows {
            row.enabled = act != Act::Nothing;
            row.action = Some(Action::new(Message::Choose { target, act }));
            match placement.submenu {
                Some(folder) => {
                    let rows = &mut sections[section].1;
                    let found =
                        (folders.iter()).position(|&(s, _, name)| s == section && name == folder);
                    let folder_index = found.unwrap_or_else(|| {
                        rows.push(MenuRow::new(&commands::say(words, folder)));
                        folders.push((section, rows.len() - 1, folder));
                        folders.len() - 1
                    });
                    let at = folders[folder_index].1;
                    rows[at].submenu.push(row);
                }
                None => sections[section].1.push(row),
            }
        }
    }
    let groups = sections
        .into_iter()
        .map(|(_, rows)| MenuGroup { rows })
        .collect();
    OpenMenu {
        at,
        target,
        title: title(target, view, words),
        whose: whose(target, view, words),
        groups,
        page: None,
    }
}

/// The rows of a command whose rows come from what the card's visible face prints, as the
/// web's `availableCommands` (`ui/src/table/menuRows.ts`) makes them: Activate ability makes a
/// row for each activated ability, labelled with its cost and text (`cardAbilities` in
/// `ui/src/table/abilities.ts`), and Scry, Surveil and Look at top cards make one for each
/// different count the face's library instructions print (`cardFlows` in
/// `ui/src/table/flows.ts`), as "Scry 2". `None` for any other command, which has one row.
fn card_rows(
    command: &Command,
    target: Target,
    view: &PlayerView,
    words: &Words,
) -> Option<Vec<(MenuRow, Act)>> {
    let kind = match command.when? {
        "activated_abilities" => None,
        "card_scry" => Some(Flow::Scry),
        "card_surveil" => Some(Flow::Surveil),
        "card_look_at_top" => Some(Flow::LookAtTop),
        _ => return None,
    };
    let Target::Card(slot) = target else {
        return Some(Vec::new());
    };
    // A card the viewer cannot act on, or whose face prints nothing, has no such rows, rather
    // than the command's own row, which would do nothing.
    let Some(table) = view.table.as_ref() else {
        return Some(Vec::new());
    };
    let action =
        (table.object_actions.iter()).find(|action| action.subject == Subject::Object { slot });
    let (Some(action), Some(facts)) = (action, table.card_commands.get(&slot)) else {
        return Some(Vec::new());
    };
    let Some(kind) = kind else {
        return Some(
            (facts.abilities.iter().enumerate())
                .map(|(row, ability)| {
                    let act = if ability.requires_x {
                        Act::AskX(action.reference.clone(), row)
                    } else {
                        Act::Answer(Answer::ActivateAbility {
                            source: action.reference.clone(),
                            row,
                            x: None,
                        })
                    };
                    (MenuRow::new(&ability.label), act)
                })
                .collect(),
        );
    };
    if view.players.you().library.is_empty() {
        return Some(Vec::new());
    }
    let mut counts: Vec<u16> = Vec::new();
    for flow in facts.flows.iter().filter(|flow| flow.kind == kind) {
        if !counts.contains(&flow.count) {
            counts.push(flow.count);
        }
    }
    let seat = commands::seat(view, Side::YOU);
    let rows = counts.into_iter().map(|count| {
        let action = TableAction::Flow {
            seat,
            flow: kind,
            count,
            source: Some(SeenObject {
                id: action.reference.clone(),
                zone: action.zone,
            }),
        };
        (
            MenuRow::new(&flow_label(kind, count, words)),
            Act::Actions(vec![action]),
        )
    });
    Some(rows.collect())
}

/// A card flow's row label, as the web's `flowLabel` writes it.
fn flow_label(kind: Flow, count: u16, words: &Words) -> String {
    let count = i64::from(count);
    words.format(&match kind {
        Flow::Scry => Msg::table_menus_scry(count),
        Flow::Surveil => Msg::table_menus_surveil(count),
        Flow::LookAtTop => Msg::table_menus_look_at_top(count),
    })
}

/// A row's label: Untap in place of Tap on a tapped permanent, as the web shows it.
fn label(command: &Command, target: Target, view: &PlayerView, words: &Words) -> String {
    if command.id == "permanent.tap"
        && let Target::Card(slot) = target
        && view
            .objects
            .iter()
            .any(|object| object.slot == slot && object.tapped)
    {
        return words.format(&Msg::table_menus_untap());
    }
    command.label_text(words)
}

/// The menu's title: the card's name, the pile's or the player's word for what it is, or
/// "Table".
#[must_use]
pub fn title(target: Target, view: &PlayerView, words: &Words) -> String {
    let say = |msg: Msg| words.format(&msg);
    match target {
        Target::Card(slot) => (view.objects.iter())
            .find(|object| object.slot == slot)
            .and_then(|object| object.name.clone())
            .unwrap_or_else(|| say(Msg::table_menus_title_card())),
        Target::Pile(_, ZoneName::Graveyard) => say(Msg::table_menus_title_graveyard()),
        Target::Pile(_, ZoneName::Exile) => say(Msg::table_menus_title_exile()),
        Target::Pile(..) => say(Msg::table_menus_title_library()),
        Target::Hand(_) => say(Msg::table_menus_title_hand()),
        Target::Life(_) => say(Msg::table_menus_title_life()),
        Target::Table => say(Msg::table_menus_title_table()),
    }
}

/// The line under the menu's title, as the web's `menuRows` header writes it: a library's or
/// hand's count of cards (a library's with whose it is), else whose the card (by its owner),
/// pile or life total is, or nothing for the table.
#[must_use]
pub fn whose(target: Target, view: &PlayerView, words: &Words) -> String {
    let word = |side: Side| {
        words.format(&match side {
            Side::YOU => Msg::table_menus_yours(),
            Side::OPPONENT => Msg::table_menus_opponents(),
            _ => unreachable!("two seats"),
        })
    };
    let count = |count: usize| {
        let count = i64::try_from(count).unwrap_or(i64::MAX);
        words.format(&Msg::table_menus_cards(count))
    };
    match target {
        Target::Card(slot) => (view.objects.iter())
            .find(|object| object.slot == slot)
            .map(|object| word(object.owner))
            .unwrap_or_default(),
        Target::Pile(side, ZoneName::Library) => {
            let library = match side {
                Side::YOU => &view.players.you().library,
                Side::OPPONENT => &view.players.at(Side::OPPONENT).library,
                _ => unreachable!("two seats"),
            };
            let whose = match side {
                Side::YOU => Msg::table_menus_yours_lower(),
                Side::OPPONENT => Msg::table_menus_opponents_lower(),
                _ => unreachable!("two seats"),
            };
            let count = i64::try_from(library.len()).unwrap_or(i64::MAX);
            words.format(&Msg::table_menus_library_line(count, whose))
        }
        Target::Hand(side) => (view.table.as_ref())
            .map(|table| match side {
                Side::YOU => table.orders.you.hand.len(),
                Side::OPPONENT => table.orders.opponent.hand.len(),
                _ => unreachable!("two seats"),
            })
            .map_or_else(|| word(side), count),
        Target::Pile(side, _) | Target::Life(side) => word(side),
        Target::Table => String::new(),
    }
}

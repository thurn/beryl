//! Generates the manual table commands and sample solo deck.

use std::fmt::Write;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    write_table_commands(&manifest, &out_dir);
}

/// Writes each command of `data/table-commands.json`, in the file's order, as a `Command`
/// constant of `src/manual/commands.rs` (a command's label, group, menu section and submenu are
/// the `MessageId`s of `data/words/en-US/table-commands.ftl`, so one missing there fails the build)
/// in the array `COMMANDS`, and the sample deck a solo table starts with,
/// `docs/sample-decks/...-wu-control.txt` read as the web's `deck_import` reads a pasted list (a
/// blank line after the main deck starts the sideboard), as the entry slices `SOLO_MAIN` and
/// `SOLO_SIDE`. Each `action` template is parsed into a typed `ActionTemplate`; `also_applies_to:
/// true` takes the command's own menu placement and `false` none.
fn write_table_commands(manifest: &std::path::Path, out_dir: &std::path::Path) {
    let path = manifest.join("../../../data/table-commands.json");
    let deck =
        manifest.join("../../../docs/sample-decks/2025-11-18-17lands-cb8d5d5f-wu-control.txt");
    println!("cargo:rerun-if-changed={}", path.display());
    println!("cargo:rerun-if-changed={}", deck.display());
    let commands: Vec<serde_json::Value> =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let mut out = String::from(
        "/// The commands of `data/table-commands.json`, in the file's order.\npub const COMMANDS: &[Command] = &[\n",
    );
    for command in &commands {
        out.push_str(&command_line(command));
    }
    out.push_str("];\n");
    out.push_str(&solo_request(&deck));
    fs::write(out_dir.join("table_commands.rs"), out).unwrap();
}

/// One command of the commands file as a `Command` constant, on one line of `COMMANDS`.
fn command_line(command: &serde_json::Value) -> String {
    let text = |value: &serde_json::Value| format!("{:?}", value.as_str().unwrap());
    let optional = |value: Option<&serde_json::Value>| {
        value.map_or_else(
            || "None".to_owned(),
            |value| format!("Some({})", text(value)),
        )
    };
    let key = |value: &serde_json::Value| {
        format!(
            "CommandKey {{ mac: {}, other: {} }}",
            text(&value["mac"]),
            text(&value["other"])
        )
    };
    let message = |kind: &str, slug: &str| format!("MessageId::TableCommand{kind}{}", camel(slug));
    let placement = |value: &serde_json::Value| {
        // A menu section with no name (the empty slug) has no message.
        let group = value["group"].as_str().unwrap();
        let group = if group.is_empty() {
            "None".to_owned()
        } else {
            format!("Some({})", message("Menu", group))
        };
        let submenu = value.get("submenu").map_or_else(
            || "None".to_owned(),
            |name| format!("Some({})", message("Submenu", name.as_str().unwrap())),
        );
        format!(
            "Placement {{ group: {group}, order: {}, submenu: {submenu} }}",
            value["order"].as_u64().unwrap(),
        )
    };
    let mut line = String::new();
    let menu = command.get("menu").map(&placement);
    let also: Vec<String> = command
        .get("also_applies_to")
        .and_then(serde_json::Value::as_object)
        .map(|also| {
            also.iter()
                .map(|(target, value)| {
                    let placement = match value {
                        serde_json::Value::Bool(true) => menu
                            .clone()
                            .map_or("None".to_owned(), |m| format!("Some({m})")),
                        serde_json::Value::Bool(false) => "None".to_owned(),
                        other => format!("Some({})", placement(other)),
                    };
                    format!("(AppliesTo::{}, {placement})", camel(target))
                })
                .collect()
        })
        .unwrap_or_default();
    let aliases: Vec<String> = command
        .get("key_aliases")
        .and_then(serde_json::Value::as_array)
        .map(|aliases| aliases.iter().map(&key).collect())
        .unwrap_or_default();
    let label_id = format!(
        "MessageId::TableCommand{}",
        camel(&command["id"].as_str().unwrap().replace('.', "-"))
    );
    writeln!(
        line,
        "    Command {{ id: {id}, label: {label}, applies_to: AppliesTo::{applies}, \
         scope: Scope::{scope}, asks: Asks::{asks}, key: {key}, key_aliases: &[{aliases}], \
         menu: {menu}, also_applies_to: &[{also}], group: {group}, assist: {assist}, \
         when: {when}, action: {action}, client: {client} }},",
        id = text(&command["id"]),
        label = label_id,
        applies = camel(command["applies_to"].as_str().unwrap()),
        scope = camel(command["scope"].as_str().unwrap()),
        asks = camel(command["asks"].as_str().unwrap()),
        key = command
            .get("key")
            .map_or("None".to_owned(), |k| format!("Some({})", key(k))),
        aliases = aliases.join(", "),
        menu = menu.map_or("None".to_owned(), |m| format!("Some({m})")),
        also = also.join(", "),
        group = message("Group", command["group"].as_str().unwrap()),
        assist = command.get("assist").map_or("None".to_owned(), |a| {
            format!("Some(Assist::{})", camel(a.as_str().unwrap()))
        }),
        when = optional(command.get("when")),
        action = command.get("action").map_or("None".to_owned(), |action| {
            format!("Some({})", action_template(action))
        }),
        client = optional(command.get("client")),
    )
    .unwrap();
    line
}

/// The sample deck at `deck` as the entry slices `SOLO_MAIN` and `SOLO_SIDE`.
fn solo_request(deck: &std::path::Path) -> String {
    let mut out = String::new();
    let (mut main, mut side) = (Vec::new(), Vec::new());
    let mut sideboard = false;
    for line in fs::read_to_string(deck).unwrap().lines() {
        let line = line.trim();
        if line.is_empty() {
            sideboard |= !main.is_empty();
            continue;
        }
        let (count, name) = line
            .split_once(' ')
            .expect("a deck line is a count and a name");
        let entry = (name.trim().to_owned(), count.parse::<u16>().unwrap());
        if sideboard {
            side.push(entry);
        } else {
            main.push(entry);
        }
    }
    let write_entries = |out: &mut String, name: &str, entries: &[(String, u16)]| {
        writeln!(out, "pub const {name}: &[(&str, u16)] = &[").unwrap();
        for (card, count) in entries {
            writeln!(out, "    ({card:?}, {count}),").unwrap();
        }
        writeln!(out, "];").unwrap();
    };
    write_entries(&mut out, "SOLO_MAIN", &main);
    write_entries(&mut out, "SOLO_SIDE", &side);
    out
}

/// Translates one `"action"` JSON object from `data/table-commands.json` into a typed
/// `ActionTemplate` expression.
fn action_template(action: &serde_json::Value) -> String {
    let obj = action.as_object().expect("action must be a JSON object");
    assert_eq!(obj.len(), 1, "action must have one variant key: {action}");
    let (variant, body) = obj.iter().next().unwrap();
    match variant.as_str() {
        "move" => {
            let to = destination_template(&body["to"]);
            let position = position_template(body.get("position"));
            let face = match body.get("face").and_then(serde_json::Value::as_str) {
                None => "None",
                Some("front") => "Some(TableFace::Front)",
                Some("back") => "Some(TableFace::Back)",
                Some("down") => "Some(TableFace::Down)",
                other => panic!("unexpected move face: {other:?}"),
            };
            format!("ActionTemplate::Move {{ to: {to}, position: {position}, face: {face} }}")
        }
        "give" => "ActionTemplate::Give".to_owned(),
        "tap" => {
            let tapped = match &body["tapped"] {
                serde_json::Value::String(s) if s == "$tapped" => "None",
                serde_json::Value::Bool(true) => "Some(true)",
                serde_json::Value::Bool(false) => "Some(false)",
                other => panic!("unexpected tap.tapped: {other}"),
            };
            format!("ActionTemplate::Tap {{ tapped: {tapped} }}")
        }
        "face" => "ActionTemplate::Face".to_owned(),
        "flag" => "ActionTemplate::Flag".to_owned(),
        "peek" => "ActionTemplate::Peek".to_owned(),
        "counter" => {
            let name = match body["name"].as_str().unwrap() {
                "$first_counter" => "CounterNameTemplate::Slot(0)",
                "$second_counter" => "CounterNameTemplate::Slot(1)",
                "$third_counter" => "CounterNameTemplate::Slot(2)",
                "$text" => "CounterNameTemplate::Text",
                other => panic!("unexpected counter name: {other}"),
            };
            let adj = adjustment_template(body);
            format!("ActionTemplate::Counter {{ name: {name}, adjustment: {adj} }}")
        }
        "stats" => {
            let from_values = match &body["stats"] {
                serde_json::Value::String(s) if s == "$stats" => true,
                serde_json::Value::Null => false,
                other => panic!("unexpected stats value: {other}"),
            };
            format!("ActionTemplate::Stats {{ from_values: {from_values} }}")
        }
        "damage" => "ActionTemplate::Damage".to_owned(),
        "note" => "ActionTemplate::Note".to_owned(),
        "attach" => "ActionTemplate::Attach".to_owned(),
        "unattach" => "ActionTemplate::Unattach".to_owned(),
        "clone" => "ActionTemplate::Clone".to_owned(),
        "remove" => "ActionTemplate::Remove".to_owned(),
        "arrow" => "ActionTemplate::Arrow".to_owned(),
        "token" => {
            let attached = match &body["attached_to"] {
                serde_json::Value::Null => false,
                serde_json::Value::String(s) if s == "$target" => true,
                other => panic!("unexpected token.attached_to: {other}"),
            };
            format!("ActionTemplate::Token {{ attached: {attached} }}")
        }
        other => table_action_template(other, body),
    }
}

/// Translates the table-, zone-, and player-scoped `"action"` variants of
/// `data/table-commands.json` into typed `ActionTemplate` expressions.
fn table_action_template(variant: &str, body: &serde_json::Value) -> String {
    match variant {
        "reveal" => {
            if body.get("objects").is_some() {
                "ActionTemplate::Reveal(RevealTemplate::Objects)".to_owned()
            } else if let Some(random) = body.get("random") {
                format!(
                    "ActionTemplate::Reveal(RevealTemplate::Random({}))",
                    count_template(random)
                )
            } else {
                "ActionTemplate::Reveal(RevealTemplate::WholeZone)".to_owned()
            }
        }
        "lend" => "ActionTemplate::Lend".to_owned(),
        "draw" => format!("ActionTemplate::Draw({})", count_template(&body["count"])),
        "mulligan" => "ActionTemplate::Mulligan".to_owned(),
        "shuffle" => format!(
            "ActionTemplate::Shuffle({})",
            portion_template(&body["portion"])
        ),
        "look" => format!(
            "ActionTemplate::Look({})",
            portion_template(&body["portion"])
        ),
        "always_reveal_top" => "ActionTemplate::AlwaysRevealTop".to_owned(),
        "always_look_at_top" => "ActionTemplate::AlwaysLookAtTop".to_owned(),
        "sort_hand" => {
            let by = camel(body["by"].as_str().unwrap());
            format!("ActionTemplate::SortHand(SortBy::{by})")
        }
        "life" => format!("ActionTemplate::Life({})", adjustment_template(body)),
        "player_counter" => {
            let name = match body["name"].as_str().unwrap() {
                "$text" => "PlayerCounterNameTemplate::Text".to_owned(),
                fixed => format!("PlayerCounterNameTemplate::Fixed({fixed:?})"),
            };
            let adj = adjustment_template(body);
            format!("ActionTemplate::PlayerCounter {{ name: {name}, adjustment: {adj} }}")
        }
        "flow" => {
            let flow = camel(body["flow"].as_str().unwrap());
            format!("ActionTemplate::Flow(Flow::{flow})")
        }
        "stack_until" => "ActionTemplate::StackUntil".to_owned(),
        "roll" => match (body["count"].as_u64(), body["sides"].as_u64()) {
            (Some(count), Some(sides)) => {
                format!("ActionTemplate::Roll {{ fixed: Some(({count}, {sides})) }}")
            }
            _ => "ActionTemplate::Roll { fixed: None }".to_owned(),
        },
        "clear_arrows" => {
            let specific = !body["from"].is_null() || !body["to"].is_null();
            format!("ActionTemplate::ClearArrows {{ specific: {specific} }}")
        }
        "phase" => match body["phase"].as_str().unwrap() {
            "$phase" => "ActionTemplate::Phase(None)".to_owned(),
            fixed => format!("ActionTemplate::Phase(Some(TablePhase::{}))", camel(fixed)),
        },
        "next_turn" => "ActionTemplate::NextTurn".to_owned(),
        "set_assist" => {
            let assist = camel(body["assist"].as_str().unwrap());
            format!("ActionTemplate::SetAssist(TableAssist::{assist})")
        }
        "ready" => "ActionTemplate::Ready".to_owned(),
        "start" => "ActionTemplate::Start".to_owned(),
        "undo" => {
            let entry = body.get("entry").is_some();
            format!("ActionTemplate::Undo {{ entry: {entry} }}")
        }
        "rewind" => "ActionTemplate::Rewind".to_owned(),
        "batch" => "ActionTemplate::Batch".to_owned(),
        other => panic!("unexpected action variant in table-commands.json: {other}"),
    }
}

fn seat_slot(value: &serde_json::Value) -> &'static str {
    match value.as_str().unwrap() {
        "$seat" => "SeatSlot::Seat",
        "$other_seat" => "SeatSlot::OtherSeat",
        "$owner" => "SeatSlot::Owner",
        other => panic!("unexpected seat placeholder: {other}"),
    }
}

fn destination_template(value: &serde_json::Value) -> String {
    if let Some(s) = value.as_str() {
        return match s {
            "play" => "DestinationTemplate::Play".to_owned(),
            "resolve" => "DestinationTemplate::Resolve".to_owned(),
            "battlefield" => "DestinationTemplate::Battlefield".to_owned(),
            "stack" => "DestinationTemplate::Stack".to_owned(),
            other => panic!("unexpected destination string: {other}"),
        };
    }
    let obj = value
        .as_object()
        .expect("destination must be string or object");
    assert_eq!(
        obj.len(),
        1,
        "destination object must have one key: {value}"
    );
    let (zone, seat) = obj.iter().next().unwrap();
    let slot = seat_slot(seat);
    match zone.as_str() {
        "hand" => format!("DestinationTemplate::Hand({slot})"),
        "library" => format!("DestinationTemplate::Library({slot})"),
        "graveyard" => format!("DestinationTemplate::Graveyard({slot})"),
        "exile" => format!("DestinationTemplate::Exile({slot})"),
        "sideboard" => format!("DestinationTemplate::Sideboard({slot})"),
        other => panic!("unexpected destination zone: {other}"),
    }
}

fn position_template(value: Option<&serde_json::Value>) -> &'static str {
    let Some(value) = value else {
        return "PositionTemplate::Top";
    };
    if let Some(s) = value.as_str() {
        return match s {
            "top" => "PositionTemplate::Top",
            "bottom" => "PositionTemplate::Bottom",
            other => panic!("unexpected position string: {other}"),
        };
    }
    if value.get("nth").and_then(serde_json::Value::as_str) == Some("$number") {
        return "PositionTemplate::Nth";
    }
    panic!("unexpected position template: {value}");
}

fn adjustment_template(body: &serde_json::Value) -> String {
    if let Some(add) = body.get("add") {
        return match add {
            serde_json::Value::Number(n) => {
                format!("AdjustmentTemplate::AddFixed({})", n.as_i64().unwrap())
            }
            serde_json::Value::String(s) if s == "$number" => {
                "AdjustmentTemplate::AddNumber".to_owned()
            }
            other => panic!("unexpected add value: {other}"),
        };
    }
    if let Some(set) = body.get("set") {
        assert_eq!(set.as_str(), Some("$number"), "unexpected set value: {set}");
        return "AdjustmentTemplate::SetNumber".to_owned();
    }
    panic!("adjustment must have add or set: {body}");
}

fn count_template(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Number(n) => format!("CountTemplate::Fixed({})", n.as_u64().unwrap()),
        serde_json::Value::String(s) if s == "$number" => "CountTemplate::Number".to_owned(),
        other => panic!("unexpected count template: {other}"),
    }
}

fn portion_template(value: &serde_json::Value) -> &'static str {
    if value.as_str() == Some("all") {
        return "PortionTemplate::All";
    }
    if value.get("top").and_then(serde_json::Value::as_str) == Some("$number") {
        return "PortionTemplate::TopNumber";
    }
    if value.get("bottom").and_then(serde_json::Value::as_str) == Some("$number") {
        return "PortionTemplate::BottomNumber";
    }
    panic!("unexpected portion template: {value}");
}

/// `snake_case` as `CamelCase`: the name of the variant a value of the commands file names.
fn camel(snake: &str) -> String {
    snake
        .split(['_', '-'])
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_ascii_uppercase().to_string() + chars.as_str()
            })
        })
        .collect()
}

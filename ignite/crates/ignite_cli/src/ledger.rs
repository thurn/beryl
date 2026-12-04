//! `ignite ledger [--hours <n>]` prints the fleet's accounts over the last `n` hours from the
//! hub's `GET /ledger` (`ignite_hub::routes::ledger`), so any machine can read them. Each part's
//! name and heading is a line of its own, with the part's lines under it; `--json` prints the
//! hub's reply instead. It talks to the hub directly, so it works while the daemon is down.

use std::fmt::Write as _;

use serde_json::Value;

use ignite_core::protocol::client::{Exit, Reply};

use crate::client::session_from_env;
use crate::ticket::Hub;
use crate::ticket::http::{Failure, Result};

pub fn run(hours: f64) -> Reply {
    let env = |name: &str| std::env::var(name).ok();
    let actor = session_from_env(env).map_or_else(|| "ignite".to_owned(), |s| s.to_string());
    let cwd = std::env::current_dir().unwrap_or_default();
    Hub::load(&cwd, actor, env)
        .and_then(|hub| execute(&hub, hours))
        .unwrap_or_else(Failure::into_reply)
}

fn execute(hub: &Hub, hours: f64) -> Result<Reply> {
    let value = hub
        .get(&["ledger"], &[("hours", hours.to_string())])?
        .json()?;
    Ok(Reply {
        exit: Exit::Success,
        text: text(&value),
        json: Some(value),
        handle: None,
    })
}

/// The reply as the vizier reads it: `<name>: <heading>`, then the part's lines.
fn text(reply: &Value) -> String {
    let mut text = String::new();
    for part in reply["parts"].as_array().into_iter().flatten() {
        let name = part["name"].as_str().unwrap_or_default();
        let _ = writeln!(
            text,
            "{name}: {}",
            part["title"].as_str().unwrap_or_default()
        );
        for line in part["lines"].as_array().into_iter().flatten() {
            let _ = writeln!(text, "{}", line.as_str().unwrap_or_default());
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn each_part_prints_its_name_and_heading_then_its_lines() {
        let reply = json!({"hours": 24.0, "parts": [
            {"name": "mix", "title": "last 24 h: worker-hours", "lines": ["epic work 1.0 h"], "data": []},
            {"name": "costly", "title": "the ten", "lines": ["unavailable: no such table"], "data": null},
        ]});
        assert_eq!(
            super::text(&reply),
            "mix: last 24 h: worker-hours\nepic work 1.0 h\ncostly: the ten\nunavailable: no such table\n"
        );
    }
}

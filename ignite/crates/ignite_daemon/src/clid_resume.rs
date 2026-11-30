//! Build the next worker prompt from its pending messages and durable command results.

use std::fmt::Write as _;

use ignite_core::protocol::client::Reply;
use ignite_core::traits::Result;
use ignite_store::local::rows::{CliMessage, CliSlot, CliTurn};
use ignite_store::local::{cli_slots as store, cli_verb_results, handles};
use rusqlite::Connection;

use super::CliDaemon;

const EXCERPT_BYTES: usize = 1200;
const EXCERPTS_PER_TURN: usize = 4;

impl CliDaemon {
    /// The next turn and IDs of the messages it will deliver. Both are recorded together
    /// before launch so recovery starts with the same prompt.
    pub(super) fn next_turn(&self, row: &CliSlot) -> Result<Option<(CliTurn, Vec<i64>)>> {
        let session = row.session.clone().unwrap_or_default();
        let (waiting, results) = self.database(|conn| {
            Ok((
                store::undelivered(conn, &session)?,
                result_prompts(conn, row, &session)?,
            ))
        })?;
        let planned = row.next_prompt.clone().unwrap_or_default();
        let (urgent, other): (Vec<_>, Vec<_>) = waiting
            .iter()
            .filter(|message| !planned.contains(&message.text))
            .partition(|message| message.urgent != 0);
        let prompt_for = |messages: Vec<&CliMessage>| {
            let texts: Vec<String> = messages.into_iter().map(|m| m.text.clone()).collect();
            (self.rules.prompt)(&texts)
        };
        let prompt = [
            prompt_for(urgent),
            Some(planned).filter(|prompt| !prompt.is_empty()),
            results,
            prompt_for(other),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n\n");
        if prompt.is_empty() {
            return Ok(None);
        }
        let turn = CliTurn {
            session,
            turn: row.turn + 1,
            app: row.app.clone(),
            slot: row.slot,
            ticket: row.ticket.clone(),
            prompt,
            state: "starting".to_owned(),
            run: None,
            started_at: Some(self.now().to_string()),
            ended_at: None,
            exit: None,
            end_kind: None,
            transcript: None,
            model: None,
            cli_version: None,
            cost_usd: None,
            lines_applied: 0,
        };
        Ok(Some((
            turn,
            waiting.iter().map(|message| message.id).collect(),
        )))
    }
}

fn result_prompts(
    conn: &Connection,
    row: &CliSlot,
    session: &str,
) -> ignite_store::Result<Option<String>> {
    let mut results = cli_verb_results::replies(conn, session, row.turn)?;
    // A command can outlive its caller before it hands a handle back. The slot still knows
    // the handle it elected to wait for. Slots saved by older daemons already have a prompt.
    if row.next_prompt.as_deref() == Some("")
        && let Some(handle) = &row.wait_handle
        && !results.iter().any(|(id, _, _)| id == handle)
    {
        let result = handles::get(conn, handle)?;
        let (verb, reply) = result
            .filter(|result| {
                result.state != "running" && result.session.as_deref() == Some(session)
            })
            .map_or_else(
                || (String::new(), String::new()),
                |result| (result.verb, result.reply.unwrap_or_default()),
            );
        results.push((handle.clone(), verb, reply));
    }
    let prompts: Vec<_> = results
        .into_iter()
        .enumerate()
        .map(|(index, (id, verb, reply))| {
            result_prompt(&id, &verb, &reply, index < EXCERPTS_PER_TURN)
        })
        .collect();
    Ok((!prompts.is_empty()).then(|| prompts.join("\n\n")))
}

fn result_prompt(handle: &str, verb: &str, raw: &str, excerpt: bool) -> String {
    let Ok(reply) = serde_json::from_str::<Reply>(raw) else {
        return format!(
            "Ignite handle {handle} finished. Read its result with `ignite --detach wait {handle}`."
        );
    };
    let mut prompt = format!(
        "`ignite {verb} {handle}` finished (exit {}).",
        reply.exit.code()
    );
    let text: String = reply
        .text
        .trim()
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect();
    let truncated = text.len() > EXCERPT_BYTES;
    if excerpt && !text.is_empty() {
        let shown = if truncated {
            let head = text.floor_char_boundary(EXCERPT_BYTES * 3 / 4);
            let tail = text.ceil_char_boundary(text.len() - EXCERPT_BYTES / 4);
            format!(
                "{}\n[output omitted]\n{}",
                text[..head].trim_end(),
                text[tail..].trim_start()
            )
        } else {
            text
        };
        prompt.push_str("\nCommand output:\n");
        for line in shown.lines() {
            prompt.push_str("    ");
            prompt.push_str(line);
            prompt.push('\n');
        }
        prompt.pop();
    }
    if truncated || !excerpt || reply.json.is_some() {
        let _ = write!(
            prompt,
            "\nFull result if needed: `ignite --detach wait {handle}`."
        );
    }
    prompt
}

#[cfg(test)]
mod tests {
    use ignite_core::protocol::client::Exit;

    use super::*;

    #[test]
    fn failed_result_keeps_the_check_and_final_diagnostic_with_bounded_output() {
        let raw = serde_json::to_string(&Reply::text(
            Exit::CheckFailed,
            format!(
                "FAIL   lint:syntax\n{}\noutput   check.log",
                "中".repeat(EXCERPT_BYTES)
            ),
        ))
        .unwrap();
        let prompt = result_prompt("C-6", "check", &raw, true);
        assert!(prompt.contains("finished (exit 2)"));
        assert!(prompt.contains("FAIL   lint:syntax"));
        assert!(prompt.contains("output   check.log"));
        assert!(prompt.contains("ignite --detach wait C-6"));
        assert!(prompt.len() < EXCERPT_BYTES + 200);
    }
}

//! Bridges Ignite's launcher to the version-pinned native Codex Cloud client.

use std::collections::{BTreeMap, HashSet};
use std::error::Error;
use std::io::{self, Read};

use codex_cloud_client::{
    AddUserMessageRequest, Client, Credentials, EnvironmentSelection, HistoryQuery, ItemSummary,
    ListItemsRequest, ListTurnsRequest, MutationError, SubmissionMode, TurnStatus, TurnSummary,
    UserMessageInput,
};
use codex_http_client::{HttpClientFactory, OutboundProxyPolicy};
use codex_login::{AuthCredentialsStoreMode, AuthManager, AuthRouteConfig};
use serde::Deserialize;
use serde_json::{Value, json};

const ORIGIN: &str = "https://codex-cloud-backend.chatgpt.com";
const PROTOCOL: u32 = 1;
const CLIENT_VERSION: &str = "0.173.0";
const MAX_REQUEST_BYTES: u64 = 1 << 20;
const COMPLETED_SUMMARY_LIMIT: usize = 500;

#[derive(Deserialize)]
struct WireRequest {
    protocol: u32,
    client: String,
}

#[derive(Deserialize)]
struct Prewarm {
    environment: String,
    model: String,
}

#[derive(Deserialize)]
struct Submit {
    thread: String,
    message: String,
    text: String,
}

#[derive(Deserialize)]
struct Status {
    thread: String,
    message: Option<String>,
}

async fn connect() -> Result<Client, Box<dyn Error>> {
    let home = codex_utils_home_dir::find_codex_home()?;
    let factory = HttpClientFactory::new(OutboundProxyPolicy::RespectSystemProxy);
    let manager = AuthManager::shared(
        home.into_path_buf(),
        false,
        AuthCredentialsStoreMode::Auto,
        None,
        None,
        Default::default(),
        AuthRouteConfig::from_http_client_factory(factory),
    )
    .await;
    let (auth, factory) = manager
        .auth_with_http_client_factory()
        .await
        .filter(|(auth, _)| auth.is_chatgpt_auth() && !auth.is_fedramp_account())
        .ok_or("sign in to Codex with a ChatGPT account on the launcher")?;
    let account = auth
        .get_account_id()
        .ok_or("select a ChatGPT account in Codex")?;
    let credentials = Credentials::new(&auth.get_token()?, &account)?;
    Ok(Client::new(&factory, ORIGIN, credentials)?)
}

/// Resolve a saved environment name on the launcher's selected account. Stable IDs can be
/// configured directly for installations with duplicate names.
async fn saved_environment(client: &Client, selection: String) -> Result<String, Box<dyn Error>> {
    if selection
        .rsplit('~')
        .next()
        .is_some_and(|id| id.starts_with("asenvcfg_"))
    {
        return Ok(selection);
    }
    let environments = client.list_saved_environments().await?;
    let mut matches = environments
        .into_iter()
        .filter(|entry| entry.name == selection);
    let matching = matches
        .next()
        .ok_or_else(|| format!("no saved Codex Cloud environment named {selection}"))?;
    if matches.any(|entry| entry.id != matching.id) {
        return Err(
            format!("multiple environments named {selection}; configure a saved ID").into(),
        );
    }
    Ok(matching.id)
}

/// Check user message IDs without reading or printing their text. The server allocates and
/// deduplicates these IDs independently of the turn ID.
async fn was_admitted(
    client: &Client,
    thread: &str,
    message: &str,
) -> Result<bool, Box<dyn Error>> {
    let mut request = ListItemsRequest {
        thread_id: thread.to_owned(),
        turn_id: None,
        page: HistoryQuery {
            limit: Some(100),
            ..HistoryQuery::default()
        },
    };
    let mut seen = HashSet::new();
    loop {
        let page = client.list_items(&request).await?;
        if page.data.iter().any(|item| {
            matches!(&item.summary, Some(ItemSummary::UserMessage { client_id: Some(id), .. }) if id == message)
        }) {
            return Ok(true);
        }
        let Some(cursor) = page.next_cursor else {
            return Ok(false);
        };
        if !seen.insert(cursor.clone()) {
            return Err("Codex repeated a history page".into());
        }
        request.page.cursor = Some(cursor);
    }
}

async fn status(client: &Client, request: Status) -> Result<Value, Box<dyn Error>> {
    let page = client
        .list_turns(&ListTurnsRequest {
            thread_id: request.thread.clone(),
            page: HistoryQuery {
                limit: Some(1),
                ..HistoryQuery::default()
            },
        })
        .await?;
    let latest_turn = page.data.first().map(|turn| &turn.summary);
    let mut turn = turn_status(latest_turn)?;
    if let Some(summary) = latest_turn.filter(|s| s.status == TurnStatus::Completed)
        && let Ok(items) = client
            .list_items(&ListItemsRequest {
                thread_id: request.thread.clone(),
                turn_id: Some(summary.id.clone()),
                page: HistoryQuery {
                    limit: Some(30),
                    ..HistoryQuery::default()
                },
            })
            .await
        && let Some(text) =
            completed_summary(items.data.iter().filter_map(|item| item.summary.as_ref()))
    {
        turn["summary"] = json!(text);
    }
    let admitted = match request.message {
        Some(message) => Some(was_admitted(client, &request.thread, &message).await?),
        None => None,
    };
    Ok(json!({"turn": turn, "admitted": admitted}))
}

/// Native turn timing is available even when the history has no visible agent output.
fn turn_status(summary: Option<&TurnSummary>) -> Result<Value, Box<dyn Error>> {
    let Some(summary) = summary else {
        return Ok(json!({"state": "idle"}));
    };
    let mut turn = match summary.status {
        TurnStatus::Completed => json!({"state": "completed"}),
        TurnStatus::InProgress => json!({"state": "running"}),
        TurnStatus::Interrupted => json!({"state": "failed", "reason": "turn interrupted"}),
        // The service's free-form errors can contain user input, including the launch code.
        TurnStatus::Failed => json!({"state": "failed", "reason": "turn failed in Codex Cloud"}),
        TurnStatus::Unknown(_) => return Err("Codex returned an unknown turn state".into()),
    };
    turn["id"] = json!(summary.id);
    turn["started_at_s"] = json!(summary.started_at);
    turn["completed_at_s"] = json!(summary.completed_at);
    turn["duration_ms"] = json!(summary.duration_ms);
    Ok(turn)
}

/// Native history is available even before the worker claims and can report to Ignite.
async fn progress(client: &Client, thread: String) -> Result<Value, Box<dyn Error>> {
    let page = client
        .list_items(&ListItemsRequest {
            thread_id: thread,
            turn_id: None,
            page: HistoryQuery {
                limit: Some(30),
                ..HistoryQuery::default()
            },
        })
        .await?;
    let mut item_counts = BTreeMap::new();
    for item in &page.data {
        let kind = match &item.summary {
            Some(ItemSummary::UserMessage { .. }) => "user_message",
            Some(ItemSummary::AgentMessage { .. }) => "agent_message",
            Some(ItemSummary::Reasoning { .. }) => "reasoning",
            Some(ItemSummary::CommandExecution(_)) => "command",
            Some(ItemSummary::FileChange { .. }) => "file_change",
            None => "other",
        };
        *item_counts.entry(kind).or_insert(0) += 1;
    }
    let lines = page.data.iter().rev().filter_map(|item| {
        let detail = match item.summary.as_ref()? {
            ItemSummary::AgentMessage { text, .. } => json!({"message": excerpt(text, 6000)}),
            ItemSummary::CommandExecution(command) => json!({
                "command": excerpt(&command.command, 600),
                "output": command.aggregated_output.as_deref().map(|out| excerpt(out, 2500)),
                "status": format!("{:?}", command.status),
                "exit": command.exit_code,
                "milliseconds": command.duration_ms,
            }),
            _ => return None,
        };
        Some(json!({"turn": item.turn_id, "started_at_ms": item.started_at_ms, "detail": detail}))
    }).collect::<Vec<_>>();
    Ok(json!({
        "progress": lines,
        "recent_items": {
            "counts": item_counts,
            "last_started_at_ms": page.data.iter().filter_map(|item| item.started_at_ms).max(),
            "last_completed_at_ms": page.data.iter().filter_map(|item| item.completed_at_ms).max(),
        }
    }))
}

/// Pick a bounded, scrubbed summary from a completed turn's items (ordered newest first).
fn completed_summary<'a>(summaries: impl IntoIterator<Item = &'a ItemSummary>) -> Option<String> {
    let mut command_fallback = None;
    for summary in summaries {
        match summary {
            ItemSummary::AgentMessage { text, .. } => {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    return Some(excerpt(trimmed, COMPLETED_SUMMARY_LIMIT));
                }
            }
            ItemSummary::CommandExecution(command) if command_fallback.is_none() => {
                let output = command
                    .aggregated_output
                    .as_deref()
                    .map(str::trim)
                    .filter(|out| !out.is_empty());
                let non_zero = command.exit_code.filter(|&code| code != 0);
                command_fallback = match (output, non_zero) {
                    (Some(out), Some(code)) => Some(format!("exit {code}: {out}")),
                    (Some(out), None) => Some(out.to_owned()),
                    (None, Some(code)) => Some(format!("exit {code}: {}", command.command.trim())),
                    (None, None) => None,
                };
            }
            _ => {}
        }
    }
    command_fallback.map(|text| excerpt(&text, COMPLETED_SUMMARY_LIMIT))
}

/// Keep Ignite's launch code and work credentials out of operator output.
fn excerpt(text: &str, limit: usize) -> String {
    let mut redacted = String::new();
    let mut rest = text;
    while let Some((offset, prefix)) = ["igcc_", "igcw_", "igcr_"]
        .iter()
        .filter_map(|prefix| rest.find(prefix).map(|offset| (offset, prefix)))
        .min_by_key(|(offset, _)| *offset)
    {
        let start = offset + prefix.len();
        redacted.push_str(&rest[..start]);
        let secret_len = rest[start..]
            .bytes()
            .take_while(u8::is_ascii_hexdigit)
            .count();
        if secret_len > 0 {
            redacted.push_str("[redacted]");
        }
        rest = &rest[start + secret_len..];
    }
    redacted.push_str(rest);
    redacted.chars().take(limit).collect()
}

async fn submit(client: &Client, request: Submit) -> Value {
    let result = client
        .add_user_message(&AddUserMessageRequest {
            thread_id: request.thread,
            client_user_message_id: request.message,
            input: vec![UserMessageInput::Text {
                text: request.text,
                text_elements: Vec::new(),
            }],
            turn_trigger: None,
            model: None,
            effort: None,
            service_tier: None,
            mode: SubmissionMode::StartIfIdle,
            shared_access: false,
        })
        .await;
    match result {
        Ok(_) => json!({}),
        Err(MutationError::InvalidRequest) => {
            json!({"error": "invalid submission", "outcome": "rejected"})
        }
        Err(error) => json!({"error": error.to_string(), "outcome": "unknown"}),
    }
}

async fn call(operation: &str) -> Result<Value, Box<dyn Error>> {
    let request = if operation == "environments" {
        Vec::new()
    } else {
        let mut input = Vec::new();
        io::stdin()
            .take(MAX_REQUEST_BYTES + 1)
            .read_to_end(&mut input)?;
        if input.len() as u64 > MAX_REQUEST_BYTES {
            return Err("adapter request exceeds 1 MiB".into());
        }
        let version: WireRequest = parse(&input)?;
        if version.protocol != PROTOCOL || version.client != CLIENT_VERSION {
            return Err("unsupported adapter protocol or client version".into());
        }
        input
    };
    let client = connect().await?;
    match operation {
        "prewarm" => {
            let Prewarm { environment, model } = parse(&request)?;
            let activation = client
                .prewarm_thread(
                    Some(model.clone()),
                    None,
                    Some(EnvironmentSelection::Saved(
                        saved_environment(&client, environment).await?,
                    )),
                )
                .await?;
            if activation.model != model {
                return Err(format!(
                    "Codex selected model {}, expected {model}",
                    activation.model
                )
                .into());
            }
            Ok(json!({"thread": activation.thread.id, "model": activation.model}))
        }
        "submit" => Ok(submit(&client, parse(&request)?).await),
        "status" => status(&client, parse(&request)?).await,
        "progress" => progress(&client, parse::<Status>(&request)?.thread).await,
        "environments" => Ok(
            json!({"environments": client.list_saved_environments().await?
            .into_iter().map(|entry| json!({"id": entry.id, "name": entry.name})).collect::<Vec<_>>() }),
        ),
        _ => Err("expected prewarm, submit, status, progress, or environments".into()),
    }
}

fn parse<T: serde::de::DeserializeOwned>(data: &[u8]) -> Result<T, Box<dyn Error>> {
    serde_json::from_slice(data).map_err(|_| "invalid adapter request".into())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let operation = std::env::args().nth(1).unwrap_or_default();
    let mut reply = call(&operation)
        .await
        .unwrap_or_else(|error| json!({"error": error.to_string()}));
    let ok = reply.get("error").is_none();
    reply["ok"] = json!(ok);
    reply["protocol"] = json!(PROTOCOL);
    reply["client"] = json!(CLIENT_VERSION);
    println!("{reply}");
    if ok {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use codex_cloud_client::{
        CommandExecutionSource, CommandSummary, ItemStatus, ItemSummary, TurnFailure,
    };

    use super::{TurnStatus, TurnSummary, completed_summary, excerpt, turn_status};

    fn command_item(command: &str, output: Option<&str>, exit_code: Option<i64>) -> ItemSummary {
        ItemSummary::CommandExecution(CommandSummary {
            id: "cmd-1".to_owned(),
            command: command.to_owned(),
            cwd: "/workspace".to_owned(),
            actions: Vec::new(),
            source: CommandExecutionSource::Agent,
            aggregated_output: output.map(str::to_owned),
            duration_ms: Some(10),
            exit_code,
            status: ItemStatus::Completed,
        })
    }

    fn agent_item(text: &str) -> ItemSummary {
        ItemSummary::AgentMessage {
            id: "msg-1".to_owned(),
            text: text.to_owned(),
            phase: None,
            questions: None,
        }
    }

    #[test]
    fn codes_and_tokens_are_scrubbed_before_truncating() {
        let text = "run igcc_01234; write igcw_ABCD and igcr_ffee, see igcc_";
        assert_eq!(excerpt(text, 16), "run igcc_[redact");
        assert_eq!(
            excerpt(text, 100),
            "run igcc_[redacted]; write igcw_[redacted] and igcr_[redacted], see igcc_"
        );
    }

    #[test]
    fn a_failed_turn_reports_timing_without_provider_error_details() {
        let summary = TurnSummary {
            id: "turn-1".to_owned(),
            status: TurnStatus::Failed,
            started_at: Some(123),
            completed_at: Some(125),
            duration_ms: Some(2_000),
            error: Some(TurnFailure {
                message: "could not start using igcc_deadbeef".to_owned(),
                additional_details: None,
            }),
        };
        let status = turn_status(Some(&summary)).unwrap();
        assert_eq!(status["id"], "turn-1");
        assert_eq!(status["state"], "failed");
        assert_eq!(status["started_at_s"], 123);
        assert_eq!(status["completed_at_s"], 125);
        assert_eq!(status["duration_ms"], 2_000);
        assert!(!status.to_string().contains("igcc_"));
    }

    #[test]
    fn completed_summary_prefers_latest_non_empty_agent_message_and_scrubs_secrets() {
        let items = [
            agent_item("   \n  "),
            command_item("cargo test", Some("test failed"), Some(1)),
            agent_item(&format!(
                "  finished with igcc_deadbeef and igcw_1234 {}",
                "x".repeat(600)
            )),
            agent_item("older message"),
        ];
        let summary = completed_summary(&items).unwrap();
        assert_eq!(summary.chars().count(), 500);
        assert!(summary.starts_with("finished with igcc_[redacted] and igcw_[redacted] "));
        assert!(!summary.contains("deadbeef"));
        assert!(!summary.contains("1234"));
    }

    #[test]
    fn completed_summary_falls_back_to_latest_command_output_or_nonzero_exit() {
        let with_output = [
            command_item("true", None, Some(0)),
            command_item("ignite run", Some("  missing igcr_cafe01  "), Some(2)),
            command_item("echo hi", Some("older output"), Some(0)),
        ];
        assert_eq!(
            completed_summary(&with_output).as_deref(),
            Some("exit 2: missing igcr_[redacted]")
        );

        let without_output = [command_item("ignite run igcc_abcd", None, Some(127))];
        assert_eq!(
            completed_summary(&without_output).as_deref(),
            Some("exit 127: ignite run igcc_[redacted]")
        );

        let empty = [command_item("true", Some("   "), Some(0))];
        assert_eq!(completed_summary(&empty), None);
    }
}

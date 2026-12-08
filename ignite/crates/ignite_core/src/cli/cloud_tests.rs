use super::*;
use crate::ids::TicketId;
use crate::protocol::cloud::CloudProvider;

/// The whole output of a real launch turn, the command [`launch_command`] builds, which started
/// a cloud session from a routine whose prompt is [`ROUTINE_PROMPT`].
const LAUNCH: &str = include_str!("fixtures/cloud_launch.json");

fn program() -> Vec<String> {
    vec!["claude".to_owned()]
}

fn at(seconds: f64) -> Timestamp {
    Timestamp::EPOCH.plus_seconds(seconds)
}

#[test]
fn a_real_launch_turns_reply_is_its_session() {
    let reply = reply(LAUNCH);
    assert!(!reply.failed);
    assert!(reply.cost_usd.is_some_and(|cost| cost > 0.0));
    assert_eq!(
        session_in(&reply).unwrap().as_str(),
        "cse_013PYaBcF7nERGmV4xH7a2vX"
    );
}

#[test]
fn a_reply_that_is_not_one_session_id_fails_the_launch() {
    let reply_of = |text: &str| Reply {
        text: Some(text.to_owned()),
        failed: false,
        cost_usd: None,
    };
    for good in [
        "`cse_013PYaBcF7nERGmV4xH7a2vX`.",
        "session_id: cse_013PYaBcF7nERGmV4xH7a2vX",
        "`session_id`: `cse_013PYaBcF7nERGmV4xH7a2vX`",
        "SESSION_ID=cse_013PYaBcF7nERGmV4xH7a2vX",
    ] {
        assert_eq!(
            session_in(&reply_of(good)).unwrap().as_str(),
            "cse_013PYaBcF7nERGmV4xH7a2vX",
            "{good}"
        );
    }
    for bad in [
        "cse_short",
        "cse_013PYaBcF7nERGmV4xH7a2vX; rm -rf /",
        "The session is cse_013PYaBcF7nERGmV4xH7a2vX",
        "session_id: cse_013PYaBcF7nERGmV4xH7a2vX and more",
        "session_id cse_013PYaBcF7nERGmV4xH7a2vX",
        "session_id:",
        "--cloud",
        "",
    ] {
        let error = session_in(&reply_of(bad)).unwrap_err();
        assert!(error.contains("not a cloud session ID"), "{bad}: {error}");
    }
    let failed = Reply {
        text: Some("RemoteTrigger: 404 trigger not found".to_owned()),
        failed: true,
        cost_usd: None,
    };
    assert!(session_in(&failed).unwrap_err().contains("404"));
    assert_eq!(
        reply("not json\n"),
        Reply {
            failed: true,
            ..Reply::default()
        }
    );
}

#[test]
fn the_launch_command_is_the_designs_and_ends_with_its_prompt() {
    let command = launch_command(&program(), "claude-haiku-5-5", "trig_1");
    assert_eq!(
        command,
        [
            "claude",
            "-p",
            "--model",
            "claude-haiku-5-5",
            "--tools",
            "RemoteTrigger",
            "--allowedTools",
            "RemoteTrigger",
            "--system-prompt",
            LAUNCH_SYSTEM_PROMPT,
            "--output-format",
            "json",
            "Call RemoteTrigger run on trig_1",
        ]
    );
    let session = CloudSessionId::new("cse_013PYaBcF7nERGmV4xH7a2vX").unwrap();
    assert_eq!(
        send_command(&program(), &session),
        ["claude", "-p", "--cloud", "cse_013PYaBcF7nERGmV4xH7a2vX"]
    );
}

#[test]
fn a_routine_starts_sessions_on_its_tiers_model_without_the_extra_tools() {
    let cloud = CloudPool {
        launcher: "m".to_owned(),
        environment: "env_1".to_owned(),
        repository: "https://example.com/repository".to_owned(),
        skips: std::collections::BTreeMap::new(),
        refuse_paths: Vec::new(),
        offers: Vec::new(),
        cores: 4,
        tree_ceiling_gb: None,
        repack_paths: Vec::new(),
        reclaim: std::collections::BTreeMap::new(),
        outside_reclaim: std::collections::BTreeMap::new(),
        launch_tier: "haiku".to_owned(),
        program: "claude".to_owned(),
        listener: None,
        delegates: std::collections::BTreeMap::default(),
        codex: None,
    };
    let body = routine_body(&cloud, "light", "model-1", "staging", "u-1");
    let ccr = &body["job_config"]["ccr"];
    assert_eq!(ccr["environment_id"], "env_1");
    assert_eq!(
        ccr["events"][0]["data"]["message"]["content"],
        ROUTINE_PROMPT
    );
    assert_eq!(ccr["session_context"]["model"], "model-1");
    assert_eq!(
        ccr["session_context"]["sources"][0]["git_repository"]["url"],
        "https://example.com/repository"
    );
    assert_eq!(
        ccr["session_context"]["sources"][0]["git_repository"]["revision"],
        "staging"
    );
    assert_eq!(
        ccr["session_context"]["disallowed_tools"],
        json!(DISALLOWED_TOOLS)
    );
    assert_eq!(body["clear_mcp_connections"], true);
    let created = |text: &str| Reply {
        text: Some(text.to_owned()),
        failed: false,
        cost_usd: None,
    };
    assert_eq!(
        routine_in(&created("trig_01VgtdeaJ6BUA5cHB6B1SCN5")).as_deref(),
        Some("trig_01VgtdeaJ6BUA5cHB6B1SCN5")
    );
    assert_eq!(routine_in(&created("trig_x")), None);
}

#[test]
fn the_prompt_carries_the_code_and_no_ticket_text_and_messages_never_start_with_a_dash() {
    let launch = CloudLaunch {
        ticket: TicketId::new("T.1").unwrap(),
        tier: "light".to_owned(),
        code: "igcc_00ff".to_owned(),
        code_expires_at: at(900.0),
        listener: "https://hub.example:8444".to_owned(),
        provider: CloudProvider::Claude,
    };
    let prompt = ticket_prompt(&launch, &guide_opening());
    assert!(prompt.starts_with(MESSAGE_PREFIX), "{prompt}");
    assert!(prompt.contains("in the background"), "{prompt}");
    assert!(!prompt.contains("attached"), "{prompt}");
    // A Codex thread runs `ignite start` and every long command attached to its shell.
    let codex = codex_ticket_prompt(&launch, None, None);
    assert!(codex.contains("as an attached shell command"), "{codex}");
    assert!(
        codex.contains("wait for it to exit in this turn"),
        "{codex}"
    );
    assert!(!codex.contains("in the background"), "{codex}");
    assert!(codex.contains("--cloud-code igcc_00ff"), "{codex}");
    assert!(codex_wake_text("T.1").contains("keep waiting on it in this turn"));
    assert!(
        prompt.contains(
            "`ignite start T.1 --cloud-code igcc_00ff --cloud-hub https://hub.example:8444`"
        ),
        "{prompt}"
    );
    assert!(prompt.contains(&guide_opening()), "{prompt}");
    assert!(prompt.contains(DELIVERY), "{prompt}");
    assert!(DELIVERY.contains("pull request"), "{DELIVERY}");
    // The permission check of a cloud session reads the conversation, so the operator's
    // authority has to be in the prompt for a worker to make the edits its ticket calls for.
    assert!(prompt.contains(AUTHORITY), "{prompt}");
    let message = message_text("--now do this");
    assert!(message.starts_with(MESSAGE_PREFIX));
    assert!(message.ends_with("\n\n--now do this"));
    assert!(wake_text("T.1").starts_with(MESSAGE_PREFIX));
}

#[test]
fn a_silent_session_is_released_and_a_stalled_one_woken_once_then_released() {
    let fresh = Watched {
        prompted_at: at(0.0),
        code_expires_at: at(2000.0),
        claimed_at: None,
        last_post: None,
        last_progress: None,
        woken_at: None,
        running_since: None,
    };
    assert_eq!(watch(&fresh, at(1799.0)), Watch::Wait);
    assert!(matches!(watch(&fresh, at(1800.0)), Watch::Release(r) if r.contains("30 minutes")));
    // A session that claimed its ticket but whose digest never reached the hub is woken after
    // 30 minutes of silence from its claim, and only then given back.
    let claimed_silent = Watched {
        claimed_at: Some(at(1000.0)),
        ..fresh
    };
    assert_eq!(watch(&claimed_silent, at(2799.0)), Watch::Wait);
    assert_eq!(watch(&claimed_silent, at(2800.0)), Watch::Wake);
    let claimed = Watched {
        claimed_at: Some(at(30.0)),
        last_post: Some(at(60.0)),
        ..fresh
    };
    assert_eq!(watch(&claimed, at(1000.0)), Watch::Wait);
    let unclaimed_but_posting = Watched {
        claimed_at: None,
        ..claimed
    };
    assert!(
        matches!(watch(&unclaimed_but_posting, at(2000.0)), Watch::Release(r) if r.contains("code"))
    );
    assert_eq!(watch(&claimed, at(1859.0)), Watch::Wait);
    assert_eq!(watch(&claimed, at(1860.0)), Watch::Wake);
    let woken = Watched {
        woken_at: Some(at(1860.0)),
        ..claimed
    };
    assert_eq!(watch(&woken, at(3659.0)), Watch::Wait);
    assert!(matches!(watch(&woken, at(3660.0)), Watch::Release(r) if r.contains("wake")));
    let answered = Watched {
        last_post: Some(at(2000.0)),
        ..woken
    };
    assert_eq!(watch(&answered, at(3660.0)), Watch::Wait);
    assert_eq!(watch(&answered, at(3800.0)), Watch::Wake);
}

/// A claimed Codex thread whose turn is running counts as active for two hours from the turn's
/// start, never past the work token's life, and only once claimed; past the window the silence
/// rules apply as they would with no turn at all.
#[test]
fn a_running_codex_turn_holds_its_claim_for_two_hours_from_its_start() {
    let running = Watched {
        prompted_at: at(0.0),
        code_expires_at: at(1800.0),
        claimed_at: Some(at(300.0)),
        last_post: None,
        last_progress: None,
        woken_at: None,
        running_since: Some(at(10.0)),
    };
    let silent = Watched {
        running_since: None,
        ..running
    };
    assert_eq!(watch(&silent, at(2100.0)), Watch::Wake);
    assert_eq!(watch(&running, at(2100.0)), Watch::Wait);
    assert_eq!(
        watch(&running, at(10.0 + LONG_COMMAND_S - 1.0)),
        Watch::Wait
    );
    assert_eq!(watch(&running, at(10.0 + LONG_COMMAND_S)), Watch::Wake);
    // A start the launcher's clock has not reached yet is not trusted.
    let future = Watched {
        running_since: Some(at(5000.0)),
        ..running
    };
    assert_eq!(watch(&future, at(2100.0)), Watch::Wake);
    // Nor does a turn hold a ticket past the work token's life.
    let late = Watched {
        running_since: Some(at(300.0 + SESSION_S - 60.0)),
        ..running
    };
    assert_eq!(watch(&late, at(300.0 + SESSION_S - 1.0)), Watch::Wait);
    assert_eq!(watch(&late, at(300.0 + SESSION_S)), Watch::Wake);
    // Before the claim, the code's expiry and the first-post rule still apply.
    let unclaimed = Watched {
        claimed_at: None,
        ..running
    };
    assert!(matches!(watch(&unclaimed, at(1800.0)), Watch::Release(r) if r.contains("code")));
}

/// An attached `ignite` verb's progress reports count as posts after the claim, so a session
/// waiting on a long landing keeps its ticket past the two hours of a running turn. Once the
/// reports stop, the silence rules wake it and then give the ticket back; a report from before
/// the claim, or past the work token's life, counts for nothing.
#[test]
fn progress_from_an_attached_verb_holds_a_claim_until_it_stops() {
    let claimed = Watched {
        prompted_at: at(0.0),
        code_expires_at: at(1800.0),
        claimed_at: Some(at(300.0)),
        last_post: Some(at(400.0)),
        last_progress: None,
        woken_at: None,
        running_since: Some(at(10.0)),
    };
    let three_hours = at(10.0 + LONG_COMMAND_S + 3600.0);
    assert_eq!(watch(&claimed, three_hours), Watch::Wake);
    let reporting = Watched {
        last_progress: Some(at(10.0 + LONG_COMMAND_S + 3300.0)),
        ..claimed
    };
    assert_eq!(watch(&reporting, three_hours), Watch::Wait);
    // A report wakes nothing for 30 minutes, and answers a wake message already sent.
    let stale = reporting.last_progress.unwrap().plus_seconds(STALL_S);
    assert_eq!(watch(&reporting, stale), Watch::Wake);
    let woken = Watched {
        woken_at: Some(at(10.0 + LONG_COMMAND_S + 1800.0)),
        ..reporting
    };
    assert_eq!(watch(&woken, three_hours), Watch::Wait);
    let woken_after = Watched {
        woken_at: Some(stale),
        ..reporting
    };
    assert!(matches!(
        watch(&woken_after, stale.plus_seconds(STALL_S)),
        Watch::Release(r) if r.contains("wake")
    ));
    // Reports before the claim or past the work token's life are not the claim's activity.
    let before_claim = Watched {
        last_progress: Some(at(200.0)),
        running_since: None,
        ..claimed
    };
    assert_eq!(watch(&before_claim, at(400.0 + STALL_S)), Watch::Wake);
    let past_token = Watched {
        last_progress: Some(at(300.0 + SESSION_S)),
        ..claimed
    };
    assert_eq!(
        watch(&past_token, at(300.0 + SESSION_S + 60.0)),
        Watch::Wake
    );
    // Before the claim, a report keeps nothing: the code's expiry still applies.
    let unclaimed = Watched {
        claimed_at: None,
        last_progress: Some(at(1700.0)),
        ..claimed
    };
    assert!(matches!(watch(&unclaimed, at(1800.0)), Watch::Release(r) if r.contains("code")));
}

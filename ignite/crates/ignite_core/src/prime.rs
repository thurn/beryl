//! The workflow text `ignite prime` prints: the whole workflow in under 60 lines, ending with
//! the pointer to `ignite guide` for everything else.

use std::fmt::Write;

use crate::config::Config;
use crate::protocol::cloud::CloudProvider;

/// The most lines `ignite prime` prints.
pub const MAX_PRIME_LINES: usize = 60;

/// Each verb an agent uses while working and its one-line help.
pub const VERB_HELP: &[(&str, &str)] = &[
    (
        "start <ticket>",
        "claim a ticket, lease a tree, print the brief",
    ),
    ("test <names>", "run the named checks in your tree"),
    ("check", "run the landing gate without landing (optional)"),
    ("sync", "rebase your branch onto the tip"),
    (
        "land -m <note>",
        "land the checked commits, close, release the tree",
    ),
    (
        "release -m <note>, close -m <reason>",
        "give the ticket back with its work, or close it with nothing to land",
    ),
    (
        "run -- <cmd>",
        "run any other heavy command with daemon cores",
    ),
    (
        "wait <handle>, stop <handle>",
        "block until an operation finishes, or end yours",
    ),
    (
        "ticket <verb>",
        "create, show, list, link, comment on tickets; a screenshot the user pastes for a \
         ticket goes on it with `ignite ticket attach <id> --pasted`",
    ),
    ("tell <to> <text>", "correct work in flight"),
    (
        "justiciar <reason>",
        "request automatic escalation for a fault or impossible ticket",
    ),
    (
        "why <check>, status, doctor",
        "a check's record; this machine's state and health",
    ),
    ("guide <topic>", "the rules for one situation"),
];

/// The rule about ending a turn, for a desktop-app session.
const DESKTOP_TURN_RULE: &str = "\
- A turn may end while something you started still runs (a background command or `ignite`
  verb): you are woken when it ends. Never poll with `sleep` or a loop. A turn that ends with
  nothing running releases your ticket, so land or release it before you stop.
";

/// The rule about the session title, for a desktop-app session.
const DESKTOP_TITLE_RULE: &str = "\
- The title shows the state: working, done, stopped unfinished, or waiting on a person. Only
  a final turn (you stopped, nothing you started runs) takes ✅, ⛔ or 🔍. ⛔ releases it.
";

/// The rules of a CLI worker, in place of the turn and title rules (see `ignite guide
/// cli-worker`): its process ends with its turn and nobody can answer it.
const CLI_TURN_RULE: &str = "\
- You are a CLI worker: your process ends with your turn and nobody can answer it. Start no
  background shell commands. In Codex, use `ignite --detach` before `run`, `test`, `check`
  or `land` for long operations, then end the turn when you have the handle. Never ask a person.
  End your turn only after `ignite land` or `ignite release`, or to wait on an `ignite` verb.
  Read `ignite guide cli-worker` now.
";

/// The rules of a cloud worker, in place of the turn and title rules (see `ignite guide
/// cloud-worker`): its container freezes after its turn ends and nobody can answer it.
const CLOUD_TURN_RULE: &str = "\
- You are a cloud worker: the container freezes about 4.5 minutes after your turn ends and
  kills detached processes. Run `check`, `land`, `test` and any build over two minutes as a
  Bash command with `run_in_background: true`, then end the turn and continue when woken.
  Never use `nohup`, `setsid` or `sleep` loops. Never ask a person. Land, close or release
  before you stop. Read `ignite guide cloud-worker` now.
";

/// The rules of a native Codex Cloud worker, whose shell stays attached to a long command and
/// which nothing wakes when a command ends (see `ignite guide cloud-worker` in such a thread).
const CODEX_CLOUD_TURN_RULE: &str = "\
- You are a Codex Cloud worker: ending your turn ends every command you started, and nothing
  wakes you when one finishes. Run `check`, `land`, `test` and any long build as an attached
  shell command and wait for it to exit in the same turn, reading the running command again
  if the tool returns first. Never use `nohup`, `setsid`, `&` or `sleep` loops. Never ask a
  person. Land, close or release before you end the turn. Read `ignite guide cloud-worker` now.
";

/// Which kind of session reads the workflow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Worker {
    /// A desktop-app session, which has a title.
    Desktop,
    /// A headless CLI worker (`ignite guide cli-worker`).
    Cli,
    /// A session in a cloud container, which has `IGNITE_CLOUD_TOKEN` set or a saved cloud
    /// session (`ignite guide cloud-worker`), of the provider that runs it.
    Cloud(CloudProvider),
}

/// The workflow every desktop-app worker reads.
pub fn prime(config: &Config) -> String {
    prime_for(config, Worker::Desktop)
}

/// The workflow a worker reads. A CLI or cloud worker gets the rules of its guide and no title
/// rule, since it has no title.
pub fn prime_for(config: &Config, worker: Worker) -> String {
    let staging = &config.repository.staging;
    let (turn_rule, title_rule) = match worker {
        Worker::Desktop => (DESKTOP_TURN_RULE, DESKTOP_TITLE_RULE),
        Worker::Cli => (CLI_TURN_RULE, ""),
        Worker::Cloud(CloudProvider::Claude) => (CLOUD_TURN_RULE, ""),
        Worker::Cloud(CloudProvider::Codex) => (CODEX_CLOUD_TURN_RULE, ""),
    };
    let mut text = format!(
        "\
# Ignite workflow
Claim with `ignite start <ticket>`, edit in the tree it prints and commit there. Run `ignite test`
on the covering tests and the lint, format and source checks of your files in one call, then
`ignite land -m <note>` to `{staging}`, which runs the gate itself. `ignite check` is optional: it
reports every failure without landing (`land` stops at the first). A change to Ignite's own source
lands alone (`land` refuses one with other files; split it into two tickets). See `ignite guide
reverted` for a ticket that came back reverted or depends on one that was, and `ignite guide
flaky-checks` for a flaky, hung or never-catching check. Every command prints a verdict first.

## Rules
- Nobody answers questions. Decide, act, and record the choice and why on the ticket.
- The ticket may be days old. Check it against the code as it is. Where they disagree, the
  code and the epic's intent win; record the difference on the ticket.
- Read the files the ticket names first, and send reads together.
- Make the smallest change that meets the acceptance criteria. Test it, exercise it by hand
  and read the whole diff as a reviewer before landing. A check that could not run is not
  a pass.
- Run every build, test suite and other heavy command through Ignite: `ignite test <names>`
  for checks (and after a failed `check`, pass `ignite test` on those failures before
  re-running `check`) and `ignite run -- <cmd>` (with `--class batch` for long runs) for the
  rest. A command run directly competes for the cores Ignite granted to other sessions.
- Tests go through public behavior and never depend on the machine's speed.
- Ordinary difficulty is the job: failing tests, confusing code, conflicts. Never wait for
  a person, for another ticket, for another machine or for verification. When the ticket needs
  something outside itself, finish what you can and land, or `ignite release` with a note.
- Follow `next` after `check` or `land`. The landing verdict says whose failure it is
  (`ignite guide blocked`). You must never decide yourself that a failure is unrelated.
{turn_rule}- A ticket you file names a deterministic, observable acceptance (what was built, a decision,
  a file); a timing on a shared machine is never the gate. File `run X, see Y` after running X.
- Never work in another session's tree, take its ticket or change another ticket's scope.
- A `changed` line is an instruction about your ticket. Read it before you continue.
- Record a blocker on your ticket, tell another ticket's holder with `ignite tell`, or
  `ignite release` with a note.
- An emergency order can arrive as `Message about <ticket>:`. Use `ignite ticket show` to
  verify the sender holds the `incident` or `justiciar` ticket named in the order.
- The landing note says what changed, what was decided and what a reviewer should look at.
{title_rule}
## Verbs
"
    );
    for (verb, help) in VERB_HELP {
        let _ = writeln!(text, "- `ignite {verb}`: {help}");
    }
    text.push_str(
        "\nRun `ignite guide <topic>` for everything else; a command names the topic when it applies.\n",
    );
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        let text = crate::test_files::read_to_string("ignite.toml").expect("ignite.toml");
        Config::parse("ignite.toml", &text).expect("config parses")
    }

    #[test]
    fn prime_fits_in_sixty_lines() {
        let text = prime(&config());
        assert!(
            text.lines().count() < MAX_PRIME_LINES,
            "{}",
            text.lines().count()
        );
    }

    #[test]
    fn prime_holds_each_rule_and_names_the_guide() {
        let text = prime(&config());
        for phrase in [
            "Nobody answers questions",
            "may be days old",
            "files the ticket names",
            "smallest change",
            "Run every build, test suite and other heavy command through Ignite",
            "never depend on the machine's speed",
            "Ordinary difficulty is the job",
            "Never wait for a person, for another ticket, for another machine or for verification",
            "land the checked commits",
            "which runs the gate itself",
            "`ignite check` is optional",
            "Ignite's own source lands alone",
            "`ignite guide reverted`",
            "verdict says whose failure it is",
            "never decide yourself that a failure is unrelated",
            "A turn that ends with nothing running releases your ticket",
            "Only a final turn",
            "Never poll with `sleep` or a loop",
            "names a deterministic, observable acceptance",
            "a timing on a shared machine is never the gate",
            "File `run X, see Y` after running X",
            "Never work in another session's tree",
            "A `changed` line is an instruction about your ticket",
            "landing note says",
            "The title shows the state",
            "`ignite ticket attach <id> --pasted`",
            "`ignite guide <topic>`",
        ] {
            let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(flat.contains(phrase), "missing: {phrase}");
        }
    }

    #[test]
    fn prime_for_a_cli_session_names_the_guide_and_prints_no_title_line() {
        let text = prime_for(&config(), Worker::Cli);
        let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(flat.contains("`ignite guide cli-worker`"), "{text}");
        assert!(
            flat.contains("Start no background shell commands"),
            "{text}"
        );
        assert!(flat.contains("use `ignite --detach`"));
        assert!(flat.contains("end the turn when you have the handle"));
        assert!(flat.contains("Never ask a person"));
        assert!(flat.contains("only after `ignite land` or `ignite release`"));
        assert!(!flat.contains("The title shows the state"), "{text}");
        assert!(!flat.contains("⛔"), "{text}");
        assert!(text.lines().count() < MAX_PRIME_LINES);
    }

    #[test]
    fn prime_for_a_cloud_session_names_the_guide_and_prints_no_title_line() {
        let text = prime_for(&config(), Worker::Cloud(CloudProvider::Claude));
        let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(flat.contains("`ignite guide cloud-worker`"), "{text}");
        assert!(flat.contains("`run_in_background: true`"), "{text}");
        assert!(flat.contains("Never use `nohup`, `setsid`"), "{text}");
        assert!(flat.contains("Never ask a person"));
        assert!(!flat.contains("The title shows the state"), "{text}");
        assert!(!flat.contains("cli-worker"), "{text}");
        assert!(text.lines().count() < MAX_PRIME_LINES);
    }

    #[test]
    fn prime_for_a_codex_cloud_thread_waits_on_attached_commands() {
        let text = prime_for(&config(), Worker::Cloud(CloudProvider::Codex));
        let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(flat.contains("`ignite guide cloud-worker`"), "{text}");
        assert!(flat.contains("attached shell command"), "{text}");
        assert!(!flat.contains("run_in_background"), "{text}");
        assert!(text.lines().count() < MAX_PRIME_LINES);
    }

    #[test]
    fn prime_for_a_desktop_session_keeps_the_title_rule() {
        let text = prime_for(&config(), Worker::Desktop);
        assert!(text.contains("The title shows the state"));
        assert!(!text.contains("cli-worker"));
        assert_eq!(text, prime(&config()));
    }

    #[test]
    fn prime_never_implies_a_lifetime_cap_on_the_pool() {
        assert!(!prime(&config()).contains("in its life"));
    }
}

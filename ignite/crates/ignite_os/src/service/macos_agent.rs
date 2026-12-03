//! Reading back what an agent's property list runs, so that one written by an older build can be
//! written again with this build's settings and nothing else changed ([`refreshed_daemon`],
//! [`refreshed_hub`]).
//!
//! The file is the one [`super::plist`] wrote, so this reads only that layout: one element per
//! line. A file it cannot read whole, such as one a person edited with another layout, reads
//! as `None` and is left alone.

/// What an agent runs, as its property list records it.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Recorded {
    pub program: Vec<String>,
    pub environment: Vec<(String, String)>,
    pub log: String,
}

/// The program, environment and log file of the property list `text`, in the order it lists
/// them, or `None` when any of the three is missing or not in [`super::plist`]'s layout.
pub(super) fn read(text: &str) -> Option<Recorded> {
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let after = |key: &str| {
        let wanted = format!("<key>{key}</key>");
        lines
            .iter()
            .position(|line| *line == wanted)
            .map(|at| &lines[at + 1..])
    };

    let mut program = Vec::new();
    let rest = after("ProgramArguments")?;
    if rest.first() != Some(&"<array>") {
        return None;
    }
    for line in &rest[1..] {
        if *line == "</array>" {
            break;
        }
        program.push(element(line, "string")?);
    }

    let mut environment = Vec::new();
    let rest = after("EnvironmentVariables")?;
    if rest.first() != Some(&"<dict>") {
        return None;
    }
    let mut pairs = rest[1..].iter();
    loop {
        let line = pairs.next()?;
        if *line == "</dict>" {
            break;
        }
        let name = element(line, "key")?;
        let value = element(pairs.next()?, "string")?;
        environment.push((name, value));
    }

    let log = element(after("StandardOutPath")?.first()?, "string")?;
    Some(Recorded {
        program,
        environment,
        log,
    })
}

/// The text of `<tag>text</tag>` on one line, with [`super::escape`]'s escapes undone.
fn element(line: &str, tag: &str) -> Option<String> {
    let inner = line
        .strip_prefix(&format!("<{tag}>"))?
        .strip_suffix(&format!("</{tag}>"))?;
    Some(
        inner
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    )
}

/// The daemon agent's property list as this build writes it, running the program that `text`
/// records through the launcher ([`super::launcher::wrapped`]) with the environment and log file
/// it records, or `None` when `text` already says that or cannot be read ([`read`]).
pub(super) fn refreshed_daemon(text: &str) -> Option<String> {
    let recorded = read(text)?;
    let current = super::plist(
        super::LABEL,
        super::Launch::KeepAlive,
        &super::launcher::wrapped(&recorded.program),
        &recorded.environment,
        std::path::Path::new(&recorded.log),
    );
    (current != text).then_some(current)
}

/// The hub agent's property list as this build writes it, with the program, environment and log
/// file that `text` records, or `None` when `text` already says that or cannot be read.
pub(super) fn refreshed_hub(text: &str) -> Option<String> {
    let recorded = read(text)?;
    let current = super::plist(
        super::HUB_LABEL,
        super::Launch::KeepAlive,
        &recorded.program,
        &recorded.environment,
        std::path::Path::new(&recorded.log),
    );
    (current != text).then_some(current)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::super::{HUB_LABEL, LABEL, Launch, plist};
    use super::{refreshed_daemon, refreshed_hub};

    /// A daemon agent written by a build whose agents were `Standard`, before the daemon's became
    /// `Interactive`.
    fn standard_daemon_agent(program: &[String], environment: &[(String, String)]) -> String {
        plist(
            LABEL,
            Launch::KeepAlive,
            program,
            environment,
            Path::new("/Users/x/Library/Logs/ignite.daemon.log"),
        )
        .replace("<string>Interactive</string>", "<string>Standard</string>")
    }

    #[test]
    fn an_agent_from_an_older_build_is_rewritten_keeping_its_program_and_environment() {
        let program = ["/opt/ignite/bin/current".to_owned(), "a<&b>".to_owned()];
        // Out of alphabetical order, as the install writes them, which must survive.
        let environment = [
            ("PATH".to_owned(), "/opt/homebrew/bin:/usr/bin".to_owned()),
            ("IGNITE_HOME".to_owned(), "/opt/ignite".to_owned()),
        ];
        let old = standard_daemon_agent(&program, &environment);
        let current = refreshed_daemon(&old).expect("the old agent is rewritten");
        let through_launcher = [
            "/opt/ignite/bin/launcher".to_owned(),
            "launch".to_owned(),
            program[0].clone(),
            program[1].clone(),
        ];
        assert_eq!(
            current,
            plist(
                LABEL,
                Launch::KeepAlive,
                &through_launcher,
                &environment,
                Path::new("/Users/x/Library/Logs/ignite.daemon.log"),
            )
        );
        assert!(current.contains("<string>Interactive</string>"));
        // Written once, it is current: the monitor does not reload the daemon on every run.
        assert_eq!(refreshed_daemon(&current), None);
    }

    #[test]
    fn an_agent_in_another_layout_is_left_alone() {
        let old = standard_daemon_agent(&["/opt/ignite/bin/current".to_owned()], &[]);
        assert_eq!(refreshed_daemon(&old.replace('\n', " ")), None);
        assert_eq!(refreshed_daemon(""), None);
    }

    /// A hub agent written before the hub's became `Interactive` is rewritten once, keeping its
    /// program and the listen addresses it starts with.
    #[test]
    fn a_standard_hub_agent_is_rewritten_as_interactive_once() {
        let program = ["/opt/ignite/bin/current".to_owned(), "hub".to_owned()];
        let environment = [("IGNITE_HUB_LISTEN".to_owned(), "127.0.0.1:7345".to_owned())];
        let log = Path::new("/Users/x/Library/Logs/ignite.hub.log");
        let current = plist(HUB_LABEL, Launch::KeepAlive, &program, &environment, log);
        assert!(current.contains("<key>ProcessType</key>\n  <string>Interactive</string>"));
        let old = current.replace("<string>Interactive</string>", "<string>Standard</string>");
        assert_eq!(refreshed_hub(&old).as_deref(), Some(current.as_str()));
        assert_eq!(refreshed_hub(&current), None);
    }
}

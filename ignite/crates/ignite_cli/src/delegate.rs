//! `ignite delegate <name> [args...]`: in a cloud session, has a fleet machine run the command
//! `[pool.cloud.delegates.<name>]` names, followed by `args`, and prints what it printed (see
//! `ignite_core::protocol::delegation`). The files the command named are saved under the
//! delegate's root folder in the container, and the output names them there.
//!
//! The command's own output goes to this command's standard output and standard error as it
//! printed them, and this command exits with its exit code (1 for any code above 1), so a
//! wrapper script can call it in place of the program.

use std::io::Write as _;

use ignite_core::config::Delegate;
use ignite_core::protocol::client::{Exit, Reply};
use ignite_daemon::delegate::session::{self, local_root};

/// `ignite delegate <name> [args...]`.
pub fn run(name: &str, args: &[String]) -> Reply {
    let cloud = match crate::cloud::session() {
        Ok(Some(cloud)) => cloud,
        Ok(None) => {
            return Reply::text(
                Exit::Usage,
                "failed   `ignite delegate` runs only in a cloud session; outside one, run the \
                 command itself",
            );
        }
        Err(reply) => return reply,
    };
    let delegate = match delegate(name) {
        Ok(delegate) => delegate,
        Err(reply) => return *reply,
    };
    // Checked here too, so a refusal costs no round trip; the machine checks again.
    if let Err(why) = delegate.check(args) {
        return Reply::text(Exit::Usage, format!("failed   {why}"));
    }
    let root = match local_root(&delegate) {
        Ok(root) => root,
        Err(error) => return Reply::text(Exit::Usage, format!("failed   {error}")),
    };
    let finished = match session::run(&cloud, name, args, &root) {
        Ok(finished) => finished,
        Err(error) => {
            let exit = match error {
                ignite_core::traits::Error::Unreachable(_) => Exit::Unreachable,
                _ => Exit::Usage,
            };
            return Reply::text(exit, format!("failed   {error}"));
        }
    };
    let result = &finished.result;
    let _ = std::io::stdout().write_all(finished.stdout().as_bytes());
    let mut stderr = std::io::stderr();
    let _ = stderr.write_all(result.stderr.as_bytes());
    if let Some(error) = &result.error {
        let _ = writeln!(stderr, "ignite delegate: on {}: {error}", result.machine);
    }
    let exit = match (result.exit, &result.error) {
        (Some(0), None) => Exit::Success,
        _ => Exit::Usage,
    };
    Reply::text(exit, String::new())
}

/// The delegate `name` from the nearest `ignite.toml`.
fn delegate(name: &str) -> Result<Delegate, Box<Reply>> {
    let cwd = std::env::current_dir().unwrap_or_default();
    let (file, text) =
        crate::ticket::http::find_config(&cwd).map_err(|f| Box::new(f.into_reply()))?;
    let config = ignite_core::config::Config::parse(&file.display().to_string(), &text)
        .map_err(|error| Box::new(Reply::text(Exit::Usage, format!("failed   {error}"))))?;
    let delegates = config
        .pool
        .cloud
        .map(|cloud| cloud.delegates)
        .unwrap_or_default();
    let names = delegates.keys().cloned().collect::<Vec<_>>().join(" ");
    delegates.get(name).cloned().ok_or_else(|| {
        Box::new(Reply::text(
            Exit::Usage,
            format!(
                "failed   `{name}` is not in [pool.cloud.delegates]; the delegates are: {}",
                if names.is_empty() { "none" } else { &names }
            ),
        ))
    })
}

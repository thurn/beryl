//! The cloud launcher: the loop the daemon on the machine `[pool.cloud] launcher` names runs to
//! ask the hub for cloud work on the cloud's behalf, start a cloud session for each ticket it is
//! given, and deliver messages to open sessions (see [`ignite_core::protocol::cloud`]).
//!
//! Each round does nothing yet: the loop exists so that the work, launch and message steps can be
//! filled in without changing where it runs.

use ignite_core::config::{CloudPool, Config};

/// What one round of the launcher did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Round {
    /// Nothing: no cloud work was asked for, and no session was started or sent a message.
    Idle,
}

/// The launcher of the machine it runs on.
#[derive(Clone, Debug)]
pub struct CloudLauncher {
    cloud: CloudPool,
}

impl CloudLauncher {
    /// The launcher for the machine named `hostname`, or `None` when `ignite.toml` has no
    /// `[pool.cloud]` or names another machine as its launcher. Hostnames are compared without
    /// regard to case, as [`Config::machine`] compares them.
    pub fn for_machine(config: &Config, hostname: &str) -> Option<CloudLauncher> {
        let cloud = config.pool.cloud.as_ref()?;
        cloud
            .launcher
            .eq_ignore_ascii_case(hostname)
            .then(|| CloudLauncher {
                cloud: cloud.clone(),
            })
    }

    /// The cloud's settings this launcher runs with.
    pub fn cloud(&self) -> &CloudPool {
        &self.cloud
    }

    /// Runs one round.
    pub fn round(&self) -> Round {
        Round::Idle
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_named_machine_launches_and_a_round_does_nothing_yet() {
        let base = "[repository]\nremote = \"origin\"\nstaging = \"staging\"\n\
                    master = \"master\"\ntrees = \"trees\"\nchecks = \"checks\"\n\
                    [hub]\nurl = \"http://localhost:1\"\nproject = \"test\"\n\
                    [gate]\nthreshold = 0.01\n[machine.launcher]\n";
        let config = Config::parse("ignite.toml", base).unwrap();
        assert!(CloudLauncher::for_machine(&config, "launcher").is_none());
        let text = format!(
            "{base}[pool.cloud]\nlauncher = \"launcher\"\nenvironment = \"env_1\"\n\
             repository = \"https://example.com/repo\"\nlaunch_tier = \"haiku\"\n"
        );
        let config = Config::parse("ignite.toml", &text).unwrap();
        let launcher = CloudLauncher::for_machine(&config, "LAUNCHER").unwrap();
        assert_eq!(launcher.cloud().cores, 4);
        assert_eq!(launcher.round(), Round::Idle);
        assert!(CloudLauncher::for_machine(&config, "other").is_none());
    }
}

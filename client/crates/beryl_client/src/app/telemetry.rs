//! Telemetry in the running app: the one `beryl_telemetry::Telemetry` of a run in which a person
//! plays, started before the feed exists so that a crash on the start screen has a spool to go
//! to, and held by the feed. The feed hands it the settings the player saves, which may change
//! the two switches, and gives it a bounded time to send what waits when the app exits or, on a
//! phone, is suspended.
//!
//! Starting telemetry also starts the crash reporter (`beryl_telemetry::crash`) when crash
//! reports have a destination. Its panic hook runs before the journal's, which `main` and, on a
//! phone, `log_errors_in` install earlier, and then calls it.
//!
//! A run nobody plays (`--agent`, `--replay`, `--table`, `--fixture`, a phone's stand-in game
//! or a replayed recording) starts none, so it writes and sends nothing.

use std::path::PathBuf;
use std::sync::Arc;

use app_client::command::Request;
use app_client::settings::Settings;
use app_client::{Client, Input};
use beryl_telemetry::constants::EXIT_FLUSH;
use beryl_telemetry::crash::JOURNAL_RECORDS;
use beryl_telemetry::facts::Facts;
use beryl_telemetry::{Consent, CrashReports, Reporter, Telemetry, Urls};

use crate::options::Options;

/// The update channel crash reports name as their environment. The release pipeline sets
/// `BERYL_CHANNEL`; a build made any other way is `development`.
const CHANNEL: &str = match option_env!("BERYL_CHANNEL") {
    Some(channel) => channel,
    None => "development",
};

/// The run's telemetry and crash reporter, or neither, the consent last applied to it, and
/// whether the client has been told that it has a destination.
pub struct Hooks {
    telemetry: Option<Telemetry>,
    /// Held, never read: panics are reported while it lives.
    _reporter: Option<Reporter>,
    consent: Consent,
    told: bool,
}

impl Hooks {
    /// No telemetry, for a run nobody plays.
    #[must_use]
    pub fn off() -> Self {
        Self {
            telemetry: None,
            _reporter: None,
            consent: Consent::default(),
            told: false,
        }
    }

    /// Starts telemetry over the data folder `data` with the switches in `settings` (both off
    /// when there are none), sending to `urls`, and reports panics into its spool.
    #[must_use]
    pub fn start(data: PathBuf, settings: Option<&Settings>, urls: Urls) -> Self {
        let consent = settings.map(consent).unwrap_or_default();
        let scrubber = beryl_shell::Scrubber::for_machine(&data);
        let telemetry = Telemetry::start(data, consent, urls);
        let commit = env!("BERYL_COMMIT");
        let mut facts = Facts::machine();
        facts.set_build(commit, CHANNEL);
        let reporter = telemetry.report_crashes(CrashReports {
            commit: commit.to_owned(),
            channel: CHANNEL.to_owned(),
            facts,
            scrub: Arc::new(move |value| scrubber.scrub_json(value)),
            recent: Arc::new(|| {
                serde_json::to_value(beryl_session::journal::recent(JOURNAL_RECORDS))
                    .unwrap_or_default()
            }),
        });
        Self {
            telemetry: Some(telemetry),
            _reporter: reporter,
            consent,
            told: false,
        }
    }

    /// The desktop run's telemetry, over the installed app's data folder, where the settings
    /// are read from, for a run in which the viewer plays.
    pub(super) fn for_run(options: &Options, settings: Option<&Settings>) -> Self {
        #[cfg(feature = "tools")]
        if options.fixture.is_some() {
            return Self::off();
        }
        if options.agent.is_some() || options.replay.is_some() || options.table.is_some() {
            return Self::off();
        }
        match beryl_shell::Dirs::for_installed_app(beryl_shell::Profile::current()) {
            Some(dirs) => Self::start(dirs.data, settings, Urls::from_constants()),
            None => Self::off(),
        }
    }

    /// A phone's live game's telemetry, over its data folder `data`, with the switches in the
    /// settings saved there. A stand-in game, which an agent plays, has none.
    pub(super) fn for_surface(data: PathBuf, stand_in: bool) -> Self {
        if stand_in {
            return Self::off();
        }
        let loaded = crate::settings::load(&data);
        if let Some(error) = &loaded.problem {
            eprintln!("beryl: the saved settings could not be read: {error}");
        }
        Self::start(data, loaded.settings.as_ref(), Urls::from_constants())
    }

    /// The telemetry, when the run has one.
    #[must_use]
    pub fn telemetry(&self) -> Option<&Telemetry> {
        self.telemetry.as_ref()
    }

    /// Tells `client`, once, that this run's telemetry has somewhere to send to, which lets it
    /// ask the Analytics question. A run with no telemetry, or one whose build has no
    /// destinations, says nothing, and the client never asks.
    pub fn tell(&mut self, client: &mut Client) {
        if self.told {
            return;
        }
        self.told = true;
        if self
            .telemetry
            .as_ref()
            .is_some_and(|telemetry| telemetry.urls().any_destination())
        {
            client.handle(Input::Telemetry(true));
        }
    }

    /// A request the client made: settings saved with a switch or the Analytics answer changed
    /// apply the new consent.
    pub fn request(&mut self, request: &Request) {
        let (Some(telemetry), Request::SaveSettings(settings)) = (&self.telemetry, request) else {
            return;
        };
        let consent = consent(settings);
        if consent != self.consent {
            self.consent = consent;
            telemetry.set_consent(consent);
        }
    }

    /// Gives the uploader [`EXIT_FLUSH`] to send what waits: when the app exits, and when a
    /// phone's app is suspended, since the system may end it without a word after that.
    pub fn flush(&self) {
        if let Some(telemetry) = &self.telemetry {
            telemetry.flush(EXIT_FLUSH);
        }
    }
}

/// The consent `settings` give: whether the Analytics prompt was answered, and the two
/// switches.
#[must_use]
pub fn consent(settings: &Settings) -> Consent {
    Consent {
        asked: settings.analytics_answered,
        crash_reports: settings.collect_crash_reports,
        gameplay_logs: settings.collect_gameplay_logs,
    }
}

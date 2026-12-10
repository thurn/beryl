//! The updater: a background thread that polls for a signed manifest, downloads the files of
//! the version it names by hash, and builds that version's folder.
//!
//! The thread polls when it starts and then every [`POLL_INTERVAL`], or sooner when asked
//! ([`Updater::check_now`]). A poll asks for the manifest of the host's interface major
//! ([`manifest::channel_path`], `<origin>/channel/<channel>/<platform>.json` for major 2) and the
//! signature beside it, with `If-None-Match` so that an unchanged manifest costs one empty
//! answer. A manifest is used only after every check in [`crate::manifest`] passes, so a refused
//! one writes nothing at all. Each file of group `base` that is not in `update/store/` is then
//! downloaded into `update/staging/<sha256>.part`, checked against its size and SHA-256, and
//! renamed into the store. Last, the version's folder is built from the store, with its
//! manifest written last ([`crate::assemble`]), and [`Updater::ready`] names it. Optional
//! groups use the signed manifests on disk and can arrive after their version is ready.
//!
//! A manifest may also offer a newer installed host ([`crate::host_replace`]). After each poll
//! the updater downloads its files when it should replace the running host, and installs it when
//! the app says the moment is safe ([`Signals::install_host`]).
//!
//! The updater never delays a match: the thread runs at the lowest scheduling class the caller
//! has (`start`), and while a game is in progress ([`Signals::set_playing`]) it pauses between
//! [`PIECE`]-sized pieces of a download.

use std::fmt;
use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use vellum_threads::{Handle, spawn_named};

use crate::current::{Accepted, Current};
use crate::download::{self, Got};
use crate::fetch::{Http, Request};
use crate::host_replace::RunningHost;
use crate::key::Keys;
use crate::manifest::{self, Manifest, Refusal};
use crate::paths::{Layout, MANIFEST, is_name};

mod groups;
mod host;
mod run;
pub use groups::{GroupOptions, ReadyFile, ReadyGroup};
use host::HostWork;

/// The update server's host name. Manifests and files are fetched from `https://<host>/`.
///
/// A build whose host is empty does not start the updater; a test passes its own origin through
/// [`Config`].
pub const UPDATE_HOST: &str = "releases.playvellum.com";

/// How long the updater waits between two polls when nothing asks it to check sooner.
pub const POLL_INTERVAL: Duration = Duration::from_mins(30);

/// The delay before the second try of a download that failed, which doubles with each failure
/// up to [`MAX_RETRY`].
pub const FIRST_RETRY: Duration = Duration::from_secs(5);

/// The longest delay between two tries of a download.
pub const MAX_RETRY: Duration = Duration::from_mins(30);

/// How much of a download is read and written at a time. Between two pieces the thread looks
/// at the stop flag and, while a game is in progress, pauses for [`PLAYING_PAUSE`].
pub const PIECE: usize = 256 << 10;

/// The pause between two pieces while a game is in progress, which holds a download to about
/// 1 MiB a second so that it never competes with the game for the disk.
pub const PLAYING_PAUSE: Duration = Duration::from_millis(250);

/// The largest manifest or signature the updater reads. A real manifest is a few kilobytes.
const MAX_MANIFEST_BYTES: u64 = crate::verify::MAX_MANIFEST_BYTES;

pub use crate::verify::platform;

/// What the updater needs to know: where to poll, which key to trust, where versions go, and
/// which version runs now.
#[derive(Clone, Debug)]
pub struct Config {
    /// The server's origin, such as `https://<host>`, with no `/` at the end.
    pub origin: String,
    /// The keys a manifest must be signed by.
    pub keys: Keys,
    /// The update folder.
    pub layout: Layout,
    /// This build's platform name ([`platform`]).
    pub platform: String,
    /// The major version of the host's C interface, which a new library must share.
    pub interface_major: u32,
    /// The commit of the running build, for the user agent.
    pub sha: String,
    /// The manifest serial of the running version, for when `current.json` names none or a
    /// lower one (the seed was newer).
    pub serial: u64,
    /// The installed host this process runs, which a manifest's newer host may replace. `None`
    /// leaves the host alone.
    pub host: Option<RunningHost>,
}

impl Config {
    /// The configuration a build has: its [`UPDATE_HOST`] and compiled keys. `None` when either
    /// is empty or the platform has no updates, and then nothing polls and nothing is
    /// downloaded.
    pub fn compiled(
        layout: Layout,
        sha: &str,
        serial: u64,
        interface_major: u32,
    ) -> Option<Config> {
        let keys = Keys::compiled();
        let platform = platform()?;
        (!UPDATE_HOST.is_empty() && keys.can_verify()).then(|| Config {
            origin: format!("https://{UPDATE_HOST}"),
            keys,
            layout,
            platform: platform.to_owned(),
            interface_major,
            sha: sha.to_owned(),
            serial,
            host: RunningHost::current(platform),
        })
    }
}

/// The flags the thread waits on.
#[derive(Default)]
struct Flags {
    /// The updater is closing: the thread ends at its next look.
    stop: bool,
    /// Something asked for a poll before the next half hour.
    check: bool,
    /// A locale change, which can interrupt a download at its next piece.
    groups: Option<Vec<String>>,
    /// The app says this is a safe moment to install a ready host.
    install_host: bool,
}

/// What the thread and the app share.
#[derive(Default)]
pub(crate) struct Shared {
    flags: Mutex<Flags>,
    wake: Condvar,
    playing: AtomicBool,
    /// The last version this updater built or found complete.
    ready: Mutex<Option<String>>,
    /// Whether the running version is on the install's bad list.
    running_revoked: AtomicBool,
    /// Optional groups the app has yet to register.
    groups_ready: Mutex<Vec<ReadyGroup>>,
    /// How many polls have finished, whatever their outcome.
    polls: AtomicU64,
    /// Whether the poll under way is downloading a newer version than the running one.
    fetching: AtomicBool,
    /// Whether a newer host's files are verified in the store, waiting for a safe moment.
    host_ready: AtomicBool,
    /// How many host installs have failed.
    host_failures: AtomicU64,
    /// Wakes the app's main thread (`GroupOptions::wake`), so that it sees at once when a
    /// download starts or ends and when a version becomes ready.
    waker: OnceLock<Arc<dyn Fn() + Send + Sync>>,
}

impl Shared {
    fn flags(&self) -> MutexGuard<'_, Flags> {
        self.flags.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn stopped(&self) -> bool {
        self.flags().stop
    }

    pub(crate) fn interrupted(&self, optional: bool) -> bool {
        let flags = self.flags();
        flags.stop || flags.groups.is_some() || (optional && flags.check)
    }

    pub(crate) fn playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }

    fn ready(&self) -> Option<String> {
        self.ready
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn apply_bad_list(&self, current: &Current, running: &str) {
        let revoked = current.is_bad(running);
        let mut ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        if ready.as_deref().is_some_and(|sha| {
            current.is_bad(sha)
                || (revoked
                    && current
                        .accepted
                        .as_ref()
                        .is_some_and(|release| release.sha != sha))
        }) {
            *ready = None;
        }
        self.running_revoked.store(revoked, Ordering::Relaxed);
    }

    fn set_ready(&self, sha: &str) {
        let mut ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        if ready.as_deref() != Some(sha) {
            *ready = Some(sha.to_owned());
            drop(ready);
            self.wake_app();
        }
    }

    /// Records whether the poll under way is downloading a newer version, and wakes the app when
    /// that changes, so that its start screen shows or hides the updating notice.
    pub(crate) fn set_fetching(&self, fetching: bool) {
        if self.fetching.swap(fetching, Ordering::Relaxed) != fetching {
            self.wake_app();
        }
    }

    fn wake_app(&self) {
        if let Some(wake) = self.waker.get() {
            wake();
        }
    }
}

/// How the thread waits: on the system's clock in a build, not at all in tests.
pub(crate) trait Clock: Send + Sync {
    /// Waits `duration`, or less when the updater stops or is asked to check.
    fn wait(&self, shared: &Shared, duration: Duration);
}

/// The system's clock.
struct SystemClock;

impl Clock for SystemClock {
    fn wait(&self, shared: &Shared, duration: Duration) {
        let flags = shared.flags();
        let _ = shared.wake.wait_timeout_while(flags, duration, |flags| {
            !flags.stop && !flags.check && flags.groups.is_none() && !flags.install_host
        });
    }
}

/// What the app tells the updater: whether a game is in progress, and when to check now.
/// Cheap to clone and safe to use from any thread.
#[derive(Clone)]
pub struct Signals(Arc<Shared>);

impl Signals {
    /// The commit of a complete, verified version that the updater built or found on disk, and
    /// that is not the running one.
    pub fn ready(&self) -> Option<String> {
        self.0.ready()
    }

    /// Whether the running commit is in the install's bad list.
    pub fn running_revoked(&self) -> bool {
        self.0.running_revoked.load(Ordering::Relaxed)
    }

    /// Says whether a game is in progress. While one is, downloads pause between pieces.
    pub fn set_playing(&self, playing: bool) {
        self.0.playing.store(playing, Ordering::Relaxed);
    }

    /// Asks for a poll now rather than at the next half hour.
    pub fn check_now(&self) {
        self.0.flags().check = true;
        self.0.wake.notify_all();
    }

    /// How many polls have finished, whatever their outcome. A caller that asked for a poll
    /// with [`Signals::check_now`] knows it has finished, and that [`Signals::ready`] reflects
    /// it, once this exceeds the count it read before asking.
    pub fn polls(&self) -> u64 {
        self.0.polls.load(Ordering::Acquire)
    }

    /// Whether the updater is downloading a newer version than the running one now.
    pub fn fetching(&self) -> bool {
        self.0.fetching.load(Ordering::Relaxed)
    }

    /// Whether a newer installed host is downloaded and verified, waiting for
    /// [`Signals::install_host`].
    pub fn host_ready(&self) -> bool {
        self.0.host_ready.load(Ordering::Relaxed)
    }

    /// Says this is a safe moment (the start screen idle, no game, no sheet) to install the
    /// ready host, which the updater thread then does, to take effect at the next launch.
    pub fn install_host(&self) {
        self.0.flags().install_host = true;
        self.0.wake.notify_all();
    }

    /// How many host installs have failed in this run. Each one left the running host in place.
    pub fn host_failures(&self) -> u64 {
        self.0.host_failures.load(Ordering::Acquire)
    }
}

impl fmt::Debug for Signals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Signals")
            .field("playing", &self.0.playing())
            .finish_non_exhaustive()
    }
}

/// The running updater. Dropping it stops its thread and waits for it: a download in progress
/// stops within [`crate::fetch::READ_TIMEOUT`], and its partial file stays for the next start to
/// resume.
pub struct Updater {
    shared: Arc<Shared>,
    thread: Option<Handle<()>>,
}

impl Updater {
    /// Starts the updater thread for `config`, making its requests through `http`. The thread
    /// calls `start` first, which puts it in the lowest scheduling class the caller has (this
    /// crate depends on nothing that sets one).
    pub fn start(config: Config, http: Box<dyn Http>, start: fn()) -> Updater {
        Updater::start_with_groups(config, http, start, None)
    }

    /// Starts the updater with the running version's optional assets enabled.
    pub fn start_with_groups(
        config: Config,
        http: Box<dyn Http>,
        start: fn(),
        groups: Option<GroupOptions>,
    ) -> Updater {
        let shared = Arc::new(Shared::default());
        if let Some(wake) = groups.as_ref().and_then(|options| options.wake.clone()) {
            let _ = shared.waker.set(wake);
        }
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let host = config
            .host
            .clone()
            .map(|host| HostWork::new(host, crate::host_replace::codesign_verify));
        let mut poller = Poller::new(config, http, Arc::clone(&clock), Arc::clone(&shared));
        let thread = spawn_named("vellum-updater", move || {
            start();
            run::run(&mut poller, &*clock, groups, host);
        });
        Updater {
            shared,
            thread: Some(thread),
        }
    }

    /// Asks for a poll now rather than at the next half hour, as when the player joins a manual
    /// table, whose opponent may run a newer version.
    pub fn check_now(&self) {
        self.signals().check_now();
    }

    /// The commit of a complete, verified version that this updater built or found on disk, and
    /// that is not the running one: the version to swap to.
    pub fn ready(&self) -> Option<String> {
        self.shared.ready()
    }

    /// Changes the groups the app wants and wakes the updater. The newest setting wins if
    /// the player changes it again before the updater reads it.
    pub fn set_wanted_groups(&self, wanted: Vec<String>) {
        self.shared.flags().groups = Some(wanted);
        self.shared.wake.notify_all();
    }

    /// Takes the groups of the running version that were verified and placed since the last call.
    pub fn take_ready_groups(&self) -> Vec<ReadyGroup> {
        std::mem::take(
            &mut *self
                .shared
                .groups_ready
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }

    /// A handle the app keeps to say when a game is in progress and to ask for a check.
    pub fn signals(&self) -> Signals {
        Signals(Arc::clone(&self.shared))
    }
}

impl Drop for Updater {
    fn drop(&mut self) {
        self.shared.flags().stop = true;
        self.shared.wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// How one poll ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The manifest has not changed since the last poll (304).
    Unchanged,
    /// The manifest names the running version.
    Running,
    /// The manifest's version is already complete on disk.
    Present(String),
    /// The version was downloaded and its folder built.
    Built(String),
    /// The manifest or its signature was refused, and nothing was written.
    Refused(Refusal),
    /// A file's size or hash differs from the manifest: it was deleted, and the version was not
    /// built.
    Mismatch(String),
    /// The server could not be reached or gave an error; the next poll tries again.
    Failed(String),
    /// The updater stopped or a locale change interrupted a download.
    Stopped,
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Outcome::Unchanged => write!(f, "the manifest is unchanged"),
            Outcome::Running => write!(f, "the manifest names the running version"),
            Outcome::Present(sha) => write!(f, "version {sha} is already on disk"),
            Outcome::Built(sha) => write!(f, "version {sha} is ready"),
            Outcome::Refused(refusal) => write!(f, "refused a manifest: {refusal}"),
            Outcome::Mismatch(why) => write!(f, "discarded a download: {why}"),
            Outcome::Failed(why) => write!(f, "could not poll: {why}"),
            Outcome::Stopped => write!(f, "stopped"),
        }
    }
}

/// A fetched body and its `ETag`.
type Fetched = (Vec<u8>, Option<String>);

/// One poll's work, which the thread repeats.
pub(crate) struct Poller {
    pub(crate) config: Config,
    pub(crate) http: Box<dyn Http>,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) shared: Arc<Shared>,
    /// The manifest URL and public `ETag` validator from the last signature-verified manifest.
    validator: Option<(String, String)>,
    /// The serial floor also lives here while an older host runs and can rewrite the file.
    accepted: Option<Accepted>,
    /// The last admitted manifest, when it offers an installed host.
    pub(crate) host_offer: Option<Manifest>,
}

impl Poller {
    pub(crate) fn new(
        config: Config,
        http: Box<dyn Http>,
        clock: Arc<dyn Clock>,
        shared: Arc<Shared>,
    ) -> Poller {
        Poller {
            config,
            http,
            clock,
            shared,
            validator: None,
            accepted: None,
            host_offer: None,
        }
    }

    /// Polls once: fetches the manifest, and downloads and builds its version when it is
    /// newer, signed and fits this install.
    pub(crate) fn poll(&mut self) -> Outcome {
        let current = Current::read(&self.config.layout.current_file())
            .ok()
            .flatten();
        if let Some(current) = &current {
            self.shared.apply_bad_list(current, &self.config.sha);
        }
        let channel = crate::followed_channel(current.as_ref());
        let url = format!(
            "{}/{}",
            self.config.origin,
            manifest::channel_path(channel, &self.config.platform, self.config.interface_major)
        );
        if self
            .validator
            .as_ref()
            .is_some_and(|(cached_url, _)| cached_url != &url)
        {
            self.validator = None;
        }
        let request_etag = self.validator.as_ref().map(|(_, etag)| etag.as_str());
        let (manifest, response_etag) = match self.fetch(&url, request_etag) {
            Ok(Some(answer)) => {
                self.validator = None;
                answer
            }
            Ok(None) => return Outcome::Unchanged,
            Err(why) => return Outcome::Failed(why),
        };
        let signature = match self.fetch(&format!("{url}.sig"), None) {
            Ok(Some((signature, _))) => signature,
            Ok(None) => return Outcome::Failed(format!("{url}.sig: 304 without a condition")),
            Err(why) => return Outcome::Failed(why),
        };
        let outcome = self.accept(&manifest, &signature, channel);
        // Only cache a public, content-derived validator from a signature-verified manifest on
        // this exact URL, and only when the server advertised the same tag.
        let authenticated = !matches!(
            outcome,
            Outcome::Failed(_)
                | Outcome::Mismatch(_)
                | Outcome::Stopped
                | Outcome::Refused(Refusal::Signature | Refusal::SignatureLayout)
        );
        if authenticated {
            let expected = crate::fetch::public_etag(&crate::verify::hash_bytes(&manifest));
            if response_etag.as_deref() == Some(expected.as_str()) {
                self.validator = Some((url, expected));
            }
        }
        outcome
    }

    /// The body at `url`, and its `ETag`; `None` for a 304.
    fn fetch(&self, url: &str, etag: Option<&str>) -> Result<Option<Fetched>, String> {
        let request = Request { url, etag, from: 0 };
        let response = self
            .http
            .get(&request)
            .map_err(|error| format!("{url}: {error}"))?;
        match response.status {
            200 => {}
            304 if etag.is_some() => return Ok(None),
            status => return Err(format!("{url}: HTTP {status}")),
        }
        let mut body = Vec::new();
        response
            .body
            .take(MAX_MANIFEST_BYTES + 1)
            .read_to_end(&mut body)
            .map_err(|error| format!("{url}: {error}"))?;
        if body.len() as u64 > MAX_MANIFEST_BYTES {
            return Err(format!("{url}: longer than {MAX_MANIFEST_BYTES} bytes"));
        }
        Ok(Some((body, response.etag)))
    }

    /// Verifies and records the manifest before downloading its files and building its folder.
    fn accept(&mut self, bytes: &[u8], signature: &[u8], channel: &str) -> Outcome {
        let manifest = match self.admitted(bytes, signature, channel) {
            Ok(manifest) => manifest,
            Err(outcome) => return outcome,
        };
        self.host_offer = manifest.host.is_some().then(|| manifest.clone());
        let layout = &self.config.layout;
        if manifest.sha == self.config.sha {
            return Outcome::Running;
        }
        match revalidate_version(layout, &manifest, bytes, signature) {
            Ok(true) => {
                self.shared.set_ready(&manifest.sha);
                return Outcome::Present(manifest.sha);
            }
            Ok(false) => {}
            Err(error) => {
                return Outcome::Failed(format!("verifying version {}: {error}", manifest.sha));
            }
        }
        self.shared.set_fetching(true);
        let base: Vec<_> = manifest
            .files
            .iter()
            .filter(|file| file.group == "base")
            .collect();
        // The files this poll put in the store, which a bad download removes again: a version
        // with one bad file leaves nothing of itself behind.
        let mut stored = Vec::new();
        for file in &base {
            let stored_rel = Layout::stored_rel(&file.sha256);
            match download::verify_confined(layout, &stored_rel, file.size, &file.sha256) {
                Ok(true) => continue,
                Ok(false) => {
                    if let Err(error) = layout.remove_file_confined(&stored_rel) {
                        return Outcome::Failed(format!(
                            "removing corrupt store entry for {}: {error}",
                            file.path
                        ));
                    }
                }
                Err(error) => {
                    return Outcome::Failed(format!(
                        "checking store entry for {}: {error}",
                        file.path
                    ));
                }
            }
            match download::download(self, file) {
                Got::Stored => stored.push(file.sha256.as_str()),
                Got::Mismatch(why) => {
                    for sha256 in stored {
                        let _ = layout.remove_file_confined(&Layout::stored_rel(sha256));
                    }
                    return Outcome::Mismatch(why);
                }
                Got::Failed(why) => return Outcome::Failed(why),
                Got::Stopped => return Outcome::Stopped,
            }
        }
        let files: Vec<(&str, &str)> = base
            .iter()
            .map(|file| (file.path.as_str(), file.sha256.as_str()))
            .collect();
        let verify_base = |relative: &str, _hash: &str| -> io::Result<()> {
            let listed = base
                .iter()
                .find(|file| file.path == relative)
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidInput,
                        format!("unexpected base file {relative:?}"),
                    )
                })?;
            let rel = Layout::version_rel(&manifest.sha, relative);
            if download::verify_confined(layout, &rel, listed.size, &listed.sha256)? {
                Ok(())
            } else {
                let _ = layout.remove_file_confined(&rel);
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{relative} failed size or SHA-256 verification after install"),
                ))
            }
        };
        match crate::assemble::assemble_checked(
            layout,
            &manifest.sha,
            &files,
            bytes,
            signature,
            verify_base,
        ) {
            Ok(()) => {
                self.shared.set_ready(&manifest.sha);
                Outcome::Built(manifest.sha)
            }
            Err(error) => Outcome::Failed(format!("building version {}: {error}", manifest.sha)),
        }
    }

    /// Applies only verified, current-enough releases. The host can change the bad list
    /// while the HTTP requests run, so admission reads it again before recording the release.
    fn admitted(
        &mut self,
        bytes: &[u8],
        signature: &[u8],
        channel: &str,
    ) -> Result<Manifest, Outcome> {
        let manifest = self
            .verified_manifest(bytes, signature)
            .map_err(Outcome::Refused)?;
        let identity = Accepted {
            serial: manifest.serial,
            sha: manifest.sha.clone(),
            manifest: crate::verify::hash_bytes(bytes),
        };
        let path = self.config.layout.current_file();
        let read = || Current::read(&path).map_err(Outcome::Failed);
        self.admit(&manifest, &identity, read()?.as_ref())?;
        let _lock = self
            .config
            .layout
            .lock_current()
            .map_err(|error| Outcome::Failed(format!("locking {}: {error}", path.display())))?;
        let mut current = read()?.unwrap_or_else(|| {
            Current::new(
                self.config.sha.clone(),
                self.config.serial,
                channel.to_owned(),
            )
        });
        self.admit(&manifest, &identity, Some(&current))?;
        let before = current.clone();
        // A release can revoke commits even when this install cannot run its target.
        for sha in &manifest.bad {
            current.mark_bad(sha);
        }
        if current.current == identity.sha && !current.is_bad(&identity.sha) {
            current.serial = current.serial.max(identity.serial);
        }
        current.accepted = Some(identity.clone());
        if current != before {
            current.write(&path).map_err(|error| {
                Outcome::Failed(format!(
                    "recording manifest {} as accepted: {error}",
                    manifest.serial
                ))
            })?;
        }
        self.accepted = Some(identity);
        self.shared.apply_bad_list(&current, &self.config.sha);
        manifest::check_not_bad(&manifest, &current.bad).map_err(Outcome::Refused)?;
        Ok(manifest)
    }

    /// Whether the verified `manifest`, whose identity is `identity`, may replace what this
    /// install runs and has accepted. Its serial must be higher than the running version's and
    /// the accepted manifest's, so that an older release never replaces a newer one that is
    /// ready. The accepted manifest itself is admitted again, so that its download resumes
    /// after an interruption or a restart, unless the running version has since become newer.
    fn admit(
        &self,
        manifest: &Manifest,
        identity: &Accepted,
        current: Option<&Current>,
    ) -> Result<(), Outcome> {
        if manifest.bad.is_empty()
            && let Some(current) = current
        {
            manifest::check_not_bad(manifest, &current.bad).map_err(Outcome::Refused)?;
        }
        let running = current.map_or(0, |current| current.serial);
        let running = running.max(self.config.serial);
        let accepted = current
            .and_then(|current| current.accepted.as_ref())
            .into_iter()
            .chain(self.accepted.as_ref())
            .max_by_key(|accepted| accepted.serial);
        if accepted == Some(identity) && identity.serial >= running {
            return Ok(());
        }
        let floor = accepted.map_or(running, |accepted| accepted.serial.max(running));
        manifest::check_serial(manifest, floor).map_err(Outcome::Refused)
    }

    fn verified_manifest(&self, bytes: &[u8], signature: &[u8]) -> Result<Manifest, Refusal> {
        manifest::verify(bytes, signature, &self.config.keys)?;
        let manifest = manifest::parse(bytes)?;
        manifest::check_platform(&manifest, &self.config.platform)?;
        manifest::check_interface(&manifest, self.config.interface_major)?;
        manifest::check_paths(&manifest)?;
        // The commit and each hash become names in the update folder.
        if !is_name(&manifest.sha) {
            return Err(Refusal::Malformed(format!("bad commit {:?}", manifest.sha)));
        }
        if let Some(sha) = manifest.bad.iter().find(|sha| !is_name(sha)) {
            return Err(Refusal::Malformed(format!(
                "invalid revoked commit {sha:?}"
            )));
        }
        if let Some(file) = manifest.files.iter().find(|file| !is_sha256(&file.sha256)) {
            return Err(Refusal::Malformed(format!("bad hash {:?}", file.sha256)));
        }
        Ok(manifest)
    }
}

/// Revalidates an already-published version folder against the accepted manifest, signature,
/// and base files without following symbolic links or reparse points. Optional groups are not
/// required to be present.
fn revalidate_version(
    layout: &Layout,
    manifest: &Manifest,
    expected_manifest: &[u8],
    expected_signature: &[u8],
) -> io::Result<bool> {
    let manifest_rel = Layout::version_rel(&manifest.sha, MANIFEST);
    let sig_rel = Layout::version_rel(&manifest.sha, crate::paths::MANIFEST_SIG);
    let installed_manifest = match layout.read_confined(&manifest_rel) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    if installed_manifest != expected_manifest {
        return Ok(false);
    }
    let installed_sig = match layout.read_confined(&sig_rel) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    if installed_sig != expected_signature {
        return Ok(false);
    }
    for file in manifest.files.iter().filter(|file| file.group == "base") {
        let rel = Layout::version_rel(&manifest.sha, &file.path);
        if !download::verify_confined(layout, &rel, file.size, &file.sha256)? {
            return Ok(false);
        }
    }
    Ok(true)
}

use crate::verify::is_sha256;

#[cfg(test)]
mod tests;

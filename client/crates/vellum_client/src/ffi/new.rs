//! `vellum_client_new`: reading the host's `VellumConfig`, of whatever size the host was built
//! with, and starting the client it describes.

use std::ffi::{CString, c_void};
use std::mem::MaybeUninit;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use app_client::{Client, Config};
use kit_ui::input::Input as DeviceInput;
use vellum_host::{NativeSurface, Wakeup};

use super::{
    VELLUM_MODE_COMPUTER, VELLUM_MODE_MOBILE, VellumClient, VellumConfig, log_errors_in, optional,
    report, shielded,
};
use crate::app::{
    Computer, Installed, Place, StandIn, platform, surface_fixture_feed, surface_live_feed,
};
use crate::fixture::Fixture;
use crate::updates::{self, LocaleAssets};

/// What a host passes `vellum_client_new`, as Rust's.
pub(super) struct Start {
    /// The recording to replay, or `None` for a live game.
    pub(super) fixture: Option<String>,
    /// The data folder, which a phone's host always names. A desktop's host may leave it out,
    /// and the installed app's folders are used.
    pub(super) data_dir: Option<PathBuf>,
    /// The folder of the running version's files (`VellumConfig.version_dir`): its manifest
    /// gives the updater the running version's serial, and in desktop mode its
    /// `card-store.tsv` is the card store. `None` keeps the embedded card store.
    pub(super) version_dir: Option<PathBuf>,
    /// Whether the host is a desktop's (`VELLUM_MODE_COMPUTER`), which runs the whole desktop
    /// app: the tier probe, the platform's keys and the desktop's folders. Either kind of host
    /// has the player's saved settings and audio at their levels in a live game a person plays.
    pub(super) computer: bool,
    /// The host executable can start a separate process to serve the native crash monitor.
    pub(super) watch_crashes: bool,
    pub(super) language: Option<String>,
    /// The agent that answers the person's decisions, in a debug build.
    pub(super) stand_in: Option<StandIn>,
    pub(super) display_hz: f32,
    pub(super) wake: Option<Wakeup>,
    pub(super) wake_enabled: Arc<AtomicBool>,
    /// The state the previous version of the library handed over (`vellum_client_handoff`).
    pub(super) handoff: Option<serde_json::Value>,
    /// The update channel the host follows, or `None` when not installed by the updater.
    pub(super) channel: Option<String>,
    /// The interface version the host reports (`VellumConfig.host_interface`), or 0 when it
    /// reports none.
    pub(super) host_interface: u32,
}

/// The host's wake callback, its context and the generation it is called with.
struct HostWake {
    wake: unsafe extern "C" fn(*mut c_void, u64),
    context: *mut c_void,
    generation: u64,
    enabled: Arc<AtomicBool>,
}

// SAFETY: the header requires the callback to be callable with its context from any thread.
#[allow(unsafe_code)]
unsafe impl Send for HostWake {}
// SAFETY: as for `Send`; the app only ever calls the callback.
#[allow(unsafe_code)]
unsafe impl Sync for HostWake {}

impl HostWake {
    #[allow(unsafe_code)]
    fn call(&self) {
        if !self.enabled.load(Ordering::Acquire) {
            return;
        }
        // SAFETY: the host gave this callback and context to be called from any thread.
        unsafe { (self.wake)(self.context, self.generation) };
    }
}

impl VellumClient {
    /// The app `start` describes: replaying a recording from its data folder, or playing a
    /// live game whose replays and ledger go there.
    #[expect(
        clippy::too_many_lines,
        reason = "one straight-line setup of every part of the client"
    )]
    fn new(start: Start) -> Result<Self, String> {
        let Start {
            fixture,
            data_dir,
            version_dir,
            computer,
            watch_crashes,
            language,
            stand_in,
            display_hz,
            wake,
            wake_enabled,
            handoff,
            channel,
            host_interface,
        } = start;
        let dirs = computer
            .then(|| computer_dirs(data_dir.as_deref()))
            .transpose()?;
        let log_dir = data_dir.clone().unwrap_or_else(crate::places::frames_dir);
        let data_dir = data_dir.unwrap_or_default();
        open_error_log(dirs.as_ref(), &data_dir);
        load_card_store(computer, version_dir.as_deref())?;
        // An agent stands in for the person only in a debug build.
        #[cfg(not(debug_assertions))]
        let stand_in: Option<StandIn> = stand_in.and(None);
        if let Some(deck) = stand_in.as_ref().and_then(|s| s.deck.as_deref()) {
            crate::options::deck(deck)?;
        }
        let data = crate::data::embedded()?;
        let mut client = Client::new(Arc::clone(&data), Config::LARGEST);
        client.set_build_commit(env!("VELLUM_COMMIT"));
        client.handle(app_client::Input::Stories(app_client::stories::embedded()));
        let handoff = handoff.unwrap_or(serde_json::Value::Null);
        client.apply_handoff(&handoff);
        let resume = crate::audio::handoff::read(&handoff);
        let installed = load_player_settings(
            &mut client,
            dirs.as_ref(),
            fixture.is_some(),
            &data_dir,
            stand_in.is_some(),
        );
        if let Some(tag) = language {
            client.handle(app_client::Input::Device(DeviceInput::Language(tag)));
        }
        let monitor_version = version_dir
            .as_ref()
            .filter(|_| watch_crashes && computer && !data_dir.as_os_str().is_empty())
            .map(|version| (data_dir.clone(), version.clone()));
        // The desktop updater starts with the saved locale already applied.
        let locale = client.locale();
        // A game an agent plays keeps no save, so only a person's game is swapped in the middle.
        let in_game_replays = dirs
            .as_ref()
            .filter(|_| host_interface >= updates::HOST_RUNS_RESUME_CHECK && stand_in.is_none())
            .map(|dirs| dirs.data.join("replays"));
        let (updater, swap) = (computer && fixture.is_none())
            .then(|| {
                updates::start(
                    &data_dir,
                    version_dir.as_deref(),
                    locale,
                    wake.clone(),
                    in_game_replays,
                )
            })
            .flatten()
            .unzip();
        if updater.is_some() {
            let serial = updates::running_serial(version_dir.as_deref());
            if serial > 0 {
                client.handle(app_client::Input::Version(serial));
            }
            if let Some(serial) = crate::app::swap::updated_to(serial, &handoff) {
                client.handle(app_client::Input::Updated(serial));
            }
        }
        let (setup, tier) = crate::tier::setup(
            installed
                .as_ref()
                .and_then(|installed| installed.settings.as_ref()),
            None,
            data,
        );
        let mut surface_host = match fixture {
            Some(name) => {
                let replay = Fixture::read(&data_dir, &name)?;
                NativeSurface::new(client, display_hz, wake, |inbox| {
                    if computer {
                        inbox.send(platform());
                    }
                    surface_fixture_feed(&name, replay, data_dir, display_hz, inbox)
                })
            }
            None => NativeSurface::new(client, display_hz, wake, |inbox| {
                let place = live_place(
                    dirs, installed, data_dir, log_dir, tier, swap, channel, &inbox,
                );
                let monitor = monitor_version
                    .as_ref()
                    .map(|(base, version)| (base.as_path(), version.as_path()));
                surface_live_feed(place, stand_in, display_hz, resume, monitor, inbox)
            }),
        };
        match handed_off_tier(&handoff) {
            // The previous version of the library measured the GPU already.
            Some(tier) => surface_host.resume_tier(tier),
            // A desktop measures the GPU before the first frame, as `app::run` does; a phone
            // starts Automatic in Baseline.
            None if computer => surface_host = surface_host.with_setup(setup),
            None => {}
        }
        Ok(Self {
            surface_host,
            computer,
            request_text: CString::default(),
            host_interface,
            failed: false,
            wake_enabled,
            locale_assets: updater.as_ref().map(|_| LocaleAssets::new(locale)),
            updater,
            #[cfg(feature = "tools")]
            panic_next: false,
            #[cfg(target_os = "android")]
            request_has_text: false,
            #[cfg(target_os = "android")]
            window: None,
        })
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "assembles Place::Computer or Place::Mobile from VellumClient::new"
)]
fn live_place(
    dirs: Option<vellum_shell::Dirs>,
    installed: Option<Installed>,
    data_dir: PathBuf,
    log_dir: PathBuf,
    tier: crate::tier::Pending,
    swap: Option<crate::app::swap::SwapWatch>,
    channel: Option<String>,
    inbox: &vellum_host::Inbox,
) -> Place {
    match (dirs, installed) {
        (Some(dirs), Some(installed)) => {
            inbox.send(platform());
            Place::Computer(Box::new(Computer {
                dirs,
                log_dir,
                installed,
                tier,
                swap,
                channel,
            }))
        }
        (_, installed) => Place::Mobile {
            data_dir,
            installed: installed.map(Box::new),
            channel,
        },
    }
}

/// Applies the player's saved settings before the app starts services that use them.
fn load_player_settings(
    client: &mut Client,
    dirs: Option<&vellum_shell::Dirs>,
    replaying: bool,
    data_dir: &Path,
    stand_in: bool,
) -> Option<Installed> {
    // A desktop uses its own folders. A phone uses the data folder its host names. Replays
    // and a phone's stand-in game use the defaults and save nothing.
    let mut installed = match (dirs, replaying) {
        (Some(dirs), false) => Some(Installed::in_dirs(dirs)),
        (Some(_), true) => {
            crate::app::record_commit();
            None
        }
        (None, false) if !stand_in && !data_dir.as_os_str().is_empty() => {
            Some(Installed::mobile(data_dir))
        }
        (None, _) => None,
    };
    if let Some(installed) = &mut installed {
        installed.hand_over(client);
    }
    installed
}

/// Sends errors to the desktop app's log folder when it has `dirs`, and otherwise to
/// `data_dir`.
fn open_error_log(dirs: Option<&vellum_shell::Dirs>, data_dir: &Path) {
    match dirs {
        Some(dirs) => {
            // The error log goes in the log folder, which may not exist yet.
            let _ = std::fs::create_dir_all(&dirs.logs);
            log_errors_in(&dirs.logs);
        }
        None => log_errors_in(data_dir),
    }
}

/// Loads `version_dir/card-store.tsv` before the client or any session thread reads `STORE`.
///
/// In desktop mode with `version_dir` set, reads the file once per process. When the library was
/// built without the `embedded` feature, requires `version_dir/card-store.tsv` to be loaded.
pub(super) fn load_card_store(computer: bool, version_dir: Option<&Path>) -> Result<(), String> {
    if computer && let Some(dir) = version_dir {
        if !vellum_card_store::is_loaded() {
            vellum_card_store::load(dir.join("card-store.tsv"))?;
        }
    } else if cfg!(not(feature = "embedded")) && !vellum_card_store::is_loaded() {
        return Err(
            "this library has no embedded card store and requires version_dir/card-store.tsv"
                .to_owned(),
        );
    }
    Ok(())
}

/// The desktop app's folders: those under `data_dir` when the host named one, and otherwise
/// the installed app's, for the profile `VELLUM_PROFILE` names either way.
fn computer_dirs(data_dir: Option<&std::path::Path>) -> Result<vellum_shell::Dirs, String> {
    let profile = vellum_shell::Profile::current();
    match data_dir {
        Some(dir) => Ok(vellum_shell::Dirs::new(dir, dir.join("logs"), profile)),
        None => vellum_shell::Dirs::for_installed_app(profile)
            .ok_or_else(|| "the environment names no home folder for the app's data".to_owned()),
    }
}

/// The graphics tier the previous version of the library drew in, if its handoff says.
fn handed_off_tier(handoff: &serde_json::Value) -> Option<kit_ui::input::Tier> {
    match handoff.get("tier")?.as_str()? {
        "baseline" => Some(kit_ui::input::Tier::Baseline),
        "enhanced" => Some(kit_ui::input::Tier::Enhanced),
        _ => None,
    }
}

/// The handoff in the `len` bytes at `bytes`, or `None` when there are none. Bytes that are not
/// a JSON object are reported and ignored, so that a handoff no version can read starts the
/// client fresh rather than not at all.
///
/// # Safety
///
/// `bytes` must be NULL or point to `len` readable bytes.
#[allow(unsafe_code)]
unsafe fn read_handoff(bytes: *const u8, len: u32) -> Option<serde_json::Value> {
    if bytes.is_null() || len == 0 {
        return None;
    }
    // SAFETY: the host's handoff has `len` readable bytes.
    let bytes = unsafe { std::slice::from_raw_parts(bytes, len as usize) };
    match serde_json::from_slice::<serde_json::Value>(bytes) {
        Ok(handoff) if handoff.is_object() => Some(handoff),
        Ok(_) => {
            report("vellum_client_new: the handoff is not a JSON object, so it is ignored");
            None
        }
        Err(error) => {
            report(&format!(
                "vellum_client_new: the handoff is ignored: {error}"
            ));
            None
        }
    }
}

/// The first `config->size` bytes of the host's config, with every field after them zero, or
/// `None` for a NULL config.
///
/// # Safety
///
/// `config` must be NULL or point to `config->size` readable bytes, and `size` must end at the
/// end of a field.
#[allow(unsafe_code)]
unsafe fn read_config(config: *const VellumConfig) -> Option<VellumConfig> {
    if config.is_null() {
        return None;
    }
    // SAFETY: a host's config starts with its size, a `uint32_t`.
    let size = unsafe { config.cast::<u32>().read_unaligned() } as usize;
    let length = size.min(size_of::<VellumConfig>());
    let mut read = MaybeUninit::<VellumConfig>::zeroed();
    // SAFETY: the host's config has `size` readable bytes, and at most that many are copied
    // into `read`, which has room for them.
    unsafe {
        std::ptr::copy_nonoverlapping(config.cast::<u8>(), read.as_mut_ptr().cast(), length);
    }
    // SAFETY: zero bytes are a valid value of every field (a NULL pointer, `None` for the
    // callback, a zero number), and the bytes copied over them are the host's fields.
    Some(unsafe { read.assume_init() })
}

/// Starts the app: replaying `config->fixture`, or a live game when it is NULL. Reads only
/// `config->size` bytes of the config, and takes the fields after them as zero. Returns NULL,
/// after writing why to the error log, when the config is NULL, its mode names nothing, the
/// recording cannot be read, or starting panics.
///
/// With `VELLUM_MODE_COMPUTER`, the app is the whole desktop app (`VellumClient::new`). The state
/// in `config->handoff` is taken over before the first frame. When `version_dir` is set in
/// desktop mode, `version_dir/card-store.tsv` is loaded before starting the client (a missing or
/// unreadable file returns NULL), and audio files are found in `version_dir/audio`.
///
/// # Safety
///
/// `config` must be NULL or point to `config->size` readable bytes of a `VellumConfig`, whose
/// strings are NULL (where allowed) or valid, NUL-terminated and UTF-8 for the length of the
/// call, and whose `wake`, if not NULL, may be called with `context` from any thread for as
/// long as the app lives.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vellum_client_new(config: *const VellumConfig) -> *mut VellumClient {
    // SAFETY: the caller's promise about config; no language pointer was supplied.
    unsafe { start_from_config(config, std::ptr::null(), false) }
}

/// Starts the shipped desktop app with its system language already applied.
///
/// # Safety
///
/// The promises of `vellum_client_new` apply. `language` must be NULL or a NUL-terminated
/// UTF-8 language tag readable for the duration of the call.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn vellum_client_new_with_language(
    config: *const VellumConfig,
    language: *const std::ffi::c_char,
) -> *mut VellumClient {
    // SAFETY: the caller's promises, passed on.
    unsafe { start_from_config(config, language, true) }
}

#[allow(unsafe_code)]
unsafe fn start_from_config(
    config: *const VellumConfig,
    language: *const std::ffi::c_char,
    watch_crashes: bool,
) -> *mut VellumClient {
    shielded(std::ptr::null_mut(), || {
        super::services::start_error(None);
        crate::app::telemetry::process_started();
        // SAFETY: the host's config, as documented.
        let Some(config) = (unsafe { read_config(config) }) else {
            report("vellum_client_new: the config is NULL");
            return std::ptr::null_mut();
        };
        if config.mode != VELLUM_MODE_MOBILE && config.mode != VELLUM_MODE_COMPUTER {
            report(&format!("vellum_client_new: no mode is {}", config.mode));
            return std::ptr::null_mut();
        }
        // SAFETY: the host passes strings that live for the call, as documented.
        let (fixture, data_dir, version_dir, stand_in, stand_in_deck, stand_in_opponent, channel) = unsafe {
            (
                optional(config.fixture),
                optional(config.data_dir),
                optional(config.version_dir),
                optional(config.stand_in),
                optional(config.stand_in_deck),
                optional(config.stand_in_opponent),
                optional(config.channel),
            )
        };
        let channel = channel.filter(|channel| !channel.is_empty());
        // SAFETY: as above; a host of minor 5 or lower leaves both fields zero.
        let host_commit = unsafe { optional(config.host_commit) }.filter(|c| !c.is_empty());
        crate::app::telemetry::host::set_host(config.host_interface, host_commit);
        crate::field::set_launch(config.launch_wait_ms, config.host_ms);
        if let Some(dir) = version_dir.as_deref() {
            // The audio thread finds its files through this folder, so a missing one is
            // reported once here rather than as a silent app.
            if let Some(missing) = crate::audio::files::set_version_dir(Path::new(dir)) {
                report(&format!(
                    "vellum_client_new: no audio folder at {}",
                    missing.display()
                ));
            }
        }
        if config.mode == VELLUM_MODE_COMPUTER {
            crate::launcher::install_for_host(version_dir.as_deref().map(Path::new));
        }
        let wake_enabled = Arc::new(AtomicBool::new(true));
        let wake = config.wake.map(|wake| {
            let host = HostWake {
                wake,
                context: config.context,
                generation: config.wake_generation,
                enabled: Arc::clone(&wake_enabled),
            };
            Arc::new(move || host.call()) as Wakeup
        });
        let stand_in = stand_in.map(|agent| StandIn {
            agent,
            deck: stand_in_deck,
            opponent: stand_in_opponent,
            seed: (config.stand_in_seed != 0).then_some(config.stand_in_seed),
        });
        // SAFETY: the host's handoff has `handoff_len` readable bytes, as documented.
        let handoff = unsafe { read_handoff(config.handoff, config.handoff_len) };
        start_client(Start {
            fixture,
            data_dir: data_dir.map(PathBuf::from),
            version_dir: version_dir.map(PathBuf::from),
            computer: config.mode == VELLUM_MODE_COMPUTER,
            watch_crashes,
            // SAFETY: the host's language string lives for the call.
            language: unsafe { optional(language) },
            stand_in,
            display_hz: config.display_hz,
            wake,
            wake_enabled,
            handoff,
            channel,
            host_interface: config.host_interface,
        })
    })
}

/// The app `start` describes, as a pointer for the host, or NULL after writing why to the error
/// log, including when starting panics.
pub(super) fn start_client(start: Start) -> *mut VellumClient {
    let wake_enabled = Arc::clone(&start.wake_enabled);
    let client = shielded(std::ptr::null_mut(), || match VellumClient::new(start) {
        Ok(app) => Box::into_raw(Box::new(app)),
        Err(error) => {
            super::services::start_error(Some(&error));
            report(&error);
            std::ptr::null_mut()
        }
    });
    if client.is_null() {
        wake_enabled.store(false, Ordering::Release);
    }
    client
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A config whose every field is set, as a host of minor 6 sends it.
    fn full(commit: &CString) -> VellumConfig {
        // SAFETY: zero is a valid value of every field.
        #[allow(unsafe_code)]
        let mut config: VellumConfig = unsafe { MaybeUninit::zeroed().assume_init() };
        config.size = u32::try_from(size_of::<VellumConfig>()).expect("the config is small");
        config.mode = VELLUM_MODE_COMPUTER;
        config.host_commit = commit.as_ptr();
        config.host_interface = 2 << 16 | 6;
        config
    }

    #[test]
    #[allow(unsafe_code)]
    fn a_host_older_than_minor_6_reads_as_no_host_and_a_newer_one_as_itself() {
        let commit = CString::new("abc").unwrap();
        let mut config = full(&commit);
        // SAFETY: the config is whole and lives for the read.
        let read = unsafe { read_config(&raw const config) }.unwrap();
        assert_eq!(read.host_interface, 2 << 16 | 6);
        assert_eq!(read.host_commit, commit.as_ptr());
        // A host of minor 5 sent the config up to and including `channel`.
        config.size =
            u32::try_from(std::mem::offset_of!(VellumConfig, host_commit)).expect("small");
        // SAFETY: as above; fewer bytes are read.
        let read = unsafe { read_config(&raw const config) }.unwrap();
        assert_eq!(read.mode, VELLUM_MODE_COMPUTER, "earlier fields are read");
        assert_eq!(read.host_interface, 0);
        assert!(read.host_commit.is_null());
    }

    #[test]
    #[allow(unsafe_code)]
    fn a_host_of_minor_6_reads_as_an_unknown_launch() {
        let commit = CString::new("abc").unwrap();
        let mut config = full(&commit);
        config.launch_wait_ms = 38_600;
        config.host_ms = 90;
        // SAFETY: the config is whole and lives for the read.
        let read = unsafe { read_config(&raw const config) }.unwrap();
        assert_eq!((read.launch_wait_ms, read.host_ms), (38_600, 90));
        // A host of minor 6 sent its size with the padding after `host_interface`, which the
        // launch fields start after.
        config.size = 144;
        // SAFETY: as above; fewer bytes are read.
        let read = unsafe { read_config(&raw const config) }.unwrap();
        assert_eq!(read.host_interface, 2 << 16 | 6);
        assert_eq!((read.launch_wait_ms, read.host_ms), (0, 0));
    }
}

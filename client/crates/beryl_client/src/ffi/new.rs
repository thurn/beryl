//! `beryl_client_new`: reading the host's `BerylConfig`, of whatever size the host was built
//! with, and starting the client it describes.

use std::ffi::{CString, c_void};
use std::mem::MaybeUninit;
use std::path::PathBuf;
use std::sync::Arc;

use app_client::{Client, Config};
use beryl_host::{NativeSurface, Wakeup};

use super::{
    BERYL_MODE_COMPUTER, BERYL_MODE_MOBILE, BerylClient, BerylConfig, log_errors_in, optional,
    report, shielded,
};
use crate::app::{StandIn, surface_fixture_feed, surface_live_feed};
use crate::fixture::Fixture;

/// What a host passes `beryl_client_new`, as Rust's.
pub(super) struct Start {
    /// The recording to replay, or `None` for a live game.
    pub(super) fixture: Option<String>,
    pub(super) data_dir: PathBuf,
    /// The agent that answers the person's decisions, in a debug build.
    pub(super) stand_in: Option<StandIn>,
    pub(super) display_hz: f32,
    pub(super) wake: Option<Wakeup>,
}

/// The host's wake callback, its context and the generation it is called with.
struct HostWake {
    wake: unsafe extern "C" fn(*mut c_void, u64),
    context: *mut c_void,
    generation: u64,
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
        // SAFETY: the host gave this callback and context to be called from any thread.
        unsafe { (self.wake)(self.context, self.generation) };
    }
}

impl BerylClient {
    /// The app `start` describes: replaying a recording from its data folder, or playing a
    /// live game whose replays and ledger go there.
    fn new(start: Start) -> Result<Self, String> {
        let Start {
            fixture,
            data_dir,
            stand_in,
            display_hz,
            wake,
        } = start;
        log_errors_in(&data_dir);
        // An agent stands in for the person only in a debug build.
        #[cfg(not(debug_assertions))]
        let stand_in: Option<StandIn> = stand_in.and(None);
        if let Some(deck) = stand_in.as_ref().and_then(|s| s.deck.as_deref()) {
            crate::options::deck(deck)?;
        }
        let mut client = Client::new(crate::data::embedded()?, Config::LARGEST);
        client.set_build_commit(env!("BERYL_COMMIT"));
        client.handle(app_client::Input::Stories(app_client::stories::embedded()));
        let surface_host = match fixture {
            Some(name) => {
                let replay = Fixture::read(&data_dir, &name)?;
                NativeSurface::new(client, display_hz, wake, |inbox| {
                    surface_fixture_feed(&name, replay, data_dir, display_hz, inbox)
                })
            }
            None => NativeSurface::new(client, display_hz, wake, |inbox| {
                surface_live_feed(data_dir, stand_in, display_hz, inbox)
            }),
        };
        Ok(Self {
            surface_host,
            request_text: CString::default(),
            failed: false,
            #[cfg(feature = "tools")]
            panic_next: false,
            #[cfg(target_os = "android")]
            request_has_text: false,
            #[cfg(target_os = "android")]
            window: None,
        })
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
unsafe fn read_config(config: *const BerylConfig) -> Option<BerylConfig> {
    if config.is_null() {
        return None;
    }
    // SAFETY: a host's config starts with its size, a `uint32_t`.
    let size = unsafe { config.cast::<u32>().read_unaligned() } as usize;
    let length = size.min(size_of::<BerylConfig>());
    let mut read = MaybeUninit::<BerylConfig>::zeroed();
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
/// The client does not use `version_dir` or `handoff` yet: its card store and audio are built
/// into the library, and it has no state to take over.
///
/// # Safety
///
/// `config` must be NULL or point to `config->size` readable bytes of a `BerylConfig`, whose
/// strings are NULL (where allowed) or valid, NUL-terminated and UTF-8 for the length of the
/// call, and whose `wake`, if not NULL, may be called with `context` from any thread for as
/// long as the app lives.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn beryl_client_new(config: *const BerylConfig) -> *mut BerylClient {
    shielded(std::ptr::null_mut(), || {
        // SAFETY: the host's config, as documented.
        let Some(config) = (unsafe { read_config(config) }) else {
            report("beryl_client_new: the config is NULL");
            return std::ptr::null_mut();
        };
        if config.mode != BERYL_MODE_MOBILE && config.mode != BERYL_MODE_COMPUTER {
            report(&format!("beryl_client_new: no mode is {}", config.mode));
            return std::ptr::null_mut();
        }
        // SAFETY: the host passes strings that live for the call, as documented.
        let (fixture, data_dir, stand_in, stand_in_deck, stand_in_opponent) = unsafe {
            (
                optional(config.fixture),
                optional(config.data_dir).unwrap_or_default(),
                optional(config.stand_in),
                optional(config.stand_in_deck),
                optional(config.stand_in_opponent),
            )
        };
        let wake = config.wake.map(|wake| {
            let host = HostWake {
                wake,
                context: config.context,
                generation: config.wake_generation,
            };
            Arc::new(move || host.call()) as Wakeup
        });
        let stand_in = stand_in.map(|agent| StandIn {
            agent,
            deck: stand_in_deck,
            opponent: stand_in_opponent,
            seed: (config.stand_in_seed != 0).then_some(config.stand_in_seed),
        });
        start_client(Start {
            fixture,
            data_dir: PathBuf::from(data_dir),
            stand_in,
            display_hz: config.display_hz,
            wake,
        })
    })
}

/// The app `start` describes, as a pointer for the host, or NULL after writing why to the error
/// log, including when starting panics.
pub(super) fn start_client(start: Start) -> *mut BerylClient {
    shielded(std::ptr::null_mut(), || match BerylClient::new(start) {
        Ok(app) => Box::into_raw(Box::new(app)),
        Err(error) => {
            report(&error);
            std::ptr::null_mut()
        }
    })
}

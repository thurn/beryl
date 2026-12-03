//! One client of a loaded library: `beryl_client_new` and every later call with its pointer,
//! wrapped so that the rest of the host makes no unsafe call. Closing it (`Drop`) calls
//! `beryl_client_close`, which writes the frame log and stops the library's threads.
#![expect(unsafe_code, reason = "calls into the loaded library")]

use std::ffi::{CString, c_void};
use std::path::Path;

use crate::events::Event;
use crate::ffi::{
    Api, BERYL_MODE_COMPUTER, BERYL_STATUS_FAILED, BerylClient, BerylConfig, BerylInsets,
    BerylRequest, BerylWake,
};
use crate::requests::Request;
use crate::wake::{WakeCell, wake};

/// What a client is started with.
pub struct Start<'a> {
    /// The app's writable folder.
    pub data_dir: &'a Path,
    /// The folder of this version's files, or `None` for the files built into the library.
    pub version_dir: Option<&'a Path>,
    /// A recording to replay in place of a live game (test builds).
    pub fixture: Option<&'a str>,
    /// The display's highest refresh rate.
    pub display_hz: f32,
    /// Where the library's wake calls go.
    pub wake: &'static WakeCell,
}

/// A started client.
pub struct Client {
    api: Api,
    app: *mut BerylClient,
}

/// A path or name as the NUL-terminated UTF-8 the interface takes.
fn c_string(text: &str) -> Result<CString, String> {
    CString::new(text).map_err(|_| format!("{text:?} holds a NUL"))
}

impl Client {
    /// Starts a client of `api` in desktop mode, with no handoff.
    pub fn start(api: Api, start: &Start) -> Result<Client, String> {
        let path = |path: &Path| {
            path.to_str()
                .ok_or_else(|| format!("{} is not UTF-8", path.display()))
                .and_then(c_string)
        };
        let data_dir = path(start.data_dir)?;
        let version_dir = start.version_dir.map(path).transpose()?;
        let fixture = start.fixture.map(c_string).transpose()?;
        let config = BerylConfig {
            size: size_of::<BerylConfig>() as u32,
            fixture: fixture
                .as_ref()
                .map_or(std::ptr::null(), |text| text.as_ptr()),
            data_dir: data_dir.as_ptr(),
            stand_in: std::ptr::null(),
            stand_in_deck: std::ptr::null(),
            stand_in_opponent: std::ptr::null(),
            stand_in_seed: 0,
            display_hz: start.display_hz,
            wake: Some(wake),
            context: start.wake.context(),
            mode: BERYL_MODE_COMPUTER,
            version_dir: version_dir
                .as_ref()
                .map_or(std::ptr::null(), |text| text.as_ptr()),
            handoff: std::ptr::null(),
            handoff_len: 0,
            wake_generation: start.wake.generation(),
        };
        // SAFETY: the config is whole, its strings live for the call, and `wake` may be called
        // with the leaked context from any thread for the life of the process.
        let app = unsafe { (api.beryl_client_new)(&raw const config) };
        if app.is_null() {
            return Err("the library did not start; its error log says why".into());
        }
        Ok(Client { api, app })
    }

    /// Whether the client has failed: every later call does nothing.
    pub fn failed(&self) -> bool {
        // SAFETY: `app` is this client's, live until `Drop`.
        unsafe { (self.api.beryl_client_status)(self.app) == BERYL_STATUS_FAILED }
    }

    /// Gives the client a window to draw in: `kind` is `BERYL_WINDOW_APPKIT_VIEW` with a
    /// `CAMetalLayer`, or `BERYL_WINDOW_WIN32` with an `HWND` and its `HINSTANCE`.
    ///
    /// # Safety
    ///
    /// The handles name a live layer or window of `kind`, which outlives the client or its next
    /// `surface_lost`.
    pub unsafe fn surface_window(
        &mut self,
        kind: u32,
        handles: (*mut c_void, *mut c_void),
        (width, height): (u32, u32),
        scale: f32,
    ) -> Result<(), String> {
        // SAFETY: the caller's promise about the handles.
        let status = unsafe {
            (self.api.beryl_client_surface_window)(
                self.app,
                kind,
                handles.0,
                handles.1,
                width,
                height,
                scale,
                BerylInsets::default(),
            )
        };
        ok(status, "the library could not draw in the window")
    }

    /// Has the client draw into an offscreen target of `width` by `height` pixels.
    pub fn offscreen(&mut self, width: u32, height: u32) -> Result<(), String> {
        // SAFETY: `app` is live.
        let status = unsafe { (self.api.beryl_client_offscreen)(self.app, width, height) };
        ok(status, "the library could not draw offscreen")
    }

    /// The window can no longer be drawn in.
    #[expect(
        dead_code,
        reason = "a window that loses its surface comes with the swap"
    )]
    pub fn surface_lost(&mut self) {
        // SAFETY: `app` is live.
        unsafe { (self.api.beryl_client_surface_lost)(self.app) };
    }

    /// Tells the client `event`. `Event::Surface` is the caller's to carry out, with
    /// `surface_window`.
    pub fn send(&mut self, event: Event) {
        let text = |text: &str| CString::new(text.replace('\0', "")).unwrap_or_default();
        // SAFETY: `app` is live, and each string lives for its call.
        unsafe {
            match event {
                Event::Pointer(pointer) => (self.api.beryl_client_pointer)(self.app, pointer),
                Event::Wheel(pointer, unit) => {
                    (self.api.beryl_client_pointer_wheel)(self.app, pointer, unit);
                }
                Event::Key(key) => (self.api.beryl_client_key)(self.app, key),
                Event::Insert(inserted) => {
                    (self.api.beryl_client_text_insert)(self.app, text(&inserted).as_ptr());
                }
                Event::Preedit(composing) => {
                    (self.api.beryl_client_text_preedit)(self.app, text(&composing).as_ptr());
                }
                Event::Surface => {}
            }
        }
    }

    /// The clipboard's text, the answer to a paste request.
    pub fn paste(&mut self, pasted: &str) {
        let pasted = CString::new(pasted.replace('\0', "")).unwrap_or_default();
        // SAFETY: `app` is live and the string lives for the call.
        unsafe { (self.api.beryl_client_paste)(self.app, pasted.as_ptr()) };
    }

    /// `BERYL_SUSPENDED`, `BERYL_RESUMED` or `BERYL_LOW_MEMORY`.
    pub fn lifecycle(&mut self, event: u32) {
        // SAFETY: `app` is live.
        unsafe { (self.api.beryl_client_lifecycle)(self.app, event) };
    }

    /// Draws a frame if one is wanted at `now`, and says when the next is.
    pub fn frame(&mut self, now: u64) -> BerylWake {
        // SAFETY: `app` is live.
        unsafe { (self.api.beryl_client_frame)(self.app, now) }
    }

    /// The next thing the client asks of the platform, skipping kinds this host does not know.
    pub fn next_request(&mut self) -> Option<Request> {
        loop {
            let mut raw = BerylRequest::default();
            // SAFETY: `app` is live and `raw` is writable.
            if !unsafe { (self.api.beryl_client_next_request)(self.app, &raw mut raw) } {
                return None;
            }
            // SAFETY: the text the library gave lives until its next call.
            if let Some(request) = unsafe { Request::from_c(&raw) } {
                return Some(request);
            }
            eprintln!("a request of unknown kind {} was ignored", raw.kind);
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: `app` is live, and is not used again.
        unsafe { (self.api.beryl_client_close)(self.app) };
    }
}

fn ok(status: u32, error: &str) -> Result<(), String> {
    if status == BERYL_STATUS_FAILED {
        Err(error.into())
    } else {
        Ok(())
    }
}

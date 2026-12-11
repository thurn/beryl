//! One client of a loaded library: `vellum_client_new` and every later call with its pointer,
//! wrapped so that the rest of the host makes no unsafe call. Closing it (`Drop`) calls
//! `vellum_client_close`, which writes the frame log and stops the library's threads.
#![expect(unsafe_code, reason = "calls into the loaded library")]

use std::ffi::{CStr, CString, c_void};
use std::path::{Path, PathBuf};
use std::time::Duration;

use winit::event::ElementState;
use winit::keyboard::PhysicalKey;

use crate::events::{Event, Translator};
use crate::ffi::{
    Api, INTERFACE_MAJOR, INTERFACE_MINOR, VELLUM_MODE_COMPUTER, VELLUM_STATUS_FAILED,
    VellumClient, VellumConfig, VellumInsets, VellumPadEvent, VellumPadTuning, VellumRequest,
    VellumWake, VellumWindowSettings,
};
use crate::library::Validator;
use crate::requests::Request;
use crate::swap::{Library, Version, build_commit};
use crate::wake::{WakeCell, wake};

/// The commit this host was built from, which the release build gives in `VELLUM_COMMIT`, for
/// `VellumConfig.host_commit`. `None` for a build that was not given one.
static HOST_COMMIT: std::sync::LazyLock<Option<CString>> = std::sync::LazyLock::new(|| {
    option_env!("VELLUM_COMMIT")
        .filter(|commit| !commit.is_empty())
        .and_then(|commit| CString::new(commit).ok())
});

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
    /// What the previous version's `vellum_client_handoff` gave, to resume from.
    pub handoff: Option<&'a [u8]>,
    /// The update channel the host follows, or `None` when not installed by the updater.
    pub channel: Option<&'a str>,
}

/// A started client. Its pointer is NULL once it has been closed.
pub struct Client {
    api: Api,
    app: *mut VellumClient,
}

/// A path or name as the NUL-terminated UTF-8 the interface takes.
fn c_string(text: &str) -> Result<CString, String> {
    CString::new(text).map_err(|_| format!("{text:?} holds a NUL"))
}

impl Client {
    /// Starts a client of `api` in desktop mode, with the wake cell's current generation.
    pub fn start(api: &Api, start: &Start) -> Result<Client, String> {
        let path = |path: &Path| {
            path.to_str()
                .ok_or_else(|| format!("{} is not UTF-8", path.display()))
                .and_then(c_string)
        };
        let data_dir = path(start.data_dir)?;
        let version_dir = start.version_dir.map(path).transpose()?;
        let fixture = start.fixture.map(c_string).transpose()?;
        let channel = start.channel.map(c_string).transpose()?;
        let (launch_wait_ms, host_ms) = crate::startup::take();
        let config = VellumConfig {
            size: size_of::<VellumConfig>() as u32,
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
            mode: VELLUM_MODE_COMPUTER,
            version_dir: version_dir
                .as_ref()
                .map_or(std::ptr::null(), |text| text.as_ptr()),
            handoff: start.handoff.map_or(std::ptr::null(), <[u8]>::as_ptr),
            handoff_len: start
                .handoff
                .map_or(0, |bytes| u32::try_from(bytes.len()).unwrap_or(0)),
            wake_generation: start.wake.generation(),
            channel: channel
                .as_ref()
                .map_or(std::ptr::null(), |text| text.as_ptr()),
            host_commit: HOST_COMMIT
                .as_deref()
                .map_or(std::ptr::null(), CStr::as_ptr),
            host_interface: INTERFACE_MAJOR << 16 | INTERFACE_MINOR,
            launch_wait_ms,
            host_ms,
        };
        let language =
            crate::language::system_language().map(|tag| CString::new(tag).unwrap_or_default());
        let language = language
            .as_ref()
            .map_or(std::ptr::null(), |tag| tag.as_ptr());
        // SAFETY: the config is whole, its strings and handoff live for the call, and `wake` may be called
        // with the leaked context from any thread for the life of the process.
        let app = unsafe {
            if let Some(start_with_language) = api.vellum_client_new_with_language {
                start_with_language(&raw const config, language)
            } else {
                let app = (api.vellum_client_new)(&raw const config);
                if !app.is_null()
                    && !language.is_null()
                    && let Some(send) = api.vellum_client_language
                {
                    send(app, language);
                }
                app
            }
        };
        if app.is_null() {
            return Err(start_error(
                api,
                "the library did not start; its error log says why",
            ));
        }
        Ok(Client { api: *api, app })
    }

    /// Whether the client has failed, so that every later call does nothing, or is closed.
    pub fn failed(&self) -> bool {
        // SAFETY: `app` is this client's, live until it is closed.
        self.app.is_null()
            || unsafe { (self.api.vellum_client_status)(self.app) == VELLUM_STATUS_FAILED }
    }

    /// The bytes the next version resumes from (`vellum_client_handoff`), or `None` when the
    /// client gives none, as a failed one does.
    pub fn handoff(&mut self) -> Option<Vec<u8>> {
        if self.app.is_null() {
            return None;
        }
        // SAFETY: `app` is live; a NULL buffer asks only for the length.
        let len = unsafe { (self.api.vellum_client_handoff)(self.app, std::ptr::null_mut(), 0) };
        if len == 0 {
            return None;
        }
        let mut bytes = vec![0_u8; len as usize];
        // SAFETY: `bytes` holds `len` writable bytes.
        let written =
            unsafe { (self.api.vellum_client_handoff)(self.app, bytes.as_mut_ptr().cast(), len) };
        (written == len).then_some(bytes)
    }

    /// Ends the client (`vellum_client_close`), which writes its frame log and stops its
    /// threads. Later calls do nothing, and dropping it closes nothing again.
    pub fn close(&mut self) {
        if !self.app.is_null() {
            // SAFETY: `app` is live, and is not used again.
            unsafe { (self.api.vellum_client_close)(self.app) };
            self.app = std::ptr::null_mut();
        }
    }

    /// The commit this client's library was built from, as its `vellum_build_info` names it.
    #[cfg(test)]
    pub fn commit(&self) -> Option<String> {
        library_commit(&self.api)
    }

    /// The JSON string `vellum_build_info` returns for this client's library.
    #[cfg(feature = "test-hooks")]
    pub fn build_info(&self) -> Option<String> {
        // SAFETY: the function takes nothing and returns NULL or a static NUL-terminated string.
        let info = unsafe { (self.api.vellum_build_info)() };
        if info.is_null() {
            return None;
        }
        // SAFETY: as above.
        Some(
            unsafe { CStr::from_ptr(info) }
                .to_string_lossy()
                .into_owned(),
        )
    }

    /// How many threads this client's library still has in its thread registry. May be called
    /// after `close`.
    #[cfg(feature = "test-hooks")]
    pub fn threads_running(&self) -> u32 {
        // SAFETY: `vellum_threads_running` takes no client and may be called after close.
        unsafe { (self.api.vellum_threads_running)() }
    }

    /// Gives the client a window to draw in: `kind` is `VELLUM_WINDOW_APPKIT_VIEW` with a
    /// `CAMetalLayer`, or `VELLUM_WINDOW_WIN32` with an `HWND` and its `HINSTANCE`. `safe_area`
    /// is how far in from each edge, in points, the client keeps its text and controls, such as
    /// below the camera notch of a Mac laptop in full screen.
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
        safe_area: VellumInsets,
    ) -> Result<(), String> {
        // SAFETY: the caller's promise about the handles.
        let status = unsafe {
            (self.api.vellum_client_surface_window)(
                self.app,
                kind,
                handles.0,
                handles.1,
                width,
                height,
                scale,
                safe_area,
            )
        };
        if status == VELLUM_STATUS_FAILED {
            Err(start_error(
                &self.api,
                "the library could not draw in the window",
            ))
        } else {
            Ok(())
        }
    }

    /// Has the client draw into an offscreen target of `width` by `height` pixels.
    pub fn offscreen(&mut self, width: u32, height: u32) -> Result<(), String> {
        // SAFETY: `app` is live.
        let status = unsafe { (self.api.vellum_client_offscreen)(self.app, width, height) };
        ok(status, "the library could not draw offscreen")
    }

    /// The window can no longer be drawn in.
    #[expect(dead_code, reason = "no window event loses the surface yet")]
    pub fn surface_lost(&mut self) {
        // SAFETY: `app` is live.
        unsafe { (self.api.vellum_client_surface_lost)(self.app) };
    }

    /// `send` for an event the operating system stamped `age` before now, where the host knows
    /// (`vellum_client_input_age`, interface minor 8). The age goes only with a pointer or key
    /// event, which is what the library applies it to.
    pub fn send_aged(&mut self, event: Event, age: Option<Duration>) {
        let input = matches!(
            event,
            Event::Pointer(_) | Event::Wheel(..) | Event::Key(_) | Event::KeyCode(_)
        );
        if let (true, Some(age), Some(tell)) = (input, age, self.api.vellum_client_input_age) {
            let age_ns = u64::try_from(age.as_nanos()).unwrap_or(u64::MAX);
            // SAFETY: `app` is live.
            unsafe { tell(self.app, age_ns) };
        }
        self.send(event);
    }

    /// Tells the client `event`. `Event::Surface` is the caller's to carry out, with
    /// `surface_window`.
    pub fn send(&mut self, event: Event) {
        let text = |text: &str| CString::new(text.replace('\0', "")).unwrap_or_default();
        // SAFETY: `app` is live, and each string lives for its call.
        unsafe {
            match event {
                Event::Pointer(pointer) => (self.api.vellum_client_pointer)(self.app, pointer),
                Event::Wheel(pointer, unit) => {
                    (self.api.vellum_client_pointer_wheel)(self.app, pointer, unit);
                }
                Event::Key(key) => (self.api.vellum_client_key)(self.app, key),
                Event::KeyCode(key) => {
                    if let Some(send) = self.api.vellum_client_key_code {
                        send(self.app, key);
                    }
                }
                Event::Insert(inserted) => {
                    (self.api.vellum_client_text_insert)(self.app, text(&inserted).as_ptr());
                }
                Event::Preedit(composing) => {
                    (self.api.vellum_client_text_preedit)(self.app, text(&composing).as_ptr());
                }
                Event::FileDropped(path, (x, y)) => {
                    if let Some(drop) = self.api.vellum_client_file_dropped {
                        let path = text(&path.to_string_lossy());
                        drop(self.app, path.as_ptr(), x, y);
                    }
                }
                Event::Focused(_) | Event::Surface => {}
            }
        }
    }

    /// The event that tells the library about a key: `Event::KeyCode` when the library exports
    /// `vellum_client_key_code` (interface minor 7), else `Event::Key`. Only a key that has no
    /// usage on the keyboard page goes through `vellum_client_key` to a library that has both.
    pub fn key_event(
        &self,
        translator: &Translator,
        key: PhysicalKey,
        state: ElementState,
        repeat: bool,
    ) -> Option<Event> {
        if self.api.vellum_client_key_code.is_some() {
            translator.key_code(key, state, repeat)
        } else {
            translator.key(key, state, repeat)
        }
    }

    /// The clipboard's text, the answer to a paste request.
    pub fn paste(&mut self, pasted: &str) {
        let pasted = CString::new(pasted.replace('\0', "")).unwrap_or_default();
        // SAFETY: `app` is live and the string lives for the call.
        unsafe { (self.api.vellum_client_paste)(self.app, pasted.as_ptr()) };
    }

    /// `VELLUM_SUSPENDED`, `VELLUM_RESUMED` or `VELLUM_LOW_MEMORY`.
    pub fn lifecycle(&mut self, event: u32) {
        // SAFETY: `app` is live.
        unsafe { (self.api.vellum_client_lifecycle)(self.app, event) };
    }

    pub fn window_settings(&self) -> Option<VellumWindowSettings> {
        let read = self.api.vellum_client_window_settings?;
        let mut settings = VellumWindowSettings::default();
        // SAFETY: the client is live and the output is writable.
        (unsafe { read(self.app, &raw mut settings) } != VELLUM_STATUS_FAILED).then_some(settings)
    }

    pub fn pad_tuning(&self) -> Option<VellumPadTuning> {
        let read = self.api.vellum_client_pad_tuning?;
        let mut tuning = VellumPadTuning::default();
        // SAFETY: the client is live and the output is writable.
        (unsafe { read(self.app, &raw mut tuning) } != VELLUM_STATUS_FAILED).then_some(tuning)
    }

    pub fn fullscreen(&mut self, fullscreen: bool) {
        if let Some(send) = self.api.vellum_client_fullscreen {
            // SAFETY: this client's pointer is live.
            unsafe { send(self.app, fullscreen) };
        }
    }

    pub fn window_size(&mut self, (width, height): (u32, u32)) {
        if let Some(send) = self.api.vellum_client_window_size {
            // SAFETY: this client's pointer is live.
            unsafe { send(self.app, width, height) };
        }
    }

    pub fn display_hz(&mut self, hz: f32) {
        if let Some(send) = self.api.vellum_client_display_hz {
            // SAFETY: this client's pointer is live.
            unsafe { send(self.app, hz) };
        }
    }

    pub fn reduce_motion(&mut self, reduced: bool) {
        if let Some(send) = self.api.vellum_client_reduce_motion {
            // SAFETY: this client's pointer is live.
            unsafe { send(self.app, reduced) };
        }
    }

    pub fn pad(&mut self, event: crate::gamepad::PadEvent) {
        if let Some(send) = self.api.vellum_client_pad {
            // SAFETY: this client's pointer is live.
            unsafe { send(self.app, VellumPadEvent::from(event)) };
        }
    }

    /// Draws a frame if one is wanted at `now`, and says when the next is and whether this call
    /// put a frame on screen. A library older than `vellum_client_frames_shown` cannot say, so
    /// each of its frame calls is taken as drawn, as hosts did before that function.
    pub fn frame(&mut self, now: u64, fullscreen: bool) -> (VellumWake, bool) {
        let shown = self.api.vellum_client_frames_shown;
        // SAFETY: `app` is live.
        unsafe {
            let before = shown.map(|shown| shown(self.app));
            let wake = if let Some(frame) = self.api.vellum_client_frame_window {
                frame(self.app, now, fullscreen)
            } else {
                (self.api.vellum_client_frame)(self.app, now)
            };
            let drawn = shown
                .zip(before)
                .is_none_or(|(shown, before)| shown(self.app) > before);
            (wake, drawn)
        }
    }

    /// The next thing the client asks of the platform, skipping kinds this host does not know.
    pub fn next_request(&mut self) -> Option<Request> {
        loop {
            let mut raw = VellumRequest::default();
            // SAFETY: `app` is live and `raw` is writable.
            if !unsafe { (self.api.vellum_client_next_request)(self.app, &raw mut raw) } {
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
        self.close();
    }
}

/// The commit `api`'s library was built from, as its `vellum_build_info` names it.
pub fn library_commit(api: &Api) -> Option<String> {
    // SAFETY: the function takes nothing and returns NULL or a static NUL-terminated string.
    let info = unsafe { (api.vellum_build_info)() };
    if info.is_null() {
        return None;
    }
    // SAFETY: as above.
    build_commit(&unsafe { CStr::from_ptr(info) }.to_string_lossy())
}

/// A library that passed pre-load validation and was loaded by [`Api::load`], together with its
/// resolved version folder.
pub struct LoadedLibrary {
    pub api: Api,
    pub version_dir: Option<PathBuf>,
}

/// The swap's calls on real libraries, for one window or offscreen target, which `attach`
/// gives a new client.
pub struct Libraries<'a, A> {
    pub validator: &'a Validator,
    pub data_dir: &'a Path,
    pub fixture: Option<&'a str>,
    pub display_hz: f32,
    pub wake: &'static WakeCell,
    pub channel: Option<&'a str>,
    pub attach: A,
}

impl<A: FnMut(&mut Client) -> Result<(), String>> Library for Libraries<'_, A> {
    type Loaded = LoadedLibrary;
    type Client = Client;

    fn handoff(&mut self, client: &mut Client) -> Option<Vec<u8>> {
        client.handoff()
    }

    fn close(&mut self, client: &mut Client) {
        client.close();
        #[cfg(feature = "test-hooks")]
        println!("test-hook: closed-threads {}", client.threads_running());
    }

    fn advance(&mut self) -> u64 {
        self.wake.advance()
    }

    fn load(&mut self, version: &Version) -> Result<LoadedLibrary, String> {
        let validated = self.validator.validate(&version.source)?;
        let api = Api::load(&validated)?;
        Ok(LoadedLibrary {
            api,
            version_dir: validated.version_dir().map(Path::to_path_buf),
        })
    }

    fn start(
        &mut self,
        loaded: LoadedLibrary,
        _version: &Version,
        handoff: Option<&[u8]>,
        generation: u64,
    ) -> Result<Client, String> {
        debug_assert_eq!(generation, self.wake.generation());
        Client::start(
            &loaded.api,
            &Start {
                data_dir: self.data_dir,
                version_dir: loaded.version_dir.as_deref(),
                fixture: self.fixture,
                display_hz: self.display_hz,
                wake: self.wake,
                handoff,
                channel: self.channel,
            },
        )
    }

    fn attach(&mut self, client: &mut Client) -> Result<(), String> {
        (self.attach)(client)
    }

    fn failed(&mut self, client: &mut Client) -> bool {
        client.failed()
    }
}

fn start_error(api: &Api, fallback: &str) -> String {
    if let Some(read) = api.vellum_client_start_error {
        // SAFETY: the return value is NULL or a C string valid until the next startup or
        // surface call. Copy it before calling the library again.
        let text = unsafe { read() };
        if !text.is_null() {
            return unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned();
        }
    }
    fallback.to_owned()
}

fn ok(status: u32, error: &str) -> Result<(), String> {
    if status == VELLUM_STATUS_FAILED {
        Err(error.into())
    } else {
        Ok(())
    }
}

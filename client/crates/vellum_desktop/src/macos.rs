//! The macOS calls the host makes that winit does not: the layer-backed view whose
//! `CAMetalLayer` the library draws into, a display link on it that paces frames, and where the
//! pointer is now. Ported from the developer host's `vellum_host/src/macos.rs`.
//!
//! The library is given the layer and never the view. Given a view, wgpu's Metal backend makes
//! its own layer of an Objective-C class registered under a fixed name, and a second copy of the
//! library in the process (after a swap) would panic registering the same name again.
#![expect(unsafe_code, reason = "AppKit and Core Animation calls through objc2")]

use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSAutoresizingMaskOptions, NSEvent, NSEventType, NSView};
use objc2_foundation::{NSObject, NSPoint, NSRunLoop, NSRunLoopCommonModes};
#[cfg(feature = "test-hooks")]
use objc2_foundation::{NSRect, NSSize};
use objc2_quartz_core::{CACurrentMediaTime, CADisplayLink, CAFrameRateRange, CAMetalLayer};
use winit::dpi::PhysicalPosition;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

define_class!(
    // SAFETY: a subclass of `NSView` that overrides only `hitTest:`, and has no `Drop`.
    #[unsafe(super(NSView, objc2_app_kit::NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VellumDesktopMetalView"]
    struct MetalView;

    impl MetalView {
        /// Lets every mouse event through to winit's view beneath, which reads them.
        // SAFETY: `hitTest:` takes a point and returns a view or nil.
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> *mut NSView {
            std::ptr::null_mut()
        }
    }
);

/// The view over the window's content that holds the layer the library draws into.
pub struct Surface {
    view: Retained<MetalView>,
    layer: Retained<CAMetalLayer>,
}

impl Surface {
    /// A layer-backed view filling `window`'s content view, with a `CAMetalLayer` the host made.
    /// `None` where the window has no `AppKit` view or this is not the main thread.
    pub fn new(window: &Window) -> Option<Surface> {
        let mtm = MainThreadMarker::new()?;
        let content = content_view(window)?;
        let frame = content.bounds();
        // SAFETY: `initWithFrame:` on a freshly allocated view.
        let view: Retained<MetalView> =
            unsafe { msg_send![MetalView::alloc(mtm), initWithFrame: frame] };
        let layer = CAMetalLayer::new();
        // A layer-hosting view: the layer is set before `wantsLayer`, so AppKit leaves it alone.
        view.setLayer(Some(&layer));
        view.setWantsLayer(true);
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        content.addSubview(&view);
        let surface = Surface { view, layer };
        surface.fit(window.scale_factor());
        Some(surface)
    }

    /// Keeps the layer's frame and scale in step with the view, after a resize or a move to a
    /// display of another scale.
    pub fn fit(&self, scale: f64) {
        self.layer.setFrame(self.view.bounds());
        self.layer.setContentsScale(scale);
    }

    /// The edges of the view that the system keeps something over, in points: on a Mac laptop
    /// with a camera notch, the band at the top that the notch and the menu bar cover while the
    /// window is in full screen. `AppKit` reports it as the view's `safeAreaInsets` (macOS 11),
    /// and it is zero for a window that is not in full screen.
    pub fn safe_area(&self) -> crate::ffi::VellumInsets {
        let inset = self.view.safeAreaInsets();
        crate::ffi::VellumInsets {
            top: inset.top as f32,
            right: inset.right as f32,
            bottom: inset.bottom as f32,
            left: inset.left as f32,
        }
    }

    /// The layer, as `vellum_client_surface_window` takes it.
    pub fn layer(&self) -> *mut c_void {
        Retained::as_ptr(&self.layer).cast_mut().cast()
    }
}

/// winit's content view of `window`.
fn content_view(window: &Window) -> Option<&NSView> {
    let RawWindowHandle::AppKit(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let view: NonNull<NSView> = handle.ns_view.cast();
    // SAFETY: winit's AppKit handle points at the window's live content view, which outlives
    // the window's borrow, and it is used only on the main thread.
    Some(unsafe { view.as_ref() })
}

/// What the display link's target holds: what to do on each tick.
struct Ivars {
    tick: Box<dyn Fn()>,
}

define_class!(
    // SAFETY: a subclass of `NSObject`, which has no subclassing requirements, with no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VellumDesktopDisplayLinkTicker"]
    #[ivars = Ivars]
    struct Ticker;

    impl Ticker {
        // SAFETY: `tick:` takes the `CADisplayLink` that fired, as the link calls it.
        #[unsafe(method(tick:))]
        fn tick(&self, _link: &CADisplayLink) {
            (self.ivars().tick)();
        }
    }
);

/// A display link on the surface's view: a timer macOS fires once per display refresh, at the
/// rate the library asks for. Without one, winit's on-demand redraws never ask for more than
/// macOS chooses, and a window ran at 60 Hz on a 120 Hz display.
pub struct DisplayLink {
    link: Retained<CADisplayLink>,
    running: bool,
    hz: f32,
}

impl DisplayLink {
    /// A paused display link on `surface`'s view at `hz` frames a second, calling `tick` on
    /// each refresh. `None` off the main thread.
    pub fn new(surface: &Surface, hz: f32, tick: impl Fn() + 'static) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let ticker = Ticker::alloc(mtm).set_ivars(Ivars {
            tick: Box::new(tick),
        });
        // SAFETY: `NSObject`'s `init` on a freshly allocated object.
        let ticker: Retained<Ticker> = unsafe { msg_send![super(ticker), init] };
        let target: &AnyObject = &ticker;
        // SAFETY: NSView's `displayLinkWithTarget:selector:` (macOS 14); `tick:` is a method of
        // `Ticker` that takes the display link, and the link retains its target.
        let link = unsafe {
            surface
                .view
                .displayLinkWithTarget_selector(target, sel!(tick:))
        };
        link.setPreferredFrameRateRange(range(hz));
        // SAFETY: CADisplayLink's `addToRunLoop:forMode:` with the main run loop in the common
        // modes, so ticks continue while the window is resized or a menu is open.
        unsafe { link.addToRunLoop_forMode(&NSRunLoop::mainRunLoop(), NSRunLoopCommonModes) };
        link.setPaused(true);
        Some(Self {
            link,
            running: false,
            hz,
        })
    }

    /// Asks for `hz` frames a second from now on.
    pub fn set_rate(&mut self, hz: f32) {
        if hz > 0.0 && (hz - self.hz).abs() > 0.01 {
            self.hz = hz;
            self.link.setPreferredFrameRateRange(range(hz));
        }
    }

    /// Runs the link while frames are wanted and pauses it otherwise.
    pub fn set_running(&mut self, running: bool) {
        if self.running != running {
            self.running = running;
            self.link.setPaused(!running);
        }
    }
}

/// The frame rate range that asks for exactly `hz`.
fn range(hz: f32) -> CAFrameRateRange {
    CAFrameRateRange {
        minimum: hz,
        maximum: hz,
        preferred: hz,
    }
}

impl Drop for DisplayLink {
    fn drop(&mut self) {
        self.link.invalidate();
    }
}

/// Where the pointer is now over `window`'s content view, in physical pixels from its top
/// left, as the window server has it rather than as the mouse events waiting for the app say.
/// The move events of a drag can reach the app a tenth of a second late, in bursts, while the
/// cursor on screen does not wait for them. `None` where the window has no `AppKit` view or this
/// is not the main thread.
///
/// The position is `NSEvent`'s `mouseLocation`, the cursor's own. `NSWindow`'s
/// `mouseLocationOutsideOfEventStream` waits for the same events: a player's capture under load
/// showed the dragged card held in place for up to 1000 ms, then jumping 413 points, while every
/// frame was drawn on time.
pub fn pointer_now(window: &Window) -> Option<PhysicalPosition<f64>> {
    MainThreadMarker::new()?;
    let view = content_view(window)?;
    let in_window = view
        .window()?
        .convertPointFromScreen(NSEvent::mouseLocation());
    // winit's view is flipped, so this is from its top left, as winit's own mouse events are.
    let in_view = view.convertPoint_fromView(in_window, None);
    let scale = window.scale_factor();
    Some(PhysicalPosition::new(in_view.x * scale, in_view.y * scale))
}

/// How long ago macOS stamped the mouse or key event `AppKit` is dispatching, or `None`
/// outside such an event or off the main thread. winit turns the event into a window event while
/// `AppKit` dispatches it, so the host calls this from the window event, and the frame log keeps
/// the stamp beside the time the client took the event.
///
/// Another app's event tap sits between the stamp and the app: a filtering tap on mouse drags or
/// keys (as `BetterTouchTool` installs) holds each event until that app's thread returns it, and
/// macOS gives up on a tap only after about a second. A player's capture under load showed a
/// dragged card standing still for up to 1000 ms while every frame was drawn on time.
pub fn event_age() -> Option<Duration> {
    let mtm = MainThreadMarker::new()?;
    let event = NSApplication::sharedApplication(mtm).currentEvent()?;
    let stamped = [
        NSEventType::MouseMoved,
        NSEventType::LeftMouseDown,
        NSEventType::LeftMouseUp,
        NSEventType::LeftMouseDragged,
        NSEventType::RightMouseDown,
        NSEventType::RightMouseUp,
        NSEventType::RightMouseDragged,
        NSEventType::OtherMouseDown,
        NSEventType::OtherMouseUp,
        NSEventType::OtherMouseDragged,
        NSEventType::KeyDown,
        NSEventType::KeyUp,
    ];
    if !stamped.contains(&event.r#type()) {
        return None;
    }
    // An event's time stamp and `CACurrentMediaTime` are both seconds since the machine
    // started, not counting sleep.
    let age = CACurrentMediaTime() - event.timestamp();
    Some(Duration::try_from_secs_f64(age).unwrap_or(Duration::ZERO))
}

/// A standalone `CAMetalLayer` with no window, used by `--layer` under `test-hooks` so a
/// headless swap exercises a real Metal surface rather than an offscreen texture.
#[cfg(feature = "test-hooks")]
pub struct HeadlessLayer {
    layer: Retained<CAMetalLayer>,
}

#[cfg(feature = "test-hooks")]
impl HeadlessLayer {
    /// Creates a `CAMetalLayer` sized to `width` by `height` pixels at scale 1.
    pub fn new(width: u32, height: u32) -> Self {
        let size = NSSize::new(f64::from(width), f64::from(height));
        let layer = CAMetalLayer::new();
        layer.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), size));
        layer.setContentsScale(1.0);
        layer.setDrawableSize(size);
        Self { layer }
    }

    /// Gives `client` this layer via `vellum_client_surface_window`.
    pub fn attach(
        &self,
        client: &mut crate::client::Client,
        size: (u32, u32),
    ) -> Result<(), String> {
        let ptr = Retained::as_ptr(&self.layer).cast_mut().cast();
        // SAFETY: `self.layer` is a live `CAMetalLayer` that outlives `client` in `offscreen::run`.
        unsafe {
            client.surface_window(
                crate::ffi::VELLUM_WINDOW_APPKIT_VIEW,
                (ptr, std::ptr::null_mut()),
                size,
                1.0,
                crate::ffi::VellumInsets::default(),
            )
        }
    }
}

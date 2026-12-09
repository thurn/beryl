//! macOS reduce-motion preference: reads `NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion`
//! and observes `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification` so changes reach the
//! event loop while the window is open.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSWorkspace, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification};
use objc2_foundation::{NSNotification, NSObject};
use winit::event_loop::EventLoopProxy;

use crate::winit_host::UserEvent;

/// Whether macOS currently has Reduce Motion enabled in Accessibility Display settings.
#[must_use]
pub(crate) fn reduce_motion() -> bool {
    NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

struct Ivars {
    proxy: EventLoopProxy<UserEvent>,
}

define_class!(
    // SAFETY: `define_class!` declares an Objective-C subclass of `NSObject`, which has no
    // subclassing requirements, and `Observer` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "VellumClientMotionObserver"]
    #[ivars = Ivars]
    struct Observer;

    impl Observer {
        // SAFETY: `displayOptionsChanged:` takes the `NSNotification` posted by
        // `NSWorkspace.sharedWorkspace.notificationCenter`.
        #[unsafe(method(displayOptionsChanged:))]
        fn display_options_changed(&self, _notification: &NSNotification) {
            let reduced = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
            let _ = self.ivars().proxy.send_event(UserEvent::ReduceMotion(reduced));
        }
    }
);

impl Observer {
    #[expect(unsafe_code, reason = "NSObject's `init` through Objective-C")]
    fn new(proxy: EventLoopProxy<UserEvent>, mtm: MainThreadMarker) -> Retained<Observer> {
        let this = Self::alloc(mtm).set_ivars(Ivars { proxy });
        // SAFETY: `NSObject`'s `init` on a freshly allocated object.
        unsafe { msg_send![super(this), init] }
    }
}

/// Observes `NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification` and forwards the
/// updated reduce-motion flag to the winit event loop until dropped.
pub(crate) struct MotionObserver {
    observer: Retained<Observer>,
}

impl MotionObserver {
    /// Registers an observer on `NSWorkspace.sharedWorkspace.notificationCenter`, or returns
    /// `None` off the main thread.
    #[expect(
        unsafe_code,
        reason = "registering an Objective-C notification observer on NSWorkspace's notificationCenter"
    )]
    pub(crate) fn new(proxy: EventLoopProxy<UserEvent>) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let observer = Observer::new(proxy, mtm);
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let target: &AnyObject = &observer;
        // SAFETY: `target` is an `Observer` instance that implements `displayOptionsChanged:` and
        // stays retained in `Self` until `Drop` removes it from `center`.
        unsafe {
            center.addObserver_selector_name_object(
                target,
                sel!(displayOptionsChanged:),
                Some(NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification),
                None,
            );
        }
        Some(Self { observer })
    }
}

impl Drop for MotionObserver {
    #[expect(
        unsafe_code,
        reason = "removing an Objective-C notification observer from NSWorkspace's notificationCenter"
    )]
    fn drop(&mut self) {
        let center = NSWorkspace::sharedWorkspace().notificationCenter();
        let target: &AnyObject = &self.observer;
        // SAFETY: `target` was registered with `center` in `MotionObserver::new`.
        unsafe {
            center.removeObserver(target);
        }
    }
}

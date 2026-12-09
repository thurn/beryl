//! The GPU timer's worker thread ends when the timer drops, so that a host closing the client
//! leaves no thread holding a clone of the device.

use std::time::Instant;

use vellum_render::{Limits, Renderer};

const NAME: &str = "scene GPU timing";

#[test]
fn the_timer_thread_is_joined_when_the_timer_drops() {
    let renderer =
        Renderer::headless(Limits::Default, crate::lighting()).expect("a GPU adapter and device");
    let timer = renderer.gpu_timer(Instant::now(), || {});
    assert!(vellum_threads::registry::running().contains(&NAME.to_owned()));
    drop(timer);
    // No other test of this binary starts a timer, so the name is this timer's alone.
    assert!(!vellum_threads::registry::running().contains(&NAME.to_owned()));
    drop(renderer);
}

//! Every gated board draws on a device with wgpu's downlevel limits, the OpenGL ES 3.0 and WebGL
//! 2 feature set of the floor (docs/vellum-3d.md, "The Baseline tier": clamped limits in the
//! automated checks). The renderer records a validation error nobody captures (`fault`), so a
//! buffer, texture or shader the floor could not take fails the test.

use kit_base::geometry::Size;
use vellum_inspect::gate::{BOARDS, Playback, rank};
use vellum_render::{Limits, Renderer, Target};

/// The largest window the downlevel limits allow a target for: their 2D textures are at most
/// 2,048 pixels on a side, so the gates' own 2880 by 1800 target cannot be made.
const WINDOW: Size = Size {
    width: 1920.0,
    height: 1080.0,
};

#[test]
fn every_gated_board_draws_within_the_floors_limits() {
    let lighting = vellum_inspect::data::checkout().expect("tuning").lighting;
    let mut renderer =
        Renderer::headless(Limits::Downlevel, lighting).expect("a GPU adapter and device");
    let mut target = Target::offscreen(&renderer, WINDOW.width as u32, WINDOW.height as u32);
    for name in BOARDS {
        // The frames with the most work, which hold the most records.
        let ranked = rank(name).expect("a gated board");
        let mut playback = Playback::in_window(name, WINDOW, 1.0).expect("a gated board");
        let mut drawn = 0;
        while let Some(moment) = playback.moment() {
            playback.handle();
            let frame = playback.frame();
            if ranked.contains(&moment.frame) {
                renderer.render(frame, &mut target);
                drawn += 1;
            }
        }
        renderer.finish();
        assert_eq!(renderer.fault(), None, "{name}: the GPU reported a fault");
        assert_eq!(drawn, ranked.len(), "{name}: every ranked frame was drawn");
    }
}

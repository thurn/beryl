//! What a host would do for the client in a run: open its window, deliver its icons, the card
//! faces it asks for and the glyphs its text needs, and draw its frames.

use std::sync::Arc;

use app_client::driver::stub_client_icons;
use app_client::{Client, Config, Input};
use kit_base::data::Data;
use kit_frame::frame::Frame;
use kit_probe::agent::checks::{KeptArrow, keep_arrows, lines_hold};
use kit_probe::agent::{Context, Fault};
use kit_probe::driver::atlas::{STUB_PAGE, stub_glyph};
use kit_ui::input::{AssetReady, GlyphCell, Input as DeviceInput, Size};

use super::{Autoplay, SCALE, nav};

/// The frame at `now`, drawn again after each delivery of the glyphs it asked for, as a host's
/// glyph worker would deliver them before the frame that asked is shown. Text whose glyphs
/// arrive can ask for more at another size, so this repeats a few times.
pub(super) fn draw(client: &mut Client, now: u64) -> &Frame {
    client.frame(now);
    for _ in 0..4 {
        if !fill_glyphs(client) {
            break;
        }
        client.frame(now);
    }
    client.last_frame()
}

/// A client in a window of `size`, recording its scripts for the segment checks.
pub(super) fn client(data: &Arc<Data>, size: Size) -> Client {
    let mut client = Client::new(
        data.clone(),
        Config {
            elements: 4096,
            draws: 8192,
            name_bytes: 131_072,
        },
    );
    client.record();
    let profile = data.profiles.for_size(size);
    client.handle(Input::Device(DeviceInput::Surface {
        size,
        scale: SCALE,
        safe_area: profile.test_safe_area(),
    }));
    client.handle(Input::Device(DeviceInput::Assets(stub_client_icons(
        SCALE,
        &data.profiles,
    ))));
    client
}

/// Gives every glyph the client has asked for a made-up cell on the stub atlas page, as the
/// recording driver's stub atlas does (`kit_probe::driver::atlas`), so that text is drawn and
/// the "drawn" check judges only what no host could deliver.
/// Whether it gave any.
fn fill_glyphs(client: &mut Client) -> bool {
    let glyphs: Vec<GlyphCell> = client.wanted_glyphs().map(stub_glyph).collect();
    if glyphs.is_empty() {
        return false;
    }
    client.handle(Input::Device(DeviceInput::Assets(AssetReady::Glyphs {
        page: STUB_PAGE,
        glyphs,
    })));
    true
}

/// Gives the client every card face as ready, as a host whose asset workers had prepared them
/// all would, after the session sent new card records.
pub(super) fn fill_faces(client: &mut Client) {
    let ready: Vec<AssetReady> = client.faces().all_ready().collect();
    for ready in ready {
        client.handle(Input::Device(DeviceInput::Assets(ready)));
    }
}

impl Autoplay {
    /// The faults the frame checks find in the client's last frame, with `kept` updated to the
    /// arrows of that frame.
    pub(super) fn frame_faults(
        &mut self,
        client: &Client,
        context: &Context,
        kept: &mut Vec<KeptArrow>,
    ) -> Vec<Fault> {
        let frame = client.last_frame();
        let mut faults = (self.check)(frame, context);
        faults.extend(lines_hold(kept, frame, context));
        if self.navigating {
            faults.extend(nav::reachable(client, context));
        }
        keep_arrows(frame, kept);
        faults
    }
}

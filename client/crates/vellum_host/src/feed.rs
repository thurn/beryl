//! What a host's app adds to the frame loop (`frames::FrameLoop`).

use std::time::Instant;

use app_client::Client;
use app_client::Input;
use app_client::command::{Request, SessionError};
use kit_frame::frame::Wake;
use vellum_render::{GpuFault, Picture};

use crate::frames::{Opened, Ticked};
use crate::timing::Timing;

/// What a host's app adds to the loop: inputs it gives the client before a frame (a recording's
/// views), what it does with the client's queues after one (commands for the session thread),
/// and when it next needs a tick of its own.
pub trait Feed {
    /// Called once, when the host has opened its window or target and before the first frame.
    fn opened(&mut self, _opened: &Opened) {}

    /// Sees every input before the client does.
    fn input(&mut self, _input: &Input) {}

    /// Sees an input before the client does, with when the operating system stamped the event
    /// that made it (`FrameLoop::handle_stamped`). By default the same as `input`.
    fn stamped_input(&mut self, input: &Input, _stamped: Instant) {
        self.input(input);
    }

    /// Sees a refused `Reply::Done`, `Reply::Started` or `Reply::DecisionAction` before the client gets
    /// the reply. The app can record the error here.
    fn failed(&mut self, _error: &SessionError) {}

    /// Called on a tick before the frame is made, with the client's clock.
    fn before(&mut self, _client: &mut Client, _clock: u64) {}

    /// Called after each frame the loop drew.
    fn after(&mut self, _client: &mut Client, _ticked: &Ticked) {}

    /// Sees each of the client's requests before the host carries it out, as the sound
    /// requests that the app plays and the settings it saves.
    fn request(&mut self, _request: &Request) {}

    /// A request of the feed's own for the platform, which the host carries out before the
    /// client's.
    fn platform_request(&mut self) -> Option<Request> {
        None
    }

    /// When the feed next needs a frame, beside the client's own wake.
    fn wake(&self) -> Wake {
        Wake::Never
    }

    /// Whether the feed wants a picture of the frame just drawn. Asked after every frame.
    fn capture_wanted(&mut self) -> bool {
        false
    }

    /// A picture the feed asked for, once the GPU has finished it: some frames after the one it
    /// shows. An error when it could not be read back, as when the GPU device was lost; every
    /// picture asked for gets one call, so a feed can match them to what it asked.
    fn captured(&mut self, _picture: Result<Picture, String>) {}

    /// The GPU device failed (`vellum_render::Renderer::fault`), and nothing more will be drawn.
    /// Called once, after the first frame the renderer refused. The host then closes the app,
    /// or on a phone keeps it alive without drawing; this is where an app writes it down.
    fn gpu_fault(&mut self, _fault: &GpuFault) {}

    /// Scripts of actions to play now, each with an id, on the display's clock from this tick.
    /// Unlike the run's own script, a finished one does not end the run.
    #[cfg(feature = "drive")]
    fn scripts(&mut self) -> Vec<(u64, crate::drive::Drive)> {
        Vec::new()
    }

    /// The script with this id has been played, or stopped with an error.
    #[cfg(feature = "drive")]
    fn script_done(&mut self, _id: u64, _result: Result<(), String>) {}

    /// Starts the live diagnostic clock and receives its events.
    fn timing_started(&mut self, _epoch: Instant) {}
    fn timing(&mut self, _event: &Timing) {}

    /// Whether the feed has nothing more to show, as when the game it plays is over: the host
    /// then ends the run.
    fn ended(&self) -> bool {
        false
    }

    /// Adds what the feed holds to the state handed to the next version of the library when
    /// the app updates itself while it runs (`Client::handoff`), such as the music track and its
    /// position. A key the client core wrote is the core's.
    fn handoff(&mut self, _handoff: &mut serde_json::Map<String, serde_json::Value>) {}

    /// Called once when the host's run is ending, after its last frame. On macOS a desktop host
    /// calls this from winit's `exiting`, which Cmd+Q reaches through
    /// `applicationWillTerminate:`, and the process then ends without returning from the event
    /// loop, so a feed writes here whatever must outlast the run.
    fn exiting(&mut self) {}

    /// Waits for workers that need an explicit join before the native host drops this feed.
    fn shutdown_workers(&mut self) {}
}

/// A feed that adds nothing.
pub struct NoFeed;

impl Feed for NoFeed {}

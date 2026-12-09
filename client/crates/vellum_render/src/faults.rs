//! What the renderer does when its GPU device fails. wgpu's default handler for an error that
//! no error scope catches panics, and a lost device (a driver reset, a Windows TDR, an unplugged
//! external GPU) was a panic on the frame thread or a black window. The renderer registers its
//! own handlers on every device it requests: they record the first fault, and from then on the
//! renderer draws nothing more and every read-back of a picture returns an error.

use std::sync::{Arc, Mutex, PoisonError};

use crate::renderer::Renderer;

/// What went wrong with the GPU device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaultKind {
    /// The device was lost, or destroyed. Nothing recovers it: the app makes a new renderer, or
    /// closes.
    Lost,
    /// The device reported an error that no error scope caught: a validation error, or memory
    /// running out. The device's state after one is unknown, so it is treated as lost.
    Error,
}

/// The first fault the GPU device reported, with wgpu's description of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuFault {
    pub kind: FaultKind,
    pub message: String,
}

/// Where a device's handlers record its first fault. They run on whatever thread wgpu calls
/// them on, so the record is shared.
pub(crate) type Faults = Arc<Mutex<Option<GpuFault>>>;

/// Registers the device-lost callback and the uncaptured-error handler on `device`, and gives
/// the record they write their first fault to. Every constructor that requests a device calls
/// it right after the request.
pub(crate) fn watch(device: &wgpu::Device) -> Faults {
    let faults = Faults::default();
    let lost = Arc::clone(&faults);
    device.set_device_lost_callback(move |reason, message| {
        let what = match reason {
            wgpu::DeviceLostReason::Destroyed => "the device was destroyed",
            wgpu::DeviceLostReason::Unknown => "the device was lost",
        };
        let message = if message.is_empty() {
            what.to_owned()
        } else {
            format!("{what}: {message}")
        };
        record(&lost, FaultKind::Lost, message);
    });
    let errors = Arc::clone(&faults);
    device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
        record(&errors, FaultKind::Error, error.to_string());
    }));
    faults
}

/// Keeps `message` as the fault if it is the first, and prints every fault: a player's journal
/// gets the first from the host, which asks `Renderer::fault` after a frame is refused.
fn record(faults: &Faults, kind: FaultKind, message: String) {
    eprintln!("vellum: GPU fault ({kind:?}): {message}");
    let mut fault = faults.lock().unwrap_or_else(PoisonError::into_inner);
    if fault.is_none() {
        *fault = Some(GpuFault { kind, message });
    }
}

impl Renderer {
    /// The first fault the GPU device reported, or `None` while it works. Once there is one the
    /// renderer draws nothing more: `present` returns `DrawFailure::DeviceLost`, `render` draws
    /// nothing, and reading back a picture returns an error.
    #[must_use]
    pub fn fault(&self) -> Option<GpuFault> {
        self.faults
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Whether the device has reported a fault, as `fault` but without copying its message.
    pub(crate) fn faulted(&self) -> bool {
        self.faults
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// The error a read-back returns once the device has reported a fault.
    pub(crate) fn refuse_read(&self) -> Result<(), String> {
        match self.fault() {
            Some(fault) => Err(format!("the GPU device failed: {}", fault.message)),
            None => Ok(()),
        }
    }

    /// Destroys the GPU device and lets wgpu report the loss, as a driver reset would. It exists
    /// for tests of what a renderer and its host do after the device is lost.
    pub fn lose_device(&self) {
        self.device.destroy();
        let _ = self.device.poll(wgpu::PollType::Poll);
    }
}

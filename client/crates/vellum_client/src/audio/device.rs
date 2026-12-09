//! Opens an output and reports when it needs to be replaced.

use rodio::{ChannelCount, SampleRate, Source};

use super::Thread;

/// Opens an output on the audio thread.
pub trait Sink: Send + 'static {
    /// Opens a fresh mixer for the current output.
    ///
    /// # Errors
    ///
    /// Returns the reason when there is no usable output.
    fn open(&mut self) -> Result<Box<dyn Mixer>, String>;
}

/// Accepts sources for one open output.
pub trait Mixer {
    /// The format the output mixes. Effects convert to this format before wrapping a stop flag.
    fn format(&self) -> (ChannelCount, SampleRate);

    /// Mixes this source with the sources already playing.
    fn add(&self, source: Box<dyn Source + Send>);

    /// Whether this output was lost or its route changed.
    fn lost(&self) -> bool;
}

pub(super) struct DefaultSink;

#[cfg(not(target_os = "android"))]
struct DeviceMixer {
    sink: rodio::MixerDeviceSink,
    lost: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

#[cfg(not(target_os = "android"))]
impl Mixer for DeviceMixer {
    fn format(&self) -> (ChannelCount, SampleRate) {
        (
            self.sink.config().channel_count(),
            self.sink.config().sample_rate(),
        )
    }

    fn add(&self, source: Box<dyn Source + Send>) {
        self.sink.mixer().add(source);
    }

    fn lost(&self) -> bool {
        self.lost.load(std::sync::atomic::Ordering::Relaxed)
    }
}

impl Sink for DefaultSink {
    #[cfg(not(target_os = "android"))]
    fn open(&mut self) -> Result<Box<dyn Mixer>, String> {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        use rodio::{CpalErrorKind, DeviceSinkBuilder};

        let lost = Arc::new(AtomicBool::new(false));
        let callback_lost = Arc::clone(&lost);
        // The builder form of open_default_sink lets us install a callback. CPAL reports a
        // reroute or disconnection here. WASAPI reports a default change as StreamInvalidated.
        let mut sink = DeviceSinkBuilder::from_default_device()
            .and_then(|builder| {
                builder
                    .with_error_callback(move |error| match error.kind() {
                        CpalErrorKind::DeviceChanged
                        | CpalErrorKind::DeviceNotAvailable
                        | CpalErrorKind::StreamInvalidated => {
                            callback_lost.store(true, Ordering::Relaxed);
                        }
                        _ => eprintln!("vellum: audio stream error: {error}"),
                    })
                    .open_sink_or_fallback()
            })
            .map_err(|error| error.to_string())?;
        // Closing the device at the app's end is no news.
        sink.log_on_drop(false);
        Ok(Box::new(DeviceMixer { sink, lost }))
    }

    /// On Android the Kotlin host is to play the sound, since CPAL links AAudio, which API
    /// levels 24 and 25 lack. Until it does, the app is silent there.
    #[cfg(target_os = "android")]
    fn open(&mut self) -> Result<Box<dyn Mixer>, String> {
        Err("Android's host does not play sound yet".to_owned())
    }
}

impl Thread {
    /// Checks the device before a cue and tries once to open it if needed. Returns whether
    /// it opened a new mixer.
    pub(super) fn open_output(&mut self) -> bool {
        if self.mixer.as_ref().is_some_and(|mixer| mixer.lost()) {
            self.mixer = None;
            self.voices.clear();
            self.copies.fill(0);
            self.fading.clear();
            self.publish(None);
        }
        if self.mixer.is_some() {
            return false;
        }
        let Some(opener) = &mut self.opener else {
            return false;
        };
        match opener.open() {
            Ok(mixer) => {
                eprintln!("vellum: audio output opened");
                self.mixer = Some(mixer);
                self.reported_unavailable = false;
                true
            }
            Err(error) => {
                if !self.reported_unavailable {
                    println!("vellum: no audio device, so the app is silent: {error}");
                    self.reported_unavailable = true;
                }
                false
            }
        }
    }

    /// Restarts the current variant from the beginning on a new device. The next variant
    /// can still use the clip prefetched for the old device.
    pub(super) fn restart_music(&mut self) {
        let playing = self.playing.take();
        let Some(music) = self.wanted else {
            return;
        };
        if let Some(playing) = playing.filter(|playing| playing.music == music) {
            self.play_track(playing.clip, music, playing.variant, None);
            self.poll();
        } else {
            self.ticket += 1;
            self.next = None;
            self.decode_wanted(music);
        }
    }
}

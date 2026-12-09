//! Where the crate journals its drops and give-ups. The app passes a [`Journal`] that writes to
//! its own journal (`vellum_session::journal`), which this crate cannot link: no client crate but
//! the app and the recorder links the engine. The default writes warnings and errors to standard
//! error.

use std::sync::Arc;

use serde_json::Value;

/// How serious a record is, as the app's journal grades it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

/// Takes a record's level, message and data. The source is always `telemetry`.
pub type Journal = Arc<dyn Fn(Level, &str, Value) + Send + Sync>;

/// Writes warnings and errors to standard error as `vellum: telemetry: <message>`.
#[must_use]
pub fn stderr() -> Journal {
    Arc::new(|level, message, _| {
        if level >= Level::Warn {
            eprintln!("vellum: telemetry: {message}");
        }
    })
}

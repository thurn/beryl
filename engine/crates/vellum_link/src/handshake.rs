//! Handshake diagnostics contain only process-local attempt numbers and static text.
//! Progress and failure lines are bounded per attempt.

use std::{
    fmt,
    io::{self, Write},
    sync::atomic::{AtomicU64, Ordering},
};

use crate::LinkError;

static NEXT_ATTEMPT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy)]
pub(crate) enum Side {
    Host,
    Guest,
}

#[derive(Clone)]
pub(crate) struct Trace {
    side: Side,
    attempt: u64,
    #[cfg(test)]
    capture: Option<std::sync::mpsc::Sender<String>>,
}

impl Trace {
    pub(crate) fn new(side: Side) -> Self {
        Self {
            side,
            attempt: NEXT_ATTEMPT.fetch_add(1, Ordering::Relaxed),
            #[cfg(test)]
            capture: None,
        }
    }

    pub(crate) fn progress(&self, step: &'static str) {
        self.report(format_args!("{step}"));
    }

    pub(crate) fn check<T>(
        &self,
        stage: &'static str,
        result: Result<T, LinkError>,
    ) -> Result<T, LinkError> {
        result.inspect_err(|error| {
            let reason = match error {
                LinkError::Closed => "link closed",
                LinkError::Refused(_) => "refused",
                LinkError::Io(_) => "I/O error",
            };
            self.failed(stage, reason);
        })
    }

    pub(crate) fn failed(&self, stage: &'static str, reason: &'static str) {
        self.report(format_args!("{stage} failed ({reason})"));
    }

    fn report(&self, detail: fmt::Arguments<'_>) {
        #[cfg(test)]
        if let Some(capture) = &self.capture {
            let _ = capture.send(format!("{self}: {detail}"));
            return;
        }
        let _ = writeln!(io::stderr().lock(), "{self}: {detail}");
    }

    #[cfg(test)]
    pub(crate) fn capture(side: Side) -> (Self, std::sync::mpsc::Receiver<String>) {
        let (capture, lines) = std::sync::mpsc::channel();
        let mut trace = Self::new(side);
        trace.capture = Some(capture);
        (trace, lines)
    }
}

impl fmt::Display for Trace {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let side = match self.side {
            Side::Host => "host",
            Side::Guest => "guest",
        };
        write!(formatter, "table handshake {side} #{}", self.attempt)
    }
}

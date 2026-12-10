//! The updater's part in replacing an outdated installed host ([`crate::host_replace`]): after
//! each poll it downloads the host files the last admitted manifest offers, when that host should
//! replace the running one, and when the app says the moment is safe
//! ([`super::Signals::install_host`]) it installs them.

use std::io;
use std::path::Path;
use std::sync::atomic::Ordering;

use super::Poller;
use crate::download::{self, Try};
use crate::host_replace::{Refusal, RunningHost};
use crate::manifest::Manifest;
use crate::paths::Layout;

/// Checks an assembled macOS bundle before it replaces the running one.
pub(crate) type Codesign = fn(&Path) -> io::Result<()>;

pub(super) struct HostWork {
    host: RunningHost,
    codesign: Codesign,
    /// The running host's installer serial, read once per run since it may hash the executable.
    serial: Option<u64>,
    /// The manifest whose host files are all verified in the store, waiting for a safe moment.
    ready: Option<Manifest>,
    /// The host was replaced in this run, so there is nothing more to do until the next launch.
    done: bool,
}

impl HostWork {
    pub(super) fn new(host: RunningHost, codesign: Codesign) -> HostWork {
        HostWork {
            host,
            codesign,
            serial: None,
            ready: None,
            done: false,
        }
    }

    /// Deletes what an install in an earlier run left beside the host.
    pub(super) fn remove_leftovers(&self, poller: &Poller) {
        self.host.remove_leftovers(&poller.config.layout);
    }

    /// After a poll: downloads the files of the host the last admitted manifest offers, when it
    /// should replace the running one, and says the host is ready once all are in the store. A
    /// download that fails leaves it for the next poll.
    pub(super) fn prepare(&mut self, poller: &Poller) {
        self.ready = None;
        poller.shared.host_ready.store(false, Ordering::Relaxed);
        if self.done {
            return;
        }
        let Some(manifest) = &poller.host_offer else {
            return;
        };
        let Some(release) = &manifest.host else {
            return;
        };
        let layout = &poller.config.layout;
        let serial = *self.serial.get_or_insert_with(|| self.host.serial(layout));
        let planned = match self
            .host
            .check(release, poller.config.interface_major, serial)
            .and_then(|()| self.host.plan(&manifest.files))
        {
            Ok(planned) => planned,
            Err(Refusal::NotNewer) => return,
            Err(refusal) => {
                eprintln!("updater: not replacing the host: {refusal:?}");
                return;
            }
        };
        for planned in &planned {
            let file = planned.file;
            let stored_rel = Layout::stored_rel(&file.sha256);
            match download::verify_confined(layout, &stored_rel, file.size, &file.sha256) {
                Ok(true) => continue,
                Ok(false) => {
                    let _ = layout.remove_file_confined(&stored_rel);
                }
                Err(error) => {
                    eprintln!("updater: host file {}: {error}", file.path);
                    return;
                }
            }
            match download::try_once(poller, file, true) {
                Ok(Try::Done) => {}
                Ok(Try::Stopped) => return,
                Ok(Try::Mismatch(why) | Try::Failed(why)) | Err(why) => {
                    eprintln!("updater: host file {}: {why}", file.path);
                    return;
                }
            }
        }
        self.ready = Some(manifest.clone());
        poller.shared.host_ready.store(true, Ordering::Relaxed);
    }

    /// Installs the ready host. A failure leaves the running host in place, counts one failure
    /// for the app to report, and leaves the files for the next poll to offer again.
    pub(super) fn install(&mut self, poller: &Poller) {
        let Some(manifest) = self.ready.take() else {
            return;
        };
        poller.shared.host_ready.store(false, Ordering::Relaxed);
        let layout = &poller.config.layout;
        let result = match (&manifest.host, self.host.plan(&manifest.files)) {
            (Some(release), Ok(planned)) => self
                .host
                .install(layout, release, &planned, &self.codesign)
                .map(|()| planned),
            (_, Err(refusal)) => Err(io::Error::other(format!("{refusal:?}"))),
            (None, Ok(_)) => Err(io::Error::other("the manifest offers no host")),
        };
        match result {
            Ok(planned) => {
                self.done = true;
                for planned in planned {
                    let _ = layout.remove_file_confined(&Layout::stored_rel(&planned.file.sha256));
                }
            }
            Err(error) => {
                eprintln!("updater: replacing the host failed: {error}");
                poller.shared.host_failures.fetch_add(1, Ordering::Release);
            }
        }
    }
}

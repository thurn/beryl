//! Trims the card image caches on a utility thread, away from the frame loop.

use std::sync::mpsc::{self, SyncSender};

use app_client::Input;
use vellum_assets::cache_cap::{CAP_BYTES, KEEP_RATIO, trim};
use vellum_protocol::{SessionId, Status};

use crate::Scans;
use crate::threads::{Handle, spawn_named, utility_thread};

pub(crate) struct CacheMaintenance {
    request: Option<SyncSender<()>>,
    thread: Option<Handle<()>>,
    ended: Option<SessionId>,
}

impl CacheMaintenance {
    pub(crate) fn start(scans: Scans) -> Self {
        let (request, pending) = mpsc::sync_channel(1);
        let thread = spawn_named("vellum-cache-maintenance", move || {
            utility_thread();
            loop {
                for dir in [&scans.art, &scans.faces] {
                    let _ = trim(dir, CAP_BYTES, KEEP_RATIO);
                }
                if pending.recv().is_err() {
                    break;
                }
            }
        });
        Self {
            request: Some(request),
            thread: Some(thread),
            ended: None,
        }
    }

    pub(crate) fn observe(&mut self, input: &Input) {
        if let Input::Update(update) = input {
            if matches!(update.view.status, Status::Over { .. }) {
                if self.ended != Some(update.session) {
                    self.ended = Some(update.session);
                    // One queued trim covers any further requests made before it starts.
                    if let Some(request) = &self.request {
                        let _ = request.try_send(());
                    }
                }
            } else if self.ended == Some(update.session) {
                self.ended = None;
            }
        }
    }
}

impl Drop for CacheMaintenance {
    fn drop(&mut self) {
        // Closing the channel lets the worker finish its current and queued trims before join.
        drop(self.request.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

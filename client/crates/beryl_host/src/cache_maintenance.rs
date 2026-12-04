//! Trims the card image caches on a utility thread, away from the frame loop.

use std::sync::mpsc::{self, SyncSender};

use app_client::Input;
use beryl_assets::cache_cap::{CAP_BYTES, KEEP_RATIO, trim};
use beryl_protocol::{SessionId, Status};

use crate::Scans;
use crate::threads::{spawn_named, utility_thread};

pub(crate) struct CacheMaintenance {
    request: SyncSender<()>,
    ended: Option<SessionId>,
}

impl CacheMaintenance {
    pub(crate) fn start(scans: Scans) -> Self {
        let (request, pending) = mpsc::sync_channel(1);
        spawn_named("beryl-cache-maintenance", move || {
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
            request,
            ended: None,
        }
    }

    pub(crate) fn observe(&mut self, input: &Input) {
        if let Input::Update(update) = input {
            if matches!(update.view.status, Status::Over { .. }) {
                if self.ended != Some(update.session) {
                    self.ended = Some(update.session);
                    // One queued trim covers any further requests made before it starts.
                    let _ = self.request.try_send(());
                }
            } else if self.ended == Some(update.session) {
                self.ended = None;
            }
        }
    }
}

//! A manual table refused for a version mismatch (`Input::VersionMismatch`): the swap watch asks
//! the updater to check now, tells the client it is updating and requests the swap to the newer
//! version once no table is connected, or tells it that nothing newer exists so that the version
//! message stays. The new library's handoff names the table to open again.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use app_client::command::{Request, SessionCommand};
use app_client::{Client, Input, Screen, UpdateCheck};
use serde_json::json;
use vellum_client::app::swap::{MISMATCH_CHECK_NS, SwapWatch, UpdateSource};
use vellum_protocol::ipc::LobbyUpdate;
use vellum_protocol::testing::lobby;

use super::swap::{SEC, client_on_start, connected_table_update, give};

const VERSION_MISMATCH: &str = "Both players need the same version of Vellum.";
const INVITE: &str = "vellum-local:127.0.0.1:4000:secret";

/// A fake updater: a check asked for with `check_now` finishes at once, and finds the version
/// in `newer` (downloading it until the test calls `finish_download`) or nothing.
#[derive(Clone, Default)]
struct FakeUpdater {
    newer: Option<String>,
    ready: Arc<Mutex<Option<String>>>,
    fetching: Arc<AtomicBool>,
    polls: Arc<AtomicU64>,
    checks: Arc<AtomicU64>,
}

impl FakeUpdater {
    fn behind(commit: &str) -> Self {
        Self {
            newer: Some(commit.to_owned()),
            ..Self::default()
        }
    }

    fn finish_download(&self) {
        self.ready.lock().unwrap().clone_from(&self.newer);
        self.fetching.store(false, Ordering::Relaxed);
        self.polls.fetch_add(1, Ordering::Relaxed);
    }
}

impl UpdateSource for FakeUpdater {
    fn ready(&self) -> Option<String> {
        self.ready.lock().unwrap().clone()
    }

    fn check_now(&self) {
        self.checks.fetch_add(1, Ordering::Relaxed);
        if self.newer.is_some() {
            self.fetching.store(true, Ordering::Relaxed);
        } else {
            self.polls.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn polls(&self) -> u64 {
        self.polls.load(Ordering::Relaxed)
    }

    fn fetching(&self) -> bool {
        self.fetching.load(Ordering::Relaxed)
    }
}

/// One frame: the watch looks at the client, and what it tells the client is given to it, as
/// the app's feed does. Returns the swap requested on this frame and what the client was told.
fn step(
    client: &mut Client,
    watch: &mut SwapWatch,
    clock: u64,
) -> (Option<Request>, Vec<UpdateCheck>) {
    client.frame(clock);
    watch.after(client, clock);
    let mut told = Vec::new();
    for input in watch.take_inputs() {
        if let Input::UpdateCheck(check) = &input {
            told.push(*check);
        }
        give(client, watch, input);
    }
    (watch.take_request(), told)
}

/// A hosted table's lobby with no guest, showing its invite.
fn hosted_lobby() -> LobbyUpdate {
    let mut update = lobby(true);
    update.view.as_mut().unwrap().invite = Some(INVITE.to_owned());
    update
}

fn mismatch() -> Input {
    Input::VersionMismatch(VERSION_MISMATCH.to_owned())
}

#[test]
fn a_host_behind_its_channel_says_it_is_updating_and_swaps_when_ready() {
    let fake = FakeUpdater::behind("new-sha");
    let mut watch = SwapWatch::new(Box::new(fake.clone()), "old-sha", None);
    let mut client = client_on_start();
    // The host reopens its saved table, whose lobby shows the invite.
    client.apply_handoff(&json!({"table": {"host": {"invite": INVITE}}}));
    give(
        &mut client,
        &mut watch,
        Input::Lobby(Box::new(hosted_lobby())),
    );
    client.frame(0);
    assert_eq!(client.screen(), Screen::Lobby);

    give(&mut client, &mut watch, mismatch());
    assert_eq!(fake.checks.load(Ordering::Relaxed), 1);
    assert_eq!(
        step(&mut client, &mut watch, SEC),
        (None, vec![UpdateCheck::Updating])
    );
    // A download longer than the check's time limit still ends in the swap.
    assert_eq!(
        step(&mut client, &mut watch, 2 * MISMATCH_CHECK_NS),
        (None, vec![])
    );

    fake.finish_download();
    assert_eq!(
        step(&mut client, &mut watch, 2 * MISMATCH_CHECK_NS + SEC),
        (Some(Request::SwapLibrary("new-sha".to_owned())), vec![])
    );
    assert_eq!(
        client.handoff()["table"],
        json!({"host": {"invite": INVITE}})
    );
}

#[test]
fn a_guest_whose_updater_finds_nothing_newer_keeps_the_version_message() {
    let fake = FakeUpdater::default();
    let mut watch = SwapWatch::new(Box::new(fake.clone()), "old-sha", None);
    let mut client = client_on_start();
    give(&mut client, &mut watch, mismatch());
    assert_eq!(fake.checks.load(Ordering::Relaxed), 1);
    assert_eq!(
        step(&mut client, &mut watch, SEC),
        (None, vec![UpdateCheck::Current])
    );
    assert_eq!(step(&mut client, &mut watch, 60 * SEC), (None, vec![]));
    assert!(client.handoff().get("table").is_none());
}

#[test]
fn an_update_host_that_never_answers_leaves_the_version_message_after_a_minute() {
    struct Silent;
    impl UpdateSource for Silent {
        fn ready(&self) -> Option<String> {
            None
        }
    }
    let mut watch = SwapWatch::new(Box::new(Silent), "old-sha", None);
    let mut client = client_on_start();
    give(&mut client, &mut watch, mismatch());
    assert_eq!(step(&mut client, &mut watch, SEC), (None, vec![]));
    assert_eq!(
        step(&mut client, &mut watch, SEC + MISMATCH_CHECK_NS),
        (None, vec![UpdateCheck::Current])
    );
}

#[test]
fn a_ready_version_is_never_swapped_to_while_a_table_is_connected() {
    let fake = FakeUpdater::behind("new-sha");
    let mut watch = SwapWatch::new(Box::new(fake.clone()), "old-sha", None);
    let mut client = client_on_start();
    give(&mut client, &mut watch, connected_table_update());
    give(&mut client, &mut watch, mismatch());
    fake.finish_download();
    assert_eq!(
        step(&mut client, &mut watch, SEC),
        (None, vec![UpdateCheck::Updating])
    );
    assert!(client.table_connected());
    for second in 2..90 {
        assert_eq!(step(&mut client, &mut watch, second * SEC), (None, vec![]));
    }
}

#[test]
fn the_next_library_joins_the_table_again_from_the_handoff() {
    let mut client = client_on_start();
    client.apply_handoff(&json!({
        "screen": "start",
        "table": {"join": {"invite": INVITE, "name": "Mara"}},
    }));
    let commands: Vec<_> = std::iter::from_fn(|| client.next_command()).collect();
    assert!(
        commands.contains(&SessionCommand::TableJoin {
            invite: INVITE.to_owned(),
            name: "Mara".to_owned(),
        }),
        "{commands:?}"
    );

    let mut client = client_on_start();
    client.apply_handoff(&json!({"table": {"host": {"invite": INVITE}}}));
    let commands: Vec<_> = std::iter::from_fn(|| client.next_command()).collect();
    assert!(
        commands.contains(&SessionCommand::TableResume(INVITE.to_owned())),
        "{commands:?}"
    );
}

#[test]
fn a_guest_that_joined_hands_its_invite_to_the_next_library() {
    let fake = FakeUpdater::behind("new-sha");
    let mut watch = SwapWatch::new(Box::new(fake.clone()), "old-sha", None);
    let mut client = client_on_start();
    client.apply_handoff(&json!({"table": {"join": {"invite": INVITE, "name": "Mara"}}}));
    while client.next_command().is_some() {}
    give(&mut client, &mut watch, mismatch());
    fake.finish_download();
    let (request, _) = step(&mut client, &mut watch, SEC);
    assert_eq!(request, Some(Request::SwapLibrary("new-sha".to_owned())));
    assert_eq!(
        client.handoff()["table"],
        json!({"join": {"invite": INVITE, "name": "Mara"}})
    );
}

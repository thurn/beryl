//! A failed write of the player's data shows the notice that saving failed once per run, however
//! many writes fail. The hook that sends it is process-wide, so a test that sets it, directly or
//! by starting a live app, holds [`hook_lock`] while it runs.

use std::sync::mpsc::{Receiver, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};

use app_client::{Failure, Input};
use vellum_client::app::journal::report_write_failures;
use vellum_host::Inbox;
use vellum_session::journal;

static HOOK: Mutex<()> = Mutex::new(());

/// Keeps other tests from setting the write failure hook until it is dropped.
pub(super) fn hook_lock() -> MutexGuard<'static, ()> {
    HOOK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sets the hook a running app sets, sending to the returned receiver, so that a test's bare
/// `session::Live` reports its failed writes as the app would. Hold the guard for the test.
pub(super) fn reporting_write_failures() -> (MutexGuard<'static, ()>, Receiver<Input>) {
    let guard = hook_lock();
    let (sender, inputs) = channel();
    report_write_failures(Inbox::new(sender, || true));
    (guard, inputs)
}

#[test]
fn several_failed_writes_show_one_save_failed_notice() {
    let (_guard, inputs) = reporting_write_failures();
    let error = std::io::Error::other("no space left on device");
    journal::write_failed("replay", &error);
    journal::write_failed("ledger", &error);
    let notices: Vec<Input> = inputs.try_iter().collect();
    assert_eq!(notices, [Input::Failure(Failure::SaveFailed)]);
}

#[cfg(unix)]
pub(super) struct ReadOnlyData {
    data: std::path::PathBuf,
    replays: std::path::PathBuf,
}

#[cfg(unix)]
impl ReadOnlyData {
    pub(super) fn new(
        data: &std::path::Path,
        start: &vellum_protocol::StartRequest,
    ) -> (Self, app_client::command::SessionCommand) {
        use std::os::unix::fs::PermissionsExt;

        let replays = data.join("replays");
        std::fs::create_dir_all(&replays).unwrap();
        std::fs::set_permissions(&replays, std::fs::Permissions::from_mode(0o555)).unwrap();
        std::fs::set_permissions(data, std::fs::Permissions::from_mode(0o555)).unwrap();
        let guard = Self {
            data: data.to_path_buf(),
            replays,
        };
        (
            guard,
            app_client::command::SessionCommand::Start(start.clone()),
        )
    }

    pub(super) fn make_writable(&self) {
        use std::os::unix::fs::PermissionsExt;

        std::fs::set_permissions(&self.data, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&self.replays, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[cfg(unix)]
impl Drop for ReadOnlyData {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;

        let _ = std::fs::set_permissions(&self.data, std::fs::Permissions::from_mode(0o755));
        let _ = std::fs::set_permissions(&self.replays, std::fs::Permissions::from_mode(0o755));
    }
}

#[cfg(windows)]
pub(super) struct ReadOnlyData {
    partial: std::path::PathBuf,
}

#[cfg(windows)]
impl ReadOnlyData {
    pub(super) fn new(
        data: &std::path::Path,
        start: &vellum_protocol::StartRequest,
    ) -> (Self, app_client::command::SessionCommand) {
        let replays = data.join("replays");
        std::fs::create_dir_all(&replays).unwrap();
        let (tx, rx) = channel();
        let sessions =
            vellum_session::Sessions::new(&vellum_cards::CARDS, Some(replays.clone()), move |u| {
                let _ = tx.send(u);
            });
        sessions.start(start).unwrap();
        while let Ok(update) = rx.recv() {
            if matches!(update.view.status, vellum_session::Status::Deciding { .. }) {
                break;
            }
        }
        drop(sessions);
        let saved = std::fs::read_dir(&replays)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "json"))
            .expect("initial replay written before locking");
        std::fs::rename(saved, replays.join("1000-1.json")).unwrap();

        let partial = replays.join("1000-1.partial");
        std::fs::write(&partial, b"").unwrap();
        let mut perms = std::fs::metadata(&partial).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&partial, perms).unwrap();
        (
            Self { partial },
            app_client::command::SessionCommand::Resume,
        )
    }

    pub(super) fn make_writable(&self) {
        if let Ok(meta) = std::fs::metadata(&self.partial) {
            let mut perms = meta.permissions();
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(&self.partial, perms);
        }
    }
}

#[cfg(windows)]
impl Drop for ReadOnlyData {
    fn drop(&mut self) {
        self.make_writable();
    }
}

fn journal_since(anchor: Option<&journal::Record>) -> Vec<journal::Record> {
    let all = journal::recent(journal::CAPACITY);
    let Some(anchor) = anchor else {
        return all;
    };
    match all.iter().rposition(|record| record == anchor) {
        Some(pos) => all[pos + 1..].to_vec(),
        None => all,
    }
}

/// Plays one scripted human decision from `view` and returns the chosen request.
fn scripted_choice(
    view: &vellum_session::PlayerView,
) -> Option<vellum_protocol::ipc::ChooseRequest> {
    let vellum_session::Status::Deciding { decision } = &view.status else {
        return None;
    };
    let count = decision.candidates.len() as u32;
    let index = ((decision.id.seq * 7 + 3) % count) as u16;
    Some(vellum_protocol::ipc::ChooseRequest {
        decision: decision.id,
        index: vellum_session::CandidateIndex(index),
        continuation: None,
    })
}

fn live_dirs(data: &std::path::Path) -> vellum_shell::Dirs {
    vellum_shell::Dirs {
        data: data.to_path_buf(),
        logs: data.join("logs"),
        bugs: data.join("bugs"),
    }
}

fn test_start_request() -> vellum_protocol::StartRequest {
    vellum_protocol::StartRequest {
        format: None,
        opponents: None,
        agent: "random".to_owned(),
        seed: Some(11),
        fair: false,
        deck: vellum_protocol::RANDOM_DECK.to_owned(),
        opponent_deck: None,
        work: None,
    }
}

#[cfg(any(unix, windows))]
fn play_read_only_to_end(data: &std::path::Path, start: &vellum_protocol::StartRequest) {
    use app_client::command::SessionCommand;
    use vellum_client::session;
    use vellum_host::{Class, Inbox};
    use vellum_session::Status;
    use vellum_session::journal::Level;

    let (guard, failures) = reporting_write_failures();
    let anchor = journal::recent(1).pop();
    let (lock, first_command) = ReadOnlyData::new(data, start);

    let (sender, inbox) = channel();
    let dirs = live_dirs(data);
    let commands = session::spawn(
        Class::Utility,
        {
            let inbox = Inbox::new(sender.clone(), || true);
            move || session::Live::new(Some(dirs.clone()), inbox.clone())
        },
        Inbox::new(sender, || true),
    );
    commands.send(first_command);

    let mut stopped = false;
    let over = loop {
        match inbox.recv().expect("session thread stays alive") {
            Input::GameStopped(_) => stopped = true,
            Input::Update(update) => {
                if let Status::Over { .. } = update.view.status {
                    break true;
                }
                if let Some(choice) = scripted_choice(&update.view) {
                    commands.send(SessionCommand::Choose(choice));
                }
            }
            _ => {}
        }
    };
    commands.close();
    drop(lock);

    assert!(over, "game did not reach game over");
    assert!(!stopped, "game panicked on read-only data folder");
    let notices: Vec<Input> = failures.try_iter().collect();
    assert_eq!(notices, [Input::Failure(Failure::SaveFailed)]);

    let records = journal_since(anchor.as_ref());
    assert!(
        !records.iter().any(|r| r.source == "panic"),
        "unexpected panic in journal"
    );
    let write_errors: Vec<_> = records
        .iter()
        .filter(|r| r.level == Level::Error && r.source == "write")
        .collect();
    assert!(
        !write_errors.is_empty(),
        "expected write errors in journal for failed saves"
    );
    assert!(
        write_errors
            .iter()
            .any(|r| r.data.get("kind").and_then(|v| v.as_str()) == Some("replay")),
        "expected a replay write error in journal: {write_errors:?}"
    );

    drop(failures);
    drop(guard);
}

#[cfg(any(unix, windows))]
fn play_read_only_then_make_writable(
    retry_data: &std::path::Path,
    start: &vellum_protocol::StartRequest,
) {
    use app_client::command::SessionCommand;
    use std::time::Duration;
    use vellum_client::session;
    use vellum_host::{Class, Inbox};
    use vellum_session::Status;

    let (_guard, failures) = reporting_write_failures();
    let (lock, first_command) = ReadOnlyData::new(retry_data, start);

    let (sender, inbox) = channel();
    let dirs = live_dirs(retry_data);
    let commands = session::spawn(
        Class::Utility,
        {
            let inbox = Inbox::new(sender.clone(), || true);
            move || session::Live::new(Some(dirs.clone()), inbox.clone())
        },
        Inbox::new(sender, || true),
    );
    commands.send(first_command);

    let mut made_writable = false;
    let mut saw_notice = false;
    let mut stopped = false;
    loop {
        match inbox.recv().expect("session thread stays alive") {
            Input::GameStopped(_) => stopped = true,
            Input::Update(update) => {
                if let Status::Over { .. } = update.view.status {
                    break;
                }
                if let Some(choice) = scripted_choice(&update.view) {
                    if !made_writable
                        && failures
                            .recv_timeout(Duration::from_secs(10))
                            .is_ok_and(|input| input == Input::Failure(Failure::SaveFailed))
                    {
                        saw_notice = true;
                        lock.make_writable();
                        made_writable = true;
                    }
                    commands.send(SessionCommand::Choose(choice));
                }
            }
            _ => {}
        }
    }
    commands.close();
    drop(lock);

    assert!(
        saw_notice,
        "expected SaveFailed before making folder writable"
    );
    assert!(made_writable, "folder was never made writable");
    assert!(!stopped, "game panicked during retry");
    assert_eq!(failures.try_iter().count(), 0, "expected only one notice");

    let replay = std::fs::read_dir(retry_data.join("replays"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "json"))
        .expect("replay file written after folder became writable");
    vellum_session::ReplayFile::load(&replay, &vellum_cards::CARDS)
        .expect("written replay loads cleanly");
}

#[test]
fn read_only_data_folder_plays_with_one_save_failed_notice_and_retries_when_writable() {
    #[cfg(not(any(unix, windows)))]
    {
        // Neither Unix directory permissions nor Windows read-only `.partial` files can be built here.
        return;
    }

    #[cfg(any(unix, windows))]
    {
        let start = test_start_request();
        let scratch = tempfile::tempdir().unwrap();
        play_read_only_to_end(&scratch.path().join("full-game"), &start);
        play_read_only_then_make_writable(&scratch.path().join("retry-game"), &start);
    }
}

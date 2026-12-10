//! The frame thread never waits for the session: while the session thread is inside a call
//! that does not return until the test lets it, the frame loop draws a frame on every tick and
//! the commands sent meanwhile queue up. Each reply then reaches the host's inbox, in order.
//! And what `--agent` reports of the opponent's searches, and that the live session starts a
//! solo manual table and sends its view back, or opens one in its lobby and starts it from there,
//! and saves a pasted decklist in its deck library and lists it.

use kit_ui::input::Input as DeviceInput;
use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use app_client::Input;
use app_client::command::{Reply, SessionCommand};
use app_client::{Client, Config};
use kit_frame::frame::Frame;
use kit_ui::input::Lifecycle;
use vellum_client::session::{self, Session};
use vellum_host::{Class, Draw, FrameLoop, Inbox, Shown, Ticks};
use vellum_protocol::StartRequest;
use vellum_protocol::ipc::decks::DeckImportRequest;
use vellum_protocol::ipc::{LobbyChange, LobbyUpdate};
use vellum_session::{SessionError, SessionId};

mod calibration;

/// A stand-in for `Sessions` whose every call takes as long as the test holds it: it returns
/// only when the test sends it a release.
struct Held {
    releases: Receiver<()>,
}

impl Session for Held {
    /// Answers each concession with an error that names its session, so that the test can
    /// tell the replies apart, and a start (which judges a fair deal for seconds) with success.
    fn run(&mut self, command: SessionCommand) -> Reply {
        self.releases.recv().expect("the test releases every call");
        match command {
            SessionCommand::Concede(session) => {
                Reply::Done(Err(SessionError::StaleSession { session }))
            }
            SessionCommand::Start(_) => Reply::Started(Ok(())),
            _ => panic!("the test sends only concessions and starts"),
        }
    }
}

#[test]
fn closing_with_zero_wait_returns_while_a_session_command_is_blocked() {
    struct Blocked {
        entered: std::sync::mpsc::Sender<()>,
        release: Receiver<()>,
    }
    impl Session for Blocked {
        fn run(&mut self, _: SessionCommand) -> Reply {
            self.entered.send(()).unwrap();
            let _ = self.release.recv();
            Reply::Done(Ok(()))
        }
    }

    let (entered, running) = channel();
    let (release, blocked) = channel();
    let (sender, _inbox) = channel();
    let mut blocked = Some(blocked);
    let commands = session::spawn(
        Class::Utility,
        move || Blocked {
            entered: entered.clone(),
            release: blocked.take().unwrap(),
        },
        Inbox::new(sender, || true),
    );
    commands.send(SessionCommand::Concede(SessionId(1)));
    running.recv().unwrap();
    commands.close_within(Duration::ZERO);
    release.send(()).unwrap();
}

#[test]
fn closing_joins_a_finished_session_without_waiting_for_the_deadline() {
    struct Ending(std::sync::mpsc::Sender<()>);
    impl Session for Ending {
        fn run(&mut self, _: SessionCommand) -> Reply {
            Reply::Done(Ok(()))
        }
        fn end(&mut self) {
            self.0.send(()).unwrap();
        }
    }
    let (ended, end_signal) = channel();
    let (sender, _inbox) = channel();
    let commands = session::spawn(
        Class::Utility,
        move || Ending(ended.clone()),
        Inbox::new(sender, || true),
    );
    let (closed, close_signal) = channel();
    let thread = std::thread::spawn(move || {
        commands.close_within(Duration::from_secs(60));
        closed.send(()).unwrap();
    });
    close_signal
        .recv_timeout(Duration::from_secs(10))
        .expect("closing returns when the session ends");
    end_signal
        .try_recv()
        .expect("the session ended before close returned");
    thread.join().unwrap();
}

struct NoTicks;

impl Ticks for NoTicks {
    fn set_running(&mut self, _running: bool) {}
}

struct Counter(u32);

impl Draw for Counter {
    fn draw(&mut self, _frame: &Frame) -> Option<Shown> {
        self.0 += 1;
        Some(Shown::default())
    }
}

#[test]
fn the_frame_loop_draws_every_tick_while_the_session_is_busy() {
    let (releases, held) = channel();
    let (sender, inbox) = channel();
    let mut held = Some(held);
    let commands = session::spawn(
        Class::Utility,
        move || Held {
            releases: held.take().expect("built once"),
        },
        Inbox::new(sender, || true),
    );
    let client = Client::new(
        crate::test_data::data(),
        Config {
            elements: 64,
            draws: 64,
            name_bytes: 1024,
        },
    );
    let mut frames = FrameLoop::new(client, NoTicks);
    let mut counter = Counter(0);
    let mut sent = 0;
    for tick in 0..30_u32 {
        if tick % 5 == 0 {
            commands.send(SessionCommand::Concede(SessionId(sent)));
            sent += 1;
        }
        // Any input makes the client want the next frame.
        frames.handle(Input::Device(DeviceInput::Lifecycle(Lifecycle::Resumed)));
        let drawn = frames.tick(u64::from(tick + 1) * 8_333_333, &mut counter);
        assert!(drawn.is_some(), "tick {tick} drew no frame");
    }
    assert_eq!(counter.0, 30);
    assert!(inbox.try_recv().is_err(), "a held call answered");
    for _ in 0..sent {
        releases.send(()).expect("the session thread runs");
    }
    for id in 0..sent {
        let reply = inbox.recv().expect("a reply for every command");
        let Input::Reply(Reply::Done(Err(SessionError::StaleSession { session }))) = reply else {
            panic!("not the stand-in's reply: {reply:?}");
        };
        assert_eq!(session, SessionId(id), "the replies came out of order");
    }
    commands.close();
}

#[test]
fn a_fair_start_judged_on_the_session_thread_leaves_the_frame_loop_drawing() {
    let (releases, held) = channel();
    let (sender, inbox) = channel();
    let mut held = Some(held);
    let commands = session::spawn(
        Class::Utility,
        move || Held {
            releases: held.take().expect("built once"),
        },
        Inbox::new(sender, || true),
    );
    let client = Client::new(
        crate::test_data::data(),
        Config {
            elements: 64,
            draws: 64,
            name_bytes: 1024,
        },
    );
    let mut frames = FrameLoop::new(client, NoTicks);
    let mut counter = Counter(0);
    commands.send(SessionCommand::Start(StartRequest {
        format: None,
        opponents: None,
        agent: "random".to_owned(),
        seed: None,
        fair: true,
        deck: vellum_protocol::RANDOM_DECK.to_owned(),
        opponent_deck: None,
        work: None,
    }));
    for tick in 0..30_u32 {
        frames.handle(Input::Device(DeviceInput::Lifecycle(Lifecycle::Resumed)));
        let drawn = frames.tick(u64::from(tick + 1) * 8_333_333, &mut counter);
        assert!(
            drawn.is_some(),
            "tick {tick} drew no frame while the deal was judged"
        );
    }
    assert_eq!(counter.0, 30);
    assert!(inbox.try_recv().is_err(), "the held start answered");
    releases.send(()).expect("the session thread runs");
    let reply = inbox.recv().expect("a reply to the start");
    assert!(
        matches!(reply, Input::Reply(Reply::Started(Ok(())))),
        "{reply:?}"
    );
    commands.close();
}

#[test]
fn the_search_report_rates_rollouts_and_engine_steps_over_the_time_searched() {
    let searches = [
        session::Searched {
            ms: 1_500,
            rollouts: 3_000,
            work: 1_000_000,
        },
        session::Searched {
            ms: 500,
            rollouts: 1_000,
            work: 3_000_000,
        },
    ];
    assert_eq!(
        session::search_report(&searches).as_deref(),
        Some(
            "vellum: search: 2 decisions searched in 2.0 s, 4000 rollouts and 4000000 engine \
             steps: 2000 rollouts/s, 2000000 engine steps/s"
        )
    );
    assert_eq!(session::search_report(&[]), None);
}

#[test]
fn the_live_session_starts_a_solo_table_and_sends_its_view() {
    let (sender, inbox) = channel();
    let commands = session::spawn(
        Class::Utility,
        {
            let inbox = Inbox::new(sender.clone(), || true);
            move || session::Live::new(None, inbox.clone())
        },
        Inbox::new(sender, || true),
    );
    let request = game_manual::manual::solo_request();
    assert!(
        request
            .deck
            .main
            .iter()
            .any(|(name, _)| name == "Force of Will"),
        "the solo table starts with the Legacy Jeskai Control deck"
    );
    let deck = request.deck.clone();
    commands.send(SessionCommand::TableSolo(request));
    // A manual table's cards were drawn as card backs when the client had no records for them,
    // so the records of every card the first view names must come before it.
    let mut given = BTreeSet::new();
    let (mut started, mut viewed) = (false, false);
    while !(started && viewed) {
        match inbox.recv().expect("the session thread answers") {
            Input::Reply(Reply::TableSolo(result)) => {
                result.expect("the solo table starts");
                started = true;
            }
            Input::Cards(records) => given = records.cards.into_keys().collect(),
            Input::Update(update) if update.view.table.is_some() && !viewed => {
                let named: Vec<_> = (update.view.objects.iter())
                    .filter_map(|object| object.name.clone())
                    .collect();
                assert!(!named.is_empty(), "the opening hand is named to its owner");
                for name in named {
                    assert!(given.contains(&*name), "no card record for {name}");
                }
                viewed = true;
            }
            _ => {}
        }
    }
    // The whole deck's, not only the opening hand's, so that a draw does not make the client
    // prepare every face again.
    for (name, _) in &deck.main {
        assert!(
            given.contains(name),
            "no card record for {name}, in the deck"
        );
    }
    commands.close();
}

/// Sends `change` to the session thread and returns the lobby the table sends back, after the
/// reply that says the table took the change.
fn lobby_after(
    commands: &session::Commands,
    inbox: &Receiver<Input>,
    change: LobbyChange,
) -> LobbyUpdate {
    commands.send(SessionCommand::TableLobby(change));
    let (mut lobby, mut replied) = (None, false);
    while lobby.is_none() || !replied {
        match inbox.recv().expect("the session thread answers") {
            Input::Lobby(update) => lobby = Some(*update),
            Input::Reply(Reply::TableLobby(result)) => {
                result.expect("the table takes the change");
                replied = true;
            }
            _ => {}
        }
    }
    lobby.expect("the table sent its lobby")
}

#[test]
fn the_live_session_opens_a_solo_lobby_loads_a_deck_and_starts_the_table() {
    let (sender, inbox) = channel();
    let commands = session::spawn(
        Class::Utility,
        {
            let inbox = Inbox::new(sender.clone(), || true);
            move || session::Live::new(None, inbox.clone())
        },
        Inbox::new(sender, || true),
    );
    let opened = lobby_after(&commands, &inbox, LobbyChange::Solo);
    let view = opened.view.expect("a new table is in its lobby");
    assert!(!view.can_start, "a table with no deck cannot start");

    let deck = game_manual::manual::solo_request().deck;
    let loaded = lobby_after(
        &commands,
        &inbox,
        LobbyChange::LoadDeck {
            main: deck.main,
            side: deck.side,
        },
    );
    let view = loaded
        .view
        .expect("a table with a deck is still in its lobby");
    assert!(view.seats[0].loaded && view.can_start);

    let started = lobby_after(&commands, &inbox, LobbyChange::Start);
    assert_eq!(started.view, None, "a started table has left its lobby");
    commands.close();
}

#[test]
fn the_live_session_saves_a_pasted_decklist_and_lists_it() {
    let data = std::env::temp_dir().join(format!("vellum-client-decks-{}", std::process::id()));
    let dirs = vellum_shell::Dirs {
        data: data.clone(),
        logs: data.join("logs"),
        bugs: data.join("bugs"),
    };
    let (sender, inbox) = channel();
    let commands = session::spawn(
        Class::Utility,
        {
            let inbox = Inbox::new(sender.clone(), || true);
            move || session::Live::new(Some(dirs.clone()), inbox.clone())
        },
        Inbox::new(sender, || true),
    );
    // The session sends the saved tables unasked when it begins, before any command's reply.
    let reply = |inbox: &Receiver<Input>| loop {
        match inbox.recv().expect("the session thread answers") {
            Input::Reply(Reply::TableSaved(_)) => {}
            Input::Reply(reply) => break reply,
            _ => {}
        }
    };
    commands.send(SessionCommand::DeckImport(DeckImportRequest {
        name: "Islands".to_owned(),
        text: Some("36 Island\n4 Counterspell\n\n8 Negate".to_owned()),
        cod: None,
    }));
    let Reply::DeckImport(Ok(deck)) = reply(&inbox) else {
        panic!("the decklist was not saved");
    };
    assert_eq!(deck.name, "Islands");
    assert_eq!(deck.side, vec![("Negate".to_owned(), 8)]);

    commands.send(SessionCommand::DeckList);
    let Reply::DeckList(Ok(saved)) = reply(&inbox) else {
        panic!("the saved decks were not listed");
    };
    let names: Vec<&str> = saved.iter().map(|saved| saved.deck.name.as_str()).collect();
    assert_eq!(names, ["Islands"]);
    assert_eq!((saved[0].main_count, saved[0].side_count), (40, 8));
    commands.close();
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn bug_report_at_a_manual_table_after_an_agent_game_records_that_table() {
    let data = std::env::temp_dir().join(format!(
        "vellum-client-manual-bug-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&data);
    let bugs_dir = data.join("bugs");
    let dirs = vellum_shell::Dirs {
        data: data.clone(),
        logs: data.join("logs"),
        bugs: bugs_dir.clone(),
    };
    let (sender, inbox) = channel();
    let commands = session::spawn(
        Class::Utility,
        {
            let inbox = Inbox::new(sender.clone(), || true);
            move || {
                session::Live::new(Some(dirs.clone()), inbox.clone())
                    .played_by("random", "random", vellum_protocol::DECKS[0].key, 42)
                    .expect("agent game starts")
            }
        },
        Inbox::new(sender, || true),
    );

    // Wait for the earlier agent game to emit a view so `sessions.current()` and
    // `sessions.current_replay()` are both populated.
    loop {
        match inbox.recv().expect("agent game emits a view") {
            Input::Update(update) if update.view.table.is_none() => break,
            _ => {}
        }
    }

    // Open a Solo manual table and advance to turn 2.
    let request = game_manual::manual::solo_request();
    commands.send(SessionCommand::TableSolo(request));
    let mut table_update = None;
    while table_update.is_none() {
        if let Input::Update(update) = inbox.recv().expect("solo table emits a view")
            && update.view.table.is_some()
        {
            table_update = Some(update);
        }
    }
    commands.send(SessionCommand::TableAct(
        vellum_protocol::protocol::TableAction::NextTurn {},
    ));
    let mut advanced_update = None;
    while advanced_update.is_none() {
        if let Input::Update(update) = inbox.recv().expect("solo table advances turn")
            && update.view.table.is_some()
            && update.view.turn.number > 1
        {
            advanced_update = Some(update);
        }
    }
    let table_update = advanced_update.unwrap();

    let mut bugs = vellum_client::bugs::Bugs::new(bugs_dir.clone());
    bugs.seen(&Input::Update(table_update.clone()));
    bugs.save(
        &app_client::command::Request::SaveBug {
            description: "Manual table bug".to_owned(),
            ai: false,
            region: kit_ui::input::Rect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 100.0,
            },
            window: kit_ui::input::Size {
                width: 800.0,
                height: 600.0,
            },
        },
        None,
        Some(&commands),
    );
    while let Ok(input) = inbox.recv() {
        if let Input::BugSaved(result) = input {
            result.expect("bug report saved");
            break;
        }
    }
    commands.close();

    assert_manual_table_report(&bugs_dir, &table_update);
    let _ = std::fs::remove_dir_all(&data);
}

fn assert_manual_table_report(
    bugs_dir: &std::path::Path,
    table_update: &vellum_protocol::GameUpdate,
) {
    let folder = std::fs::read_dir(bugs_dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.is_dir() && path.join("report.md").is_file())
        .expect("saved report folder");
    assert!(!folder.join("replay.json").exists());
    assert!(!folder.join("searches.json").exists());
    assert!(folder.join("table.jsonl").is_file());

    let view: vellum_protocol::GameUpdate =
        serde_json::from_str(&std::fs::read_to_string(folder.join("view.json")).unwrap()).unwrap();
    assert_eq!(view.session, table_update.session);
    assert_eq!(view.view.turn.number, table_update.view.turn.number);
    assert_eq!(view.view.turn.step, table_update.view.turn.step);

    let md = std::fs::read_to_string(folder.join("report.md")).unwrap();
    assert!(md.contains("table: \"solo\"\n"), "{md}");
    assert!(md.contains("deck: \""), "{md}");
    assert!(
        md.contains(&format!("turn: {}\n", table_update.view.turn.number)),
        "{md}"
    );
    assert!(md.contains("seed: \n"), "{md}");
    assert!(md.contains("just client app --table "), "{md}");
    assert!(!md.contains("seed: 42"), "{md}");
    assert!(!md.contains("just review"), "{md}");

    // Reopen the saved table.jsonl via `Live::resuming_table`.
    let (reopen_sender, reopen_inbox) = channel();
    let reopen = session::spawn(
        Class::Utility,
        {
            let inbox = Inbox::new(reopen_sender.clone(), || true);
            let table_path = folder.join("table.jsonl");
            move || session::Live::new(None, inbox.clone()).resuming_table(table_path.clone())
        },
        Inbox::new(reopen_sender, || true),
    );
    while let Ok(input) = reopen_inbox.recv() {
        if let Input::Update(update) = input
            && update.view.table.is_some()
        {
            assert_eq!(update.view.turn.number, table_update.view.turn.number);
            assert_eq!(update.view.turn.step, table_update.view.turn.step);
            break;
        }
    }
    reopen.close();
}

fn run_stopped_write_case(
    scratch: &std::path::Path,
    name: &str,
    setup: &dyn Fn(&std::path::Path),
    expected_notice: Option<(app_client::Failure, &str)>,
) {
    use app_client::{Client, Config, Failure};
    use kit_frame::frame::Role;
    use kit_ui::input::{Input as DeviceInput, Insets, Size};
    use vellum_client::session::Session as _;

    let data = scratch.join(name);
    std::fs::create_dir_all(&data).unwrap();
    setup(&data);
    let dirs = vellum_shell::Dirs {
        data: data.clone(),
        logs: data.join("logs"),
        bugs: data.join("bugs"),
    };

    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 1600.0,
            height: 900.0,
        },
        scale: 2.0,
        safe_area: Insets::default(),
    }));

    let loaded = vellum_client::settings::load(&dirs.data);
    if let Some(settings) = loaded.settings {
        client.handle(Input::Settings(settings));
    }
    if loaded.problem.is_some() && !dirs.data.join(vellum_client::settings::BACKUP).is_file() {
        client.handle(Input::Failure(Failure::SettingsReset));
    }

    let (sender, inbox) = channel();
    let mut live = session::Live::new(Some(dirs), Inbox::new(sender, || true));
    live.begin();
    for input in inbox.try_iter() {
        if let Some((expected_failure, _)) = expected_notice
            && let Input::Failure(failure) = &input
        {
            assert_eq!(*failure, expected_failure, "{name}");
        }
        client.handle(input);
    }
    live.end();

    let frame = client.frame(2_000_000_000);
    let has_notice = frame.resolved.iter().any(|element| {
        element.role == Role::Region && frame.name(element.name) == "failure notice"
    });
    match expected_notice {
        Some((_, words)) => {
            assert!(has_notice, "{name}: missing failure notice on start screen");
            assert!(
                frame
                    .resolved
                    .iter()
                    .any(|element| frame.name(element.name) == words),
                "{name}: missing notice words {words:?}"
            );
        }
        None => assert!(!has_notice, "{name}: unexpected failure notice"),
    }
}

#[test]
fn live_begin_on_stopped_write_states_reaches_start_screen_with_notice() {
    use app_client::Failure;

    let scratch = tempfile::tempdir().unwrap();
    let run_case =
        |name, setup, expected| run_stopped_write_case(scratch.path(), name, setup, expected);

    run_case(
        "truncated-replay",
        &|data| {
            let replays = data.join("replays");
            std::fs::create_dir_all(&replays).unwrap();
            std::fs::write(replays.join("1000-1.json"), b"{\"formatVersion\":1").unwrap();
        },
        Some((
            Failure::SaveNotRestored,
            "A saved game could not be restored.",
        )),
    );
    assert!(
        scratch
            .path()
            .join("truncated-replay/replays/unreadable/1000-1.json")
            .is_file()
    );

    run_case(
        "empty-replay",
        &|data| {
            let replays = data.join("replays");
            std::fs::create_dir_all(&replays).unwrap();
            std::fs::write(replays.join("1000-1.json"), b"").unwrap();
        },
        Some((
            Failure::SaveNotRestored,
            "A saved game could not be restored.",
        )),
    );
    assert!(
        scratch
            .path()
            .join("empty-replay/replays/unreadable/1000-1.json")
            .is_file()
    );

    run_case(
        "only-partial-replay",
        &|data| {
            let replays = data.join("replays");
            std::fs::create_dir_all(&replays).unwrap();
            std::fs::write(replays.join("1000-1.partial"), b"{\"formatVersion\":1").unwrap();
        },
        None,
    );
    assert!(
        scratch
            .path()
            .join("only-partial-replay/replays/1000-1.partial")
            .is_file()
    );

    run_case(
        "truncated-settings",
        &|data| {
            std::fs::write(data.join(vellum_client::settings::FILE), b"{\"version\":2").unwrap();
        },
        Some((Failure::SettingsReset, "Settings were reset.")),
    );
    assert!(
        scratch
            .path()
            .join("truncated-settings")
            .join(vellum_client::settings::UNREADABLE)
            .is_file()
    );
}

#[test]
fn a_session_thread_panic_notifies_the_client_and_rebuilds_the_session() {
    use app_client::Failure;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use vellum_session::journal::{self, Level};

    struct PanicOnce {
        generation: usize,
        begins: Arc<AtomicUsize>,
    }

    impl Session for PanicOnce {
        fn begin(&mut self) {
            self.begins.fetch_add(1, Ordering::SeqCst);
        }

        fn run(&mut self, command: SessionCommand) -> Reply {
            assert!(self.generation > 0, "a test fault: session run panicked");
            match command {
                SessionCommand::Concede(session) => {
                    Reply::Done(Err(SessionError::StaleSession { session }))
                }
                _ => Reply::Done(Ok(())),
            }
        }
    }

    let begins = Arc::new(AtomicUsize::new(0));
    let built = Arc::new(AtomicUsize::new(0));
    let (sender, inbox) = channel();
    let commands = session::spawn(
        Class::Utility,
        {
            let begins = Arc::clone(&begins);
            let built = Arc::clone(&built);
            move || {
                let generation = built.fetch_add(1, Ordering::SeqCst);
                PanicOnce {
                    generation,
                    begins: Arc::clone(&begins),
                }
            }
        },
        Inbox::new(sender, || true),
    );

    commands.send(SessionCommand::Concede(SessionId(1)));
    let notice = inbox.recv().expect("the panic notifies the client");
    assert_eq!(notice, Input::Failure(Failure::GameStopped));

    commands.send(SessionCommand::Concede(SessionId(2)));
    let reply = inbox.recv().expect("the rebuilt session answers");
    assert_eq!(
        reply,
        Input::Reply(Reply::Done(Err(SessionError::StaleSession {
            session: SessionId(2),
        })))
    );

    commands.close();
    assert_eq!(built.load(Ordering::SeqCst), 2, "rebuilt once");
    assert_eq!(
        begins.load(Ordering::SeqCst),
        1,
        "begin is not called on the rebuilt session"
    );
    assert!(
        journal::recent(journal::CAPACITY).iter().any(|record| {
            record.level == Level::Error
                && record.source == "session"
                && record.data["step"] == "run"
                && record.data["panic"]
                    .as_str()
                    .is_some_and(|text| text.contains("session run panicked"))
        }),
        "the journal holds the session panic"
    );
}

fn make_unfinished_save(dirs: &vellum_shell::Dirs) -> std::path::PathBuf {
    let (sent, views) = channel();
    let sessions = vellum_shell::sessions(&vellum_cards::CARDS, dirs, move |view| {
        sent.send(view).unwrap();
    });
    sessions
        .start(&StartRequest {
            format: None,
            opponents: None,
            agent: "random".to_owned(),
            seed: Some(42),
            fair: false,
            deck: vellum_protocol::RANDOM_DECK.to_owned(),
            opponent_deck: None,
            work: None,
        })
        .unwrap();
    loop {
        let view = views.recv().expect("the unfinished game sends a view");
        if matches!(view.view.status, vellum_session::Status::Deciding { .. }) {
            break;
        }
    }
    drop(sessions);
    let replays = dirs.data.join("replays");
    let saved = std::fs::read_dir(&replays)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let held = dirs.data.join("older.json");
    std::fs::rename(saved, &held).unwrap();
    held
}

#[test]
fn launch_moves_bad_save_aside_notifies_and_resumes_older_game() {
    use app_client::Failure;
    use kit_frame::frame::Role;
    use kit_ui::input::{Insets, Size};

    let scratch = tempfile::tempdir().unwrap();
    let data = scratch.path();
    let dirs = vellum_shell::Dirs {
        data: data.to_owned(),
        logs: data.join("logs"),
        bugs: data.join("bugs"),
    };
    let held = make_unfinished_save(&dirs);
    let replays = data.join("replays");
    let older = replays.join("1000-1.json");
    let bad = replays.join("9999999999999-1.json");
    std::fs::write(&bad, b"{broken").unwrap();

    let (sender, inbox) = channel();
    let mut live = session::Live::new(Some(dirs.clone()), Inbox::new(sender, || true));
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 1600.0,
            height: 900.0,
        },
        scale: 2.0,
        safe_area: Insets::default(),
    }));
    live.begin();
    let mut saw_agents = false;
    loop {
        let input = inbox
            .recv()
            .expect("the live session sends its launch inputs");
        match &input {
            Input::Agents(_) => saw_agents = true,
            Input::Failure(Failure::SaveNotRestored) => {
                assert!(saw_agents, "the notice follows the start screen");
                client.handle(input);
                break;
            }
            _ => {}
        }
        client.handle(input);
    }
    let frame = client.frame(2_000_000_000);
    assert!(
        frame
            .resolved
            .iter()
            .any(|element| frame.name(element.name) == "start panel")
    );
    assert!(frame.resolved.iter().any(
        |element| element.role == Role::Region && frame.name(element.name) == "failure notice"
    ));
    assert!(
        frame
            .resolved
            .iter()
            .any(|element| frame.name(element.name) == "A saved game could not be restored.")
    );
    assert!(replays.join("unreadable/9999999999999-1.json").is_file());

    // A second damaged save is skipped when the player asks to resume the older game.
    std::fs::rename(held, &older).unwrap();
    let second_bad = replays.join("9999999999998-1.json");
    std::fs::write(&second_bad, b"{broken again").unwrap();
    assert!(matches!(
        live.run(SessionCommand::Resume),
        Reply::Done(Ok(()))
    ));
    let mut saw_notice = false;
    let mut resumed = false;
    while !(saw_notice && resumed) {
        let input = inbox
            .recv()
            .expect("the live session sends its resume inputs");
        match &input {
            Input::Failure(Failure::SaveNotRestored) => saw_notice = true,
            Input::GameStarted {
                game,
                resumed: true,
                ..
            } => {
                assert_eq!(game.as_deref(), Some("1000-1"));
                resumed = true;
            }
            _ => {}
        }
        client.handle(input);
    }
    assert!(replays.join("unreadable/9999999999998-1.json").is_file());
    assert!(older.is_file());
    live.end();
    drop(live);

    assert_launch_resumes_older(dirs, &replays, &bad);
}

fn assert_launch_resumes_older(
    dirs: vellum_shell::Dirs,
    replays: &std::path::Path,
    bad: &std::path::Path,
) {
    use app_client::Failure;
    // At launch, a damaged newer save also leaves the older game available to resume.
    std::fs::write(bad, b"{broken on launch").unwrap();
    let (sender, inbox) = channel();
    let (calibrated, calls) = channel::<()>();
    let mut live = session::Live::new(Some(dirs), Inbox::new(sender, || true)).calibrating(
        None,
        None,
        Box::new(move || {
            calibrated.send(()).unwrap();
            None
        }),
    );
    live.begin();
    live.start_screen_ready();
    assert_eq!(calls.recv(), Err(std::sync::mpsc::RecvError));
    let (mut agents, mut notice, mut resumed) = (false, false, false);
    while !(notice && resumed) {
        match inbox
            .recv()
            .expect("the live session sends its launch inputs")
        {
            Input::Agents(_) => agents = true,
            Input::Failure(Failure::SaveNotRestored) => {
                assert!(agents, "the notice follows the agents");
                notice = true;
            }
            Input::GameStarted {
                game,
                resumed: true,
                ..
            } => {
                assert_eq!(game.as_deref(), Some("1000-1"));
                resumed = true;
            }
            _ => {}
        }
    }
    assert!(replays.join("unreadable/9999999999999-1.json").is_file());
    live.end();
}

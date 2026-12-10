//! Safe-swap detection (`SwapWatch`): verifies that `Request::SwapLibrary` is emitted only when
//! the start screen is idle for ten seconds with no sheet, game or connected table, or on the
//! frame a finished match returns to the start screen, and never for the running commit, a `bad`
//! commit, or when `Request::Quit` is pending.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use app_client::command::Request;
use app_client::{Client, Config, Input, Screen};
use glam::Vec2;
use kit_frame::frame::{Role, Wake};
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{
    Button, Insets, Key, KeyCode, KeyPhase, Modifiers, Pointer, PointerKind, PointerPhase, Size,
};
use vellum_client::app::swap::{IDLE_INTERVAL_NS, SwapWatch, UpdateSource};
use vellum_protocol::GameUpdate;
use vellum_protocol::protocol::{LinkState, LossReason, OutcomeView, Side, Status};
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder, lobby, table};
use vellum_update::Current;

/// One second in nanoseconds, the unit of the host clock.
pub(super) const SEC: u64 = 1_000_000_000;

/// A fake updater whose ready version a test controls and whose `playing` flag it inspects.
#[derive(Clone, Default)]
struct FakeUpdater {
    ready: Arc<Mutex<Option<String>>>,
    playing: Arc<AtomicBool>,
    revoked: bool,
    /// Whether a newer host is ready to install.
    host_ready: Arc<AtomicBool>,
    /// How many times the watch said to install the host.
    host_installs: Arc<AtomicU64>,
    /// How many host installs failed.
    host_failures: Arc<AtomicU64>,
}

impl FakeUpdater {
    fn with_ready(commit: &str) -> Self {
        Self {
            ready: Arc::new(Mutex::new(Some(commit.to_owned()))),
            ..Self::default()
        }
    }

    fn playing(&self) -> bool {
        self.playing.load(Ordering::Relaxed)
    }
}

impl UpdateSource for FakeUpdater {
    fn ready(&self) -> Option<String> {
        self.ready.lock().unwrap().clone()
    }

    fn running_revoked(&self) -> bool {
        self.revoked
    }

    fn set_playing(&self, playing: bool) {
        self.playing.store(playing, Ordering::Relaxed);
    }

    fn host_ready(&self) -> bool {
        self.host_ready.load(Ordering::Relaxed)
    }

    fn install_host(&self) {
        self.host_installs.fetch_add(1, Ordering::Relaxed);
    }

    fn host_failures(&self) -> u64 {
        self.host_failures.load(Ordering::Relaxed)
    }
}

pub(super) fn client_on_start() -> Client {
    let mut client = Client::new(
        crate::test_data::data(),
        Config {
            elements: 2048,
            draws: 2048,
            name_bytes: 65_536,
        },
    );
    client.handle(Input::Device(DeviceInput::Platform { mac: true }));
    client.handle(Input::Device(DeviceInput::Surface {
        size: Size {
            width: 1600.0,
            height: 900.0,
        },
        scale: 2.0,
        safe_area: Insets::default(),
    }));
    client.handle(Input::Agents(Vec::new()));
    client
}

pub(super) fn give(client: &mut Client, watch: &mut SwapWatch, input: Input) {
    watch.input(&input);
    client.handle(input);
}

fn step(client: &mut Client, watch: &mut SwapWatch, clock: u64) -> Option<Request> {
    client.frame(clock);
    watch.after(client, clock);
    watch.take_request()
}

fn game_update(status: Status) -> Input {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let mut view = builder.build();
    view.status = status;
    Input::Update(Box::new(GameUpdate {
        session: vellum_protocol::SessionId(1),
        view,
    }))
}

pub(super) fn connected_table_update() -> Input {
    let mut builder = ViewBuilder::sample();
    builder.script(ScriptBuilder::reset().build());
    let mut view = builder.build();
    let mut shown = table(&view);
    shown.link = LinkState::Connected {
        direct: true,
        round_trip_ms: None,
    };
    view.table = Some(shown);
    Input::Update(Box::new(GameUpdate {
        session: vellum_protocol::SessionId(2),
        view,
    }))
}

fn key_down(code: KeyCode, command: bool) -> Input {
    Input::Device(DeviceInput::Key(Key {
        code,
        phase: KeyPhase::Down,
        modifiers: Modifiers {
            command,
            ..Modifiers::default()
        },
    }))
}

fn click(client: &mut Client, watch: &mut SwapWatch, clock: u64, role: Role, name: &str) {
    let frame = client.frame(clock).clone();
    let element = (frame.resolved.iter())
        .find(|element| element.role == role && frame.name(element.name) == name)
        .unwrap_or_else(|| panic!("no {role:?} named {name:?}"));
    let at = element.corners.iter().copied().sum::<Vec2>() / 4.0;
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        give(
            client,
            watch,
            Input::Device(DeviceInput::Pointer(Pointer {
                id: 0,
                kind: PointerKind::Mouse,
                phase,
                position: at,
                button: Button::Primary,
                wheel: Vec2::ZERO,
                modifiers: Modifiers::default(),
            })),
        );
    }
}

#[test]
fn no_swap_while_game_in_progress_or_sheet_open_or_table_connected() {
    // 1. Game in progress.
    let fake = FakeUpdater::with_ready("new-sha");
    let mut watch = SwapWatch::new(Box::new(fake.clone()), "old-sha", None);
    let mut client = client_on_start();
    give(&mut client, &mut watch, game_update(Status::Playing));
    assert_eq!(step(&mut client, &mut watch, 0), None);
    assert!(fake.playing());
    assert_eq!(watch.wake(), Wake::Never);
    assert_eq!(step(&mut client, &mut watch, 30 * SEC), None);

    // 2. Sheet open over the start screen.
    let fake = FakeUpdater::with_ready("new-sha");
    let mut watch = SwapWatch::new(Box::new(fake), "old-sha", None);
    let mut client = client_on_start();
    give(&mut client, &mut watch, key_down(KeyCode::B, true));
    assert_eq!(step(&mut client, &mut watch, 0), None);
    assert!(client.sheet_open());
    assert_eq!(watch.wake(), Wake::Never);
    assert_eq!(step(&mut client, &mut watch, 30 * SEC), None);

    // 3. Connected manual table and lobby.
    let fake = FakeUpdater::with_ready("new-sha");
    let mut watch = SwapWatch::new(Box::new(fake), "old-sha", None);
    let mut client = client_on_start();
    give(&mut client, &mut watch, connected_table_update());
    assert_eq!(step(&mut client, &mut watch, 0), None);
    assert!(client.table_connected());
    assert_eq!(watch.wake(), Wake::Never);
    assert_eq!(step(&mut client, &mut watch, 30 * SEC), None);

    give(&mut client, &mut watch, Input::Lobby(Box::new(lobby(true))));
    assert_eq!(step(&mut client, &mut watch, 40 * SEC), None);
    assert_eq!(client.screen(), Screen::Lobby);
    assert_eq!(watch.wake(), Wake::Never);
    assert_eq!(step(&mut client, &mut watch, 70 * SEC), None);
}

#[test]
fn swaps_once_on_start_screen_after_idle_period_and_input_resets_timer() {
    let fake = FakeUpdater::with_ready("new-sha");
    let mut watch = SwapWatch::new(Box::new(fake), "old-sha", None);
    let mut client = client_on_start();

    assert_eq!(step(&mut client, &mut watch, 0), None);
    assert_eq!(watch.wake(), Wake::At(IDLE_INTERVAL_NS));

    // User input at 5 seconds resets the 10-second idle timer to 15 seconds.
    give(&mut client, &mut watch, key_down(KeyCode::A, false));
    assert_eq!(step(&mut client, &mut watch, 5 * SEC), None);
    assert_eq!(watch.wake(), Wake::At(15 * SEC));

    // At 10 seconds only 5 seconds have passed since the input, so no swap yet.
    assert_eq!(step(&mut client, &mut watch, 10 * SEC), None);
    assert_eq!(watch.wake(), Wake::At(15 * SEC));

    // At 15 seconds, ten idle seconds have elapsed: one swap request is emitted.
    assert_eq!(
        step(&mut client, &mut watch, 15 * SEC),
        Some(Request::SwapLibrary("new-sha".to_owned()))
    );

    // Later idle frames do not emit a duplicate swap request for the same commit.
    assert_eq!(step(&mut client, &mut watch, 25 * SEC), None);
    assert_eq!(step(&mut client, &mut watch, 35 * SEC), None);
}

#[test]
fn a_revoked_running_version_swaps_as_soon_as_the_start_screen_is_safe() {
    let mut fake = FakeUpdater::with_ready("new-sha");
    fake.revoked = true;
    let mut watch = SwapWatch::new(Box::new(fake), "old-sha", None);
    let mut client = client_on_start();
    give(&mut client, &mut watch, key_down(KeyCode::B, true));
    assert_eq!(step(&mut client, &mut watch, 0), None);
    assert!(client.sheet_open());

    give(&mut client, &mut watch, key_down(KeyCode::Escape, false));
    assert_eq!(
        step(&mut client, &mut watch, SEC),
        Some(Request::SwapLibrary("new-sha".to_owned()))
    );
}

#[test]
fn swaps_immediately_when_match_ends_and_returns_to_start() {
    let fake = FakeUpdater::with_ready("new-sha");
    let mut watch = SwapWatch::new(Box::new(fake.clone()), "old-sha", None);
    let mut client = client_on_start();

    give(&mut client, &mut watch, game_update(Status::Playing));
    assert_eq!(step(&mut client, &mut watch, SEC), None);
    assert!(fake.playing());

    give(
        &mut client,
        &mut watch,
        game_update(Status::Over {
            outcome: OutcomeView::Win {
                winner: Side::YOU,
                reason: LossReason::Life,
                by: None,
            },
        }),
    );
    // Advance past the result reveal so the New Game button is interactive.
    assert_eq!(step(&mut client, &mut watch, 2 * SEC), None);
    assert!(!fake.playing());
    assert_eq!(step(&mut client, &mut watch, 6 * SEC), None);

    click(&mut client, &mut watch, 6 * SEC, Role::Button, "New Game");
    assert_eq!(client.screen(), Screen::Start);
    assert_eq!(
        step(&mut client, &mut watch, 6 * SEC),
        Some(Request::SwapLibrary("new-sha".to_owned()))
    );
}

#[test]
fn no_swap_for_running_commit_bad_commit_or_when_quit_pending() {
    // 1. Ready commit equals the running commit.
    let fake = FakeUpdater::with_ready("running-sha");
    let mut watch = SwapWatch::new(Box::new(fake), "running-sha", None);
    let mut client = client_on_start();
    assert_eq!(step(&mut client, &mut watch, 0), None);
    assert_eq!(step(&mut client, &mut watch, IDLE_INTERVAL_NS), None);

    // 2. Ready commit is marked bad in `current.json`.
    let temp = tempfile::tempdir().expect("temp dir");
    let current_path = temp.path().join("current.json");
    let mut current = Current::new("old-sha".to_owned(), 1, "public".to_owned());
    current.mark_bad("bad-sha");
    current.write(&current_path).expect("write current.json");

    let fake = FakeUpdater::with_ready("bad-sha");
    let mut watch = SwapWatch::new(Box::new(fake), "old-sha", Some(current_path));
    let mut client = client_on_start();
    assert_eq!(step(&mut client, &mut watch, 0), None);
    assert_eq!(step(&mut client, &mut watch, IDLE_INTERVAL_NS), None);

    // 3. `Request::Quit` suppresses swapping permanently.
    let fake = FakeUpdater::with_ready("new-sha");
    let mut watch = SwapWatch::new(Box::new(fake), "old-sha", None);
    let mut client = client_on_start();
    assert_eq!(step(&mut client, &mut watch, 0), None);
    watch.request(&Request::Quit);
    assert_eq!(step(&mut client, &mut watch, IDLE_INTERVAL_NS), None);
    assert_eq!(watch.wake(), Wake::Never);
}

#[test]
fn a_ready_host_installs_only_when_the_start_screen_is_idle_and_failures_count_once_each() {
    let fake = FakeUpdater::default();
    fake.host_ready.store(true, Ordering::Relaxed);
    let installs = || fake.host_installs.load(Ordering::Relaxed);

    // Not during a game.
    let mut watch = SwapWatch::new(Box::new(fake.clone()), "old-sha", None);
    let mut client = client_on_start();
    give(&mut client, &mut watch, game_update(Status::Playing));
    step(&mut client, &mut watch, 0);
    step(&mut client, &mut watch, 30 * SEC);
    assert_eq!(installs(), 0);

    // On the start screen, only after it sits idle.
    let mut watch = SwapWatch::new(Box::new(fake.clone()), "old-sha", None);
    let mut client = client_on_start();
    step(&mut client, &mut watch, 0);
    step(&mut client, &mut watch, IDLE_INTERVAL_NS - 1);
    assert_eq!(installs(), 0);
    assert_eq!(step(&mut client, &mut watch, IDLE_INTERVAL_NS), None);
    assert_eq!(installs(), 1);

    assert_eq!(watch.take_host_failures(), 0);
    fake.host_failures.store(2, Ordering::Relaxed);
    assert_eq!(watch.take_host_failures(), 2);
    assert_eq!(watch.take_host_failures(), 0);
}

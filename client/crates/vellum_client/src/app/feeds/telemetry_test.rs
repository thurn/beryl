//! Drives the first match through the host, live session, settings writer and HTTP uploader.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app_client::settings::Setting;
use app_client::{Client, Config, Input};
use app_screens::screens::{settings, start};
use flate2::read::GzDecoder;
use glam::Vec2;
use kit_frame::frame::{Frame, Role};
use kit_ui::element::Action;
use kit_ui::input::{
    Button, Input as DeviceInput, Insets, Modifiers, Pointer, PointerKind, PointerPhase, Size,
};
use serde_json::{Value, json};
use vellum_host::{Class, Draw, FrameLoop, Handle, Inbox, Opened, Shown, Ticks, spawn_named};
use vellum_protocol::{DECKS, GameUpdate, Status};
use vellum_telemetry::{Consent, FakeClock, Headers, Kind, Telemetry, Urls, identity};

use super::{Finish, Live, Parts, Saver, Source, surface_app_feed};
use crate::bugs::Bugs;
use crate::session;
use crate::tier::Tiered;

#[path = "../../../../../test_data.rs"]
mod test_data;

/// A deadline for hangs in the session or uploader. All progress uses session messages or
/// an uploader flush, and the clock only advances when the test moves it.
const HANG: Duration = Duration::from_secs(30);

struct Headless;

impl Ticks for Headless {
    fn set_running(&mut self, _running: bool) {}
}

impl Draw for Headless {
    fn draw(&mut self, _frame: &Frame) -> Option<Shown> {
        Some(Shown::default())
    }
}

struct PlayedMatch {
    frames: FrameLoop<Headless>,
    inputs: Receiver<Input>,
    telemetry: Arc<Telemetry>,
    clock: Arc<FakeClock>,
    frame_ns: u64,
}

impl PlayedMatch {
    fn new(data: &Path, urls: Urls) -> Self {
        let dirs = vellum_shell::Dirs {
            data: data.to_owned(),
            bugs: data.join("bugs"),
            logs: data.join("logs"),
        };
        let (loaded, saver) = Saver::open(dirs.data.clone(), |error| panic!("{error}"));
        assert!(loaded.settings.is_none(), "the install starts fresh");

        super::telemetry::process_started();
        let clock = Arc::new(FakeClock::default());
        let hooks = super::telemetry::Hooks::start_with_clock(
            dirs.data.clone(),
            loaded.settings.as_ref(),
            urls,
            clock.clone(),
        )
        // A test build carries the development stamp, and a development build queues no report.
        .with_commit("1111111111111111111111111111111111111111");
        let analytics = hooks.weak_telemetry().unwrap();
        let telemetry = analytics.upgrade().unwrap();
        let replays = hooks.replays();
        let (sender, inputs) = channel();
        let inbox = Inbox::new(sender, || true);
        let commands = session::spawn(
            Class::Utility,
            {
                let dirs = dirs.clone();
                let inbox = inbox.clone();
                move || {
                    Live::new(Some(dirs.clone()), inbox.clone())
                        .offering(&["random".to_owned()])
                        .on_calling_thread(crate::sync::BUDGET)
                        .uploading(replays.clone())
                        .calibrating(
                            None,
                            Some(analytics.clone()),
                            Box::new(|| {
                                Some(vellum_search::calibrate::Calibration {
                                    steps_per_second: 250_000.0,
                                    level: 60,
                                })
                            }),
                        )
                }
            },
            inbox,
        );
        let tier = crate::tier::Pending::default();
        *tier.borrow_mut() = Some(Tiered {
            setting: "automatic".to_owned(),
            slowest_ms: Some(5.0),
            median_ms: Some(4.0),
            took_ms: 25.0,
            probe_frames: Some(5),
            interval_ms: 1000.0 / 60.0,
            tier: "baseline".to_owned(),
        });
        let feed = surface_app_feed(
            Source::Live(commands),
            None,
            None,
            dirs.logs,
            60.0,
            Parts {
                finish: Finish::AtExit,
                bugs: Bugs::new(dirs.bugs),
                telemetry: hooks,
                audio: None,
                saver: Some(saver),
                tier,
                swap: None,
            },
        );
        let client = Client::new(test_data::data(), Config::LARGEST);
        let mut frames = FrameLoop::new(client, Headless).with_feed(feed);
        frames.feed().opened(&Opened {
            display_hz: 60.0,
            adapter: "Test GPU (Vulkan)".to_owned(),
        });
        frames.handle(Input::Device(DeviceInput::Surface {
            size: Size {
                width: 1600.0,
                height: 900.0,
            },
            scale: 1.0,
            safe_area: Insets::default(),
        }));
        Self {
            frames,
            inputs,
            telemetry,
            clock,
            frame_ns: 0,
        }
    }

    fn receive(&mut self, until: impl Fn(&Input) -> bool) -> Input {
        let deadline = Instant::now() + HANG;
        loop {
            let input = self
                .inputs
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .expect("live session input");
            assert!(!matches!(input, Input::GameStopped(_)), "{input:?}");
            let done = until(&input);
            self.frames.handle(input.clone());
            if done {
                return input;
            }
        }
    }

    fn draw(&mut self) {
        self.frame_ns += 1_000_000_000;
        self.frames.tick(self.frame_ns, &mut Headless);
        while self.frames.next_request().is_some() {}
    }

    fn dispatch(&mut self, action: &Action) {
        self.frames.client().dispatch(action);
    }

    fn has_label(&mut self, name: &str) -> bool {
        let frame = self.frames.client().last_frame();
        frame
            .resolved
            .iter()
            .any(|element| frame.name(element.name) == name)
    }

    fn button_position(&mut self, button: &str) -> Option<Vec2> {
        let frame = self.frames.client().last_frame();
        let element = frame
            .resolved
            .iter()
            .find(|element| element.role == Role::Button && frame.name(element.name) == button)?;
        Some(element.corners.iter().copied().sum::<Vec2>() / 4.0)
    }

    fn press(&mut self, button: &str) {
        let position = self
            .button_position(button)
            .unwrap_or_else(|| panic!("no {button} button"));
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            self.frames
                .handle(Input::Device(DeviceInput::Pointer(Pointer {
                    id: 0,
                    kind: PointerKind::Mouse,
                    phase,
                    position,
                    button: Button::Primary,
                    wheel: Vec2::ZERO,
                    modifiers: Modifiers::default(),
                })));
        }
        self.draw();
    }

    fn start(&mut self) {
        self.receive(|input| matches!(input, Input::Agents(_)));
        self.clock.advance(Duration::from_secs(1));
        self.draw();
        self.receive(|input| matches!(input, Input::Calibrated { .. }));
        self.draw();
    }

    fn start_game(&mut self) -> vellum_protocol::protocol::DecisionId {
        self.clock.advance(Duration::from_secs(1));
        let deck = DECKS
            .iter()
            .position(|deck| deck.key == "forgetful-fish")
            .unwrap();
        self.dispatch(&Action::new(start::Message::Deck(start::DeckPick::At(
            deck,
        ))));
        self.dispatch(&Action::new(start::Message::Seed("1".to_owned())));
        self.dispatch(&Action::new(start::Message::FairDeal));
        self.dispatch(&Action::new(start::Message::Start(None)));
        self.draw();
        self.receive(|input| matches!(input, Input::GameStarted { .. }));
        let decision = self.decision();
        self.draw();
        assert!(self.has_label("Analytics"));
        decision
    }

    /// Waits for the player's next decision and returns its id.
    fn decision(&mut self) -> vellum_protocol::protocol::DecisionId {
        let Input::Update(update) = self.receive(|input| matches!(input, Input::Update(update) if matches!(update.view.status, Status::Deciding { .. }))) else {
            unreachable!();
        };
        let Status::Deciding { decision } = &update.view.status else {
            unreachable!();
        };
        decision.id
    }

    fn finish_game(&mut self) -> Box<GameUpdate> {
        // The opening animations finish on the display's clock. Depending on the coin
        // toss, the player can choose to play first or start at the mulligan.
        let choice = (0..12)
            .find_map(|_| {
                self.draw();
                ["Play", "Keep 7"]
                    .into_iter()
                    .find(|button| self.button_position(button).is_some())
            })
            .expect("the first game offers an opening choice");
        self.press(choice);
        self.decision();
        self.dispatch(&Action::new(settings::Message::Open));
        self.dispatch(&Action::new(settings::Message::Concede));
        self.dispatch(&Action::new(settings::Message::Concede));
        self.draw();
        let Input::Update(over) = self.receive(|input| {
            matches!(input, Input::Update(update) if matches!(update.view.status, Status::Over { .. }))
        }) else {
            unreachable!();
        };
        over
    }

    fn log_settings(&mut self, enabled: bool) {
        for setting in [
            Setting::CollectCrashReports(enabled),
            Setting::CollectGameplayLogs(enabled),
        ] {
            self.dispatch(&Action::new(settings::Message::Change(setting)));
        }
        self.draw();
    }
}

struct HttpRequest {
    method: String,
    path: String,
    headers: Headers,
    body: Vec<u8>,
}

fn read_request(stream: &TcpStream) -> HttpRequest {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let mut words = line.split_whitespace();
    let method = words.next().unwrap().to_owned();
    let path = words.next().unwrap().to_owned();
    let mut headers = Headers::new();
    loop {
        line.clear();
        reader.read_line(&mut line).unwrap();
        if line.trim().is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').unwrap();
        headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
    }
    let mut body = vec![0; headers["content-length"].parse().unwrap()];
    reader.read_exact(&mut body).unwrap();
    HttpRequest {
        method,
        path,
        headers,
        body,
    }
}

/// A local server that can leave requests queued with a retriable response.
struct Stub {
    address: SocketAddr,
    retry: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    requests: Arc<Mutex<Vec<HttpRequest>>>,
    thread: Option<Handle<()>>,
}

impl Stub {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let retry = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let thread = spawn_named("telemetry test server", {
            let (retry, stop, requests) = (retry.clone(), stop.clone(), requests.clone());
            move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    if stop.load(Ordering::Acquire) {
                        break;
                    }
                    stream.set_read_timeout(Some(HANG)).unwrap();
                    let request = read_request(&stream);
                    let (status, body) = if retry.load(Ordering::Acquire) {
                        ("503 Service Unavailable", "{}")
                    } else if request.path == "/bug-reports" {
                        ("201 Created", r#"{"id":"stub-report"}"#)
                    } else {
                        ("200 OK", "{}")
                    };
                    requests.lock().unwrap().push(request);
                    write!(
                        stream,
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len(),
                    ).unwrap();
                }
            }
        });
        Self {
            address,
            retry,
            stop,
            requests,
            thread: Some(thread),
        }
    }

    fn urls(&self) -> Urls {
        let origin = format!("http://{}", self.address);
        Urls {
            posthog_host: origin.clone(),
            posthog_key: "phc_test".to_owned(),
            sentry_dsn: format!("http://key@{}/1", self.address),
            worker_base: origin,
        }
    }

    fn take(&self) -> Vec<HttpRequest> {
        std::mem::take(&mut *self.requests.lock().unwrap())
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect(self.address);
        self.thread.take().unwrap().join().unwrap();
    }
}

fn assert_unsent(run: &PlayedMatch, stub: &Stub) {
    run.telemetry.flush(HANG);
    assert!(stub.take().is_empty());
    assert!(run.telemetry.spool_folder().entries().is_empty());
    assert!(run.telemetry.install_id().is_none());
    assert!(!identity::path(run.telemetry.data()).exists());
}

fn assert_saved(data: &Path, allows_logs: bool) {
    let saved = crate::settings::load(data).settings.unwrap();
    assert!(saved.analytics_answered);
    assert_eq!(saved.collect_crash_reports, allows_logs);
    assert_eq!(saved.collect_gameplay_logs, allows_logs);
}

#[test]
fn first_match_analytics_no_discards_the_launch_and_game_measurements() {
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::new();
    let mut run = PlayedMatch::new(dir.path(), stub.urls());
    run.start();
    run.start_game();
    assert_unsent(&run, &stub);

    run.press("No");
    assert!(!run.has_label("Analytics"));
    assert_eq!(run.telemetry.consent(), Consent::NO);
    run.finish_game();
    assert_unsent(&run, &stub);

    run.frames.exiting();
    drop(run);
    assert_saved(dir.path(), false);
}

/// "Choose for me" shows in the settings sheet at the player's open decision, and pressing it
/// has the session answer that decision: the next view's decision is another one.
#[test]
fn choose_for_me_answers_the_open_decision() {
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::new();
    let mut run = PlayedMatch::new(dir.path(), stub.urls());
    run.start();
    let opening = run.start_game();
    run.press("No");
    run.dispatch(&Action::new(settings::Message::Open));
    run.draw();
    assert!(run.has_label("Choose for me"));

    run.press("Choose for me");
    let Input::Update(next) = run.receive(|input| {
        matches!(input, Input::Update(update) if !matches!(&update.view.status, Status::Deciding { decision } if decision.id == opening))
    }) else {
        unreachable!();
    };
    assert!(!matches!(&next.view.status, Status::Deciding { decision } if decision.id == opening));
    run.draw();
    assert!(!run.has_label("Choose for me"), "pressing closes the sheet");
}

fn event<'a>(events: &'a [Value], name: &str) -> &'a Value {
    let mut matches = events.iter().filter(|event| event["event"] == name);
    let found = matches
        .next()
        .unwrap_or_else(|| panic!("no {name} in {events:?}"));
    assert!(matches.next().is_none(), "{name} was reported twice");
    found
}

#[test]
fn first_match_analytics_yes_sends_the_original_measurements_and_finished_replay() {
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::new();
    let mut run = PlayedMatch::new(dir.path(), stub.urls());
    run.start();
    run.start_game();
    assert_unsent(&run, &stub);

    run.clock.advance(Duration::from_secs(4));
    run.press("Yes");
    assert!(!run.has_label("Analytics"));
    assert_eq!(run.telemetry.consent(), Consent::YES);
    assert!(identity::path(dir.path()).is_file());
    let install = run.telemetry.install_id().unwrap();

    let over = run.finish_game();
    run.telemetry.flush(HANG);
    let requests = stub.take();
    let mut events = Vec::new();
    for request in requests.iter().filter(|request| request.path == "/batch/") {
        assert_eq!(request.method, "POST");
        let batch: Value = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(batch["api_key"], "phc_test");
        events.extend_from_slice(batch["batch"].as_array().unwrap());
    }
    for value in &events {
        assert_eq!(value["distinct_id"], install.as_str());
        let properties = &value["properties"];
        for (key, expected) in [
            ("commit", json!(env!("VELLUM_COMMIT"))),
            ("channel", json!("development")),
            ("adapter_name", json!("Test GPU")),
            ("adapter_backend", json!("vulkan")),
            ("display_width", json!(1600)),
            ("display_height", json!(900)),
            ("tier", json!("baseline")),
            ("$geoip_disable", json!(true)),
        ] {
            assert_eq!(properties[key], expected, "{key} on {}", value["event"]);
        }
        assert!(properties["$ip"].is_null());
        for key in ["platform", "locale", "input_kind"] {
            assert!(properties[key].is_string(), "{key} on {}", value["event"]);
        }
    }
    let started = event(&events, "app_started");
    assert_eq!(started["timestamp"], "2026-01-01T00:00:01.000Z");
    assert!(started["properties"]["first_frame_ms"].is_u64());
    assert_eq!(started["properties"]["last_run_clean"], true);
    let tier = event(&events, "tier_chosen");
    assert_eq!(tier["timestamp"], "2026-01-01T00:00:00.000Z");
    assert_eq!(tier["properties"]["median_ms"], 4.0);
    let calibration = event(&events, "calibration_done");
    assert_eq!(calibration["timestamp"], "2026-01-01T00:00:01.000Z");
    assert_eq!(calibration["properties"]["steps_per_second"], 250_000.0);
    assert_eq!(
        event(&events, "consent_answered")["timestamp"],
        "2026-01-01T00:00:06.000Z"
    );
    let matched = event(&events, "match_started");
    assert_eq!(matched["timestamp"], "2026-01-01T00:00:02.000Z");
    assert_eq!(
        matched["properties"]["decks"],
        json!(["forgetful-fish", "forgetful-fish"])
    );
    let game = matched["properties"]["game"].as_str().unwrap();
    let finished = &event(&events, "game_finished")["properties"];
    assert_eq!(finished["game"], game);
    assert_eq!(finished["turns"], over.view.turn.number);
    assert_eq!(finished["result"], "concession");

    assert_finished_replay(&requests, dir.path(), install.as_str(), game);

    run.frames.exiting();
    drop(run);
    assert_saved(dir.path(), true);
}

fn assert_finished_replay(requests: &[HttpRequest], data: &Path, install: &str, game: &str) {
    let mut replays = requests.iter().filter(|request| request.method == "PUT");
    let replay = replays
        .next()
        .expect("the finished replay reached the Worker");
    assert!(replays.next().is_none());
    assert_eq!(replay.path, format!("/replays/{install}/{game}"));
    assert_eq!(replay.headers["content-type"], "application/gzip");
    let mut unzipped = Vec::new();
    GzDecoder::new(replay.body.as_slice())
        .read_to_end(&mut unzipped)
        .unwrap();
    let saved = data.join("replays").join(format!("{game}.json"));
    assert_eq!(unzipped, std::fs::read(&saved).unwrap());
    let replay = vellum_session::replay::ReplayFile::load(&saved, &vellum_cards::CARDS).unwrap();
    assert_eq!(replay.seed, 1);
    assert!(
        replay
            .log
            .iter()
            .any(|entry| matches!(entry, vellum_session::replay::Entry::Choice(_)))
    );
    assert!(matches!(
        replay.log.last(),
        Some(vellum_session::replay::Entry::Concede)
    ));
}

fn queue_report(run: &mut PlayedMatch, name: &str) {
    let report = run.telemetry.data().join("bugs").join(name);
    std::fs::create_dir_all(&report).unwrap();
    std::fs::write(report.join("report.md"), "# Test report\n").unwrap();
    run.frames.handle(Input::BugSaved(Ok(())));
}

#[test]
fn first_match_analytics_switches_off_keep_only_reports_and_receipts() {
    let dir = tempfile::tempdir().unwrap();
    let stub = Stub::new();
    let mut run = PlayedMatch::new(dir.path(), stub.urls());
    run.start();
    run.start_game();
    run.press("Yes");

    queue_report(&mut run, "20260101-000000-accepted");
    run.telemetry.flush(HANG);
    assert!(
        stub.take()
            .iter()
            .any(|request| request.path == "/bug-reports")
    );
    assert_eq!(vellum_telemetry::receipts(dir.path()).len(), 1);

    stub.retry.store(true, Ordering::Release);
    queue_report(&mut run, "20260101-000001-retry");
    assert!(
        run.telemetry
            .spool(Kind::Envelope, Headers::new(), b"{}".to_vec())
    );
    run.finish_game();
    run.telemetry.flush(HANG);
    let kinds = || -> Vec<_> {
        run.telemetry
            .spool_folder()
            .entries()
            .iter()
            .map(|entry| entry.kind)
            .collect()
    };
    for kind in [Kind::Analytics, Kind::Envelope, Kind::Replay, Kind::Bundle] {
        assert!(kinds().contains(&kind), "no queued {kind:?}");
    }
    run.log_settings(false);
    run.telemetry.flush(HANG);
    assert_eq!(
        run.telemetry
            .spool_folder()
            .entries()
            .iter()
            .map(|entry| entry.kind)
            .collect::<Vec<_>>(),
        [Kind::Bundle],
    );
    assert_eq!(run.telemetry.consent(), Consent::NO);
    assert!(run.telemetry.install_id().is_none());
    assert!(!identity::path(dir.path()).exists());
    assert_eq!(vellum_telemetry::receipts(dir.path()).len(), 1);

    run.frames.exiting();
    drop(run);
    assert_saved(dir.path(), false);
}

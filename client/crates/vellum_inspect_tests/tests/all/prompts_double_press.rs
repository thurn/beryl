//! A press delivered twice. The client drops a second submit of the same choice for the same
//! decision and view revision while the session has not replied, so a prompt must send one
//! command whether its button or card is pressed once, twice in one tick, or ten times in
//! ten ticks. Every prompt purpose (`Purpose`) is played from the lightest recording that
//! shows it, in a desktop and a phone window, with a stub session in place of the recording's
//! replies: it stays silent, except for a prompt that takes several picks, where each reply
//! opens the prompt again at a higher revision, so that every press is a new submit.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::str::FromStr;
use std::sync::OnceLock;

use app_client::command::{Reply, SessionCommand};
use app_client::driver::{Duration, Moment, Page};
use glam::Vec2;
use kit_base::data::profiles::SizeClass;
use kit_frame::frame::{Role, StateBits};
use kit_ui::input::{
    Button, Input as DeviceInput, Modifiers, Pointer, PointerKind, PointerPhase, Size,
};
use serde::Deserialize as _;
use vellum_inspect::pages::page;
use vellum_inspect::recordings;
use vellum_inspect::runner;
use vellum_protocol::ipc::{self, FixtureMessage};
use vellum_protocol::prompt::{ClickReply, Purpose, ShapeBody};
use vellum_protocol::protocol::{Side, Status};
use vellum_protocol::{GameUpdate, Seat};

const WIDE_WINDOW: Size = Size {
    width: 1440.0,
    height: 900.0,
};
const NARROW_WINDOW: Size = Size {
    width: 375.0,
    height: 647.0,
};

/// One tick of a host's clock, in nanoseconds.
const TICK: u64 = 16_000_000;

/// How many presses the successive-ticks trial delivers.
const PRESSES: usize = 10;

/// The most buttons and eligible cards of one prompt that a window presses.
const TARGETS: usize = 4;

/// Purposes that no recording shows yet. A purpose leaves this list when a fixture shows it,
/// and the test fails while a listed purpose has one, so the list only shrinks.
const WITHOUT_RECORDING: &[Purpose] = &[
    Purpose::Proliferate,
    Purpose::CommandZone,
    Purpose::Multikicker,
    Purpose::Learn,
    Purpose::Fabricate,
    Purpose::Splice,
    Purpose::Madness,
    Purpose::Fight,
];

/// Where a purpose is played: the recording, its seat, and the number of the prompt among the
/// recording's decisions (`prompt:<n>`), with the index of its view.
#[derive(Clone, Debug)]
struct Shown {
    recording: String,
    seat: Seat,
    prompt: usize,
    view: usize,
    prompt_view: vellum_protocol::prompt::PromptView,
}

/// The lightest recording for each purpose, a fixture of `data/client/fixtures.json` before a
/// card spec moment.
fn shown() -> &'static BTreeMap<&'static str, Shown> {
    static SHOWN: OnceLock<BTreeMap<&'static str, Shown>> = OnceLock::new();
    SHOWN.get_or_init(|| {
        let fixtures: serde_json::Value = serde_json::from_slice(
            &vellum_test_files::read("data/client/fixtures.json").expect("fixture list"),
        )
        .expect("fixture JSON");
        let listed: BTreeSet<String> = fixtures["fixtures"]
            .as_array()
            .expect("fixtures")
            .iter()
            .filter_map(|fixture| fixture["name"].as_str().map(str::to_owned))
            .collect();
        let per_recording = recordings::prompt_purposes().expect("recordings");
        let mut best: BTreeMap<&'static str, ((bool, usize), _)> = BTreeMap::new();
        for entry in per_recording {
            let cost = (!listed.contains(entry.name.as_str()), entry.weight);
            for purpose in entry.purposes {
                let key = purpose.name();
                if best.get(key).is_none_or(|(held, _)| cost < *held) {
                    best.insert(key, (cost, (entry.name.clone(), entry.seat)));
                }
            }
        }
        let mut by_recording: BTreeMap<(String, Seat), Vec<&'static str>> = BTreeMap::new();
        for (&purpose, (_, recording)) in &best {
            by_recording
                .entry(recording.clone())
                .or_default()
                .push(purpose);
        }
        let mut out = BTreeMap::new();
        for ((name, seat), needed) in by_recording {
            let messages = recordings::find(&name, seat).expect("winning recording");
            let mut view = None::<usize>;
            let mut prompts = 0;
            for (at, message) in messages.iter().enumerate() {
                match message {
                    FixtureMessage::Event { event, payload } if event == ipc::GAME_UPDATE => {
                        let update = GameUpdate::deserialize(payload)
                            .unwrap_or_else(|error| panic!("message {at} is not a view: {error}"));
                        let current_view = view.map_or(0, |v| v + 1);
                        view = Some(current_view);
                        if let Status::Deciding { decision } = &update.view.status {
                            prompts += 1;
                            let purpose = decision.prompt.purpose.name();
                            if needed.contains(&purpose) {
                                out.entry(purpose).or_insert_with(|| Shown {
                                    recording: name.clone(),
                                    seat,
                                    prompt: prompts,
                                    view: current_view,
                                    prompt_view: (*decision.prompt).clone(),
                                });
                            }
                        }
                    }
                    FixtureMessage::Response { command, value, .. } if command == ipc::CLICK => {
                        if let Ok(ClickReply::Open { prompt }) = ClickReply::deserialize(value) {
                            let purpose = prompt.purpose.name();
                            if needed.contains(&purpose)
                                && let Some(current_view) = view
                                && prompts > 0
                            {
                                out.entry(purpose).or_insert_with(|| Shown {
                                    recording: name.clone(),
                                    seat,
                                    prompt: prompts,
                                    view: current_view,
                                    prompt_view: *prompt,
                                });
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        out
    })
}

#[test]
fn every_purpose_is_shown_by_a_recording_or_listed_as_not_yet() {
    let shown = shown();
    for purpose in Purpose::ALL {
        let covered = shown.contains_key(purpose.name());
        let listed = WITHOUT_RECORDING.contains(purpose);
        assert!(
            covered != listed,
            "purpose {:?}: {}",
            purpose.name(),
            if covered {
                "a recording shows it now, so remove it from WITHOUT_RECORDING"
            } else {
                "no recording shows it: add a fixture to data/client/fixtures.json, or list it \
                 in WITHOUT_RECORDING"
            }
        );
    }
}

fn pointer(phase: PointerPhase, position: Vec2) -> app_client::Input {
    app_client::Input::Device(DeviceInput::Pointer(Pointer {
        id: 0,
        kind: PointerKind::Mouse,
        phase,
        position,
        button: Button::Primary,
        wheel: Vec2::ZERO,
        modifiers: Modifiers::default(),
    }))
}

/// What the player sees: every element's role, name and corners.
type Seen = Vec<(Role, String, [Vec2; 4])>;

/// Where two views differ, as the first few entries that do not match, or nothing.
fn differences(left: &Seen, right: &Seen) -> Option<String> {
    if left == right {
        return None;
    }
    let mut text = format!("{} against {} elements:", left.len(), right.len());
    for (a, b) in left.iter().zip(right).filter(|(a, b)| a != b).take(3) {
        let _ = write!(
            text,
            "
  {a:?} against {b:?}"
        );
    }
    Some(text)
}

/// A page opened at `shown`'s prompt with the table at rest, and the clock of the host driving
/// it. The recording's own reply to the prompt is held back.
struct Open {
    page: Page,
    clock: u64,
    prompt: vellum_protocol::prompt::PromptView,
}

fn open(name: &str, class: SizeClass, size: Size, at: &Shown, at_time: Option<u64>) -> (Open, u64) {
    let seen_from = if at.seat == Seat::P0 {
        Side::YOU
    } else {
        Side::OPPONENT
    };
    let mut page = page(name, seen_from, class, size).unwrap_or_else(|why| panic!("{why}"));
    page.set_reply_delay(at.view + 1, Duration::from_millis(600_000));
    let prompt_time = at_time.unwrap_or_else(|| {
        let moment = Moment::from_str(&format!("prompt:{}", at.prompt)).expect("a prompt moment");
        page.time_of(&moment).unwrap_or_else(|why| panic!("{why}"))
    });
    page.seek(&Moment::At(Duration(prompt_time)))
        .unwrap_or_else(|why| panic!("{why}"));
    page.step(Duration::from_millis(300));
    let clock = page.now();
    (
        Open {
            page,
            clock,
            prompt: at.prompt_view.clone(),
        },
        prompt_time,
    )
}

impl Open {
    fn tick(&mut self) -> Seen {
        self.clock += TICK;
        let clock = self.clock;
        let frame = self.page.client_mut().frame(clock);
        frame
            .resolved
            .iter()
            .map(|e| (e.role, frame.name(e.name).to_owned(), e.corners))
            .collect()
    }

    /// The buttons and cards a player can press, with where.
    fn targets(&mut self) -> Vec<(String, Vec2)> {
        let clock = self.clock;
        let frame = self.page.client_mut().frame(clock);
        let mut found = Vec::new();
        for element in &frame.resolved {
            let pressable = element.interactive
                && match element.role {
                    Role::Button => !element.state.has(StateBits::DISABLED),
                    Role::Card => element.state.has(StateBits::ELIGIBLE),
                    _ => false,
                };
            if pressable {
                let corners = element.corners;
                let min = corners.into_iter().reduce(Vec2::min).expect("corners");
                let max = corners.into_iter().reduce(Vec2::max).expect("corners");
                found.push((
                    format!("{:?} {}", element.role, frame.name(element.name)),
                    (min + max) / 2.0,
                ));
            }
        }
        found.truncate(TARGETS);
        found
    }

    fn tap(&mut self, at: Vec2) {
        let client = self.page.client_mut();
        client.handle(pointer(PointerPhase::Down, at));
        client.handle(pointer(PointerPhase::Up, at));
    }

    /// The commands of the kinds a decision's choice is submitted with, drained.
    fn submitted(&mut self) -> usize {
        let client = self.page.client_mut();
        let mut count = 0;
        while let Some(command) = client.next_command() {
            count += usize::from(matches!(
                command,
                SessionCommand::Click(_)
                    | SessionCommand::Cancel(_)
                    | SessionCommand::Undo(_)
                    | SessionCommand::PassOn(_)
            ));
        }
        count
    }

    /// The session reopens the prompt at the next revision, as for one more pick of several.
    fn reopen(&mut self) {
        self.prompt.revision += 1;
        let reply = Reply::Click(Ok(ClickReply::Open {
            prompt: Box::new(self.prompt.clone()),
        }));
        self.page
            .client_mut()
            .handle(app_client::Input::Reply(reply));
    }

    /// Lets every animation finish, then reads the frame.
    ///
    /// The pointer first moves off the press, so that the card it rested on does not keep its
    /// hover preview at a place that depends on how long the pointer stayed there.
    fn settled(&mut self) -> Seen {
        let away = pointer(PointerPhase::Move, Vec2::new(1.0, 1.0));
        self.page.client_mut().handle(away);
        for _ in 0..6 {
            self.clock += 500_000_000;
            self.tick();
        }
        self.tick()
    }
}

#[test]
fn a_press_delivered_twice_or_ten_times_sends_one_command_on_every_prompt() {
    let cases: Vec<_> = shown()
        .iter()
        .flat_map(|(&purpose, at)| {
            [
                (SizeClass::Regular, WIDE_WINDOW),
                (SizeClass::Compact, NARROW_WINDOW),
            ]
            .into_iter()
            .map(move |(class, size)| (purpose, at, class, size))
        })
        .collect();
    let counts = runner::each(&cases, |&(purpose, at, class, size)| {
        let mut played = 0;
        let mut submitting = 0;
        let name = &at.recording;
        let (mut first, prompt_time) = open(name, class, size, at, None);
        // A prompt that takes several picks is meant to be pressed again: each reply opens
        // it at a new revision, and every press after one is a new submit.
        let repeats = matches!(&first.prompt.body, ShapeBody::Pick { most, .. } if *most > 1);
        for (target, point) in first.targets() {
            let context = format!("{purpose} in {name} at {size:?}: {target}");
            let (mut single, _) = open(name, class, size, at, Some(prompt_time));
            single.tap(point);
            let expected = single.submitted();
            // Every trial runs the same number of ticks, so that a looping animation is at
            // the same phase when the frames are compared.
            (0..PRESSES).for_each(|_| _ = single.tick());
            let after_single = single.settled();

            let (mut twice, _) = open(name, class, size, at, Some(prompt_time));
            twice.tap(point);
            twice.tap(point);
            assert_eq!(twice.submitted(), expected, "twice in one tick, {context}");
            (0..PRESSES).for_each(|_| _ = twice.tick());
            // A press that submits nothing is a local toggle, such as the button that
            // swaps the tray for the table: two presses undo each other, by design.
            let submits = expected > 0;
            submitting += usize::from(submits);
            let seen = twice.settled();
            if submits {
                assert_eq!(
                    differences(&seen, &after_single),
                    None,
                    "after twice, {context}"
                );
            }

            let (mut ten, _) = open(name, class, size, at, Some(prompt_time));
            let is_card = target.starts_with("Card");
            let mut sent = 0;
            for _ in 0..PRESSES {
                ten.tap(point);
                let now = ten.submitted();
                sent += now;
                if repeats && is_card && now > 0 {
                    ten.reopen();
                }
                ten.tick();
            }
            if repeats && is_card {
                assert_eq!(sent, expected * PRESSES, "{PRESSES} picks, {context}");
            } else {
                assert_eq!(sent, expected, "{PRESSES} ticks, {context}");
                let seen = ten.settled();
                if submits {
                    assert_eq!(
                        differences(&seen, &after_single),
                        None,
                        "after ten, {context}"
                    );
                }
            }
            played += 1;
        }
        (played, submitting)
    });
    let played: usize = counts.iter().map(|&(p, _)| p).sum();
    let submitting: usize = counts.iter().map(|&(_, s)| s).sum();
    assert!(played > 0, "no prompt had anything to press");
    assert!(
        submitting > 0,
        "no press submitted a choice, so nothing was guarded"
    );
}

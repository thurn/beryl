//! The autoplayer (`vellum_client::autoplay`) repeats a run exactly from its seed, plays seeded
//! games in the desktop and phone windows until they end or a frame check finds a fault, fails
//! a run at the tick a check finds a fault, naming the seed and the tick, fails a run against a
//! session that leaves the game stuck as a soft lock, leaves a failed run's recording where
//! the `client` tools' loader opens it, and starts a run at a card spec moment whose first
//! decision the completer finishes.

use app_client::Input;
use app_client::command::{Reply, SessionCommand};
use app_client::driver::Recording;
use kit_probe::agent::{Fault, Rule};
use kit_ui::input::Size;
use vellum_client::autoplay::{
    Autoplay, COMPACT_WINDOW, Driven, Failure, OPPONENT, RECORDING_NAME, REGULAR_WINDOW, Run,
    HAND_OVER_ACTIONS, SOFT_LOCK, SOFT_LOCK_TICKS, Start, Tick, Verdict, Why,
};
use vellum_client::sync::SyncSession;
use vellum_protocol::SessionError;
use vellum_protocol::prompt::ShapeBody;
use vellum_protocol::protocol::{DecisionId, Status};
use vellum_session::{Progress, Seat};

fn run(seed: u64, seat: Seat, size: Size) -> Run {
    Run {
        seed,
        start: Start::Deck {
            deck: vellum_protocol::RANDOM_DECK.to_owned(),
        },
        seat,
        size,
    }
}

/// What a run did: every action, the game's final position, and how it failed, if it did.
fn outcome(run: &Run) -> (Vec<String>, u64, Option<(u32, Why)>) {
    match Autoplay::new(run.clone()).play() {
        Ok(finished) => (finished.actions, finished.hash, None),
        Err(failure) => (
            failure.actions,
            failure.hash,
            Some((failure.tick, failure.why)),
        ),
    }
}

#[test]
fn one_seed_played_twice_takes_the_same_actions_to_the_same_end() {
    let run = run(11, Seat::P0, REGULAR_WINDOW);
    let (actions, hash, failed) = outcome(&run);
    assert!(
        actions.len() > 100,
        "`{}` ended after {} actions: {failed:?}",
        run.command(),
        actions.len()
    );
    let again = outcome(&run);
    assert!(
        actions == again.0,
        "the second run of `{}` took other actions",
        run.command()
    );
    assert_eq!(hash, again.1, "`{}`", run.command());
    assert_eq!(failed, again.2, "`{}`", run.command());
}

/// Each run plays in both windows and from both seats until the game ends or a frame check
/// finds a fault: the session never refuses what the client sent, and no game stalls.
#[test]
fn seeded_runs_play_in_the_regular_and_compact_windows() {
    for (seed, seat) in [(1, Seat::P0), (2, Seat::P1), (3, Seat::P0)] {
        for size in [REGULAR_WINDOW, COMPACT_WINDOW] {
            let run = run(seed, seat, size);
            if let Err(failure) = Autoplay::new(run.clone()).play() {
                assert!(
                    matches!(failure.why, Why::Faults(_)) && failure.tick > 0,
                    "{failure}"
                );
            }
        }
    }
}

#[test]
fn a_fault_on_the_fifth_tick_fails_the_run_with_its_seed_and_tick() {
    let run = run(4, Seat::P0, REGULAR_WINDOW);
    let mut checked = 0;
    let failure: Box<Failure> = Autoplay::new(run.clone())
        .checking(Box::new(move |_, context| {
            checked += 1;
            if checked < 6 {
                return Vec::new();
            }
            vec![Fault {
                rule: Rule::Overlap,
                elements: Vec::new(),
                at: context.at,
                message: "a planted fault".to_owned(),
            }]
        }))
        .play()
        .expect_err("the planted fault fails the run");
    assert_eq!(failure.tick, 5);
    assert!(matches!(&failure.why, Why::Faults(faults) if faults.len() == 1));
    let printed = failure.to_string();
    assert!(printed.contains("seed 4"), "{printed}");
    assert!(printed.contains("tick 5"), "{printed}");
    assert!(printed.contains(&run.command()), "{printed}");
}

/// Ends a run at tick `.0`, so that a test checks only its first ticks.
struct StopAt(u32);

/// Why `StopAt` ends a run.
const STOPPED: &str = "stopped by the test";

impl Verdict for StopAt {
    fn judge(&mut self, tick: &Tick<'_>) -> Option<String> {
        (tick.number >= self.0).then(|| STOPPED.to_owned())
    }
}

/// Plays `seed` from `seat` on the regular desktop window until tick `stop`, keeping only the
/// on-screen rule so a fault of another rule later in the run does not end it first.
fn assert_on_screen_until(seed: u64, seat: Seat, stop: u32) {
    let run = run(seed, seat, REGULAR_WINDOW);
    let failure = Autoplay::new(run)
        .checking(Box::new(|frame, context| {
            let mut faults = game_probe::agent::check(frame, context);
            faults.retain(|fault| fault.rule == Rule::OnScreen);
            faults
        }))
        .judged_by(Box::new(StopAt(stop)))
        .play()
        .expect_err("the test stops the run");
    assert!(
        matches!(&failure.why, Why::Verdict(why) if why == STOPPED),
        "{failure}"
    );
}

/// Seed 2 opens the game log and hovers a card at tick 417; the inspector stays hidden while
/// the log is open so the game log list remains reachable.
#[test]
fn the_game_log_stays_reachable_when_hovering_a_card() {
    let run = run(2, Seat::P0, REGULAR_WINDOW);
    let failure = Autoplay::new(run)
        .checking(Box::new(|frame, context| {
            let mut faults = game_probe::agent::check(frame, context);
            faults.retain(|fault| fault.rule == Rule::Reachable);
            faults
        }))
        .judged_by(Box::new(StopAt(430)))
        .play()
        .expect_err("the test stops the run");
    assert!(
        matches!(&failure.why, Why::Verdict(why) if why == STOPPED),
        "{failure}"
    );
}

/// After the opening hand is kept, the table still shows the last opening view while the
/// scripts after it wait to play. Seed 26 presses a hand card in that window, and while the
/// click awaited the session's reply, the opening and the desktop hand held below the window
/// under it came back for a frame, so the hand was drawn below the window and slid back up
/// (`game_hud::screens::opening::shown`). A fixture can't hold this state, because it needs a
/// click to await its reply while scripts still wait, so the run is played here.
#[test]
fn the_kept_hand_stays_in_the_window_while_a_click_awaits_its_reply() {
    assert_on_screen_until(26, Seat::P0, 130);
}

/// Pressing Undo after keeping returns the newest view to the turn-0 mulligan while turn-1
/// scripts are still playing, and pressing Keep 7 as soon as the table catches up used to end
/// the opening before the opening screen had shown the hand in its boxes. A fixture can't hold
/// a live Undo and Keep 7 across settling scripts, so these runs are played here.
#[test]
fn the_kept_hand_stays_in_the_window_after_undo() {
    for (seed, stop) in [(28, 200), (14, 215), (20, 875), (53, 335)] {
        assert_on_screen_until(seed, Seat::P0, stop);
    }
}

/// Pressing Keep 7 on the frame a mulligan's deal script finishes used to end the opening before
/// the opening screen had moved the new hand from its hand-away position into the opening's
/// boxes. A fixture can't hold a live Keep 7 on the settling frame, so seed 33 is played here.
#[test]
fn the_kept_hand_stays_in_the_window_on_an_early_keep() {
    assert_on_screen_until(33, Seat::P1, 595);
}

/// A session that plays the real game but never offers the viewer a decision: each view in
/// which the viewer must decide says instead that the game is playing on, so the client shows
/// no prompt and nothing comes after it.
struct NeverOffers(SyncSession);

impl Driven for NeverOffers {
    fn send(&mut self, command: SessionCommand) {
        self.0.send(command);
    }

    fn take(&mut self) -> Vec<Input> {
        let mut inputs = self.0.take();
        for input in &mut inputs {
            if let Input::Update(update) = input
                && matches!(update.view.status, Status::Deciding { .. })
            {
                update.view.status = Status::Playing;
            }
        }
        inputs
    }

    fn progress(&self) -> Option<Progress> {
        self.0.progress()
    }

    fn end(&mut self) {
        Driven::end(&mut self.0);
    }
}

/// A session that sends the game's first views and then never answers a command: no reply and
/// no view.
struct NeverAnswers(SyncSession);

impl Driven for NeverAnswers {
    fn send(&mut self, _: SessionCommand) {}

    fn take(&mut self) -> Vec<Input> {
        self.0.take()
    }

    fn progress(&self) -> Option<Progress> {
        self.0.progress()
    }

    fn end(&mut self) {
        Driven::end(&mut self.0);
    }
}

/// A session that refuses every answer to the first `Order` or `Pick` decision the viewer is
/// given, with a refusal the client tolerates as a late press, so the decision never closes.
struct RefusesOne {
    session: SyncSession,
    refused: Option<DecisionId>,
    /// The refusals to hand the client with the session's next inputs.
    replies: Vec<Input>,
}

impl Driven for RefusesOne {
    fn send(&mut self, command: SessionCommand) {
        let error = SessionError::NotCancellable;
        let reply = match (&command, self.refused) {
            (SessionCommand::Click(request), Some(id)) if request.decision == id => {
                Reply::Click(Err(error))
            }
            (SessionCommand::Choose(request), Some(id)) if request.decision == id => {
                Reply::DecisionAction {
                    decision: id,
                    result: Err(error),
                }
            }
            (
                SessionCommand::Cancel(decision)
                | SessionCommand::Undo(decision)
                | SessionCommand::PassOn(decision),
                Some(id),
            ) if *decision == id => Reply::DecisionAction {
                decision: id,
                result: Err(error),
            },
            _ => return self.session.send(command),
        };
        self.replies.push(Input::Reply(reply));
    }

    fn take(&mut self) -> Vec<Input> {
        let mut inputs = self.session.take();
        for input in &inputs {
            if let Input::Update(update) = input
                && let Status::Deciding { decision } = &update.view.status
                && self.refused.is_none()
                && matches!(
                    decision.prompt.body,
                    ShapeBody::Order { .. } | ShapeBody::Pick { .. }
                )
            {
                self.refused = Some(decision.id);
            }
        }
        inputs.append(&mut self.replies);
        inputs
    }

    fn progress(&self) -> Option<Progress> {
        self.session.progress()
    }

    fn end(&mut self) {
        Driven::end(&mut self.session);
    }
}

fn seated(run: &Run) -> Result<SyncSession, String> {
    let Start::Deck { deck } = &run.start else {
        return Err("these runs deal a deck".to_owned());
    };
    SyncSession::seated(deck, OPPONENT, run.seed, run.seat)
}

/// Plays `run` against `NeverOffers` or `NeverAnswers`, writing its recording in `dir`, and
/// gives its failure.
fn stuck(run: &Run, answers: bool, dir: &std::path::Path) -> Box<Failure> {
    let autoplay = Autoplay::new(run.clone()).recording_to(dir.to_owned());
    let autoplay = if answers {
        autoplay.against(Box::new(|run| {
            seated(run).map(|session| Box::new(NeverOffers(session)) as Box<dyn Driven>)
        }))
    } else {
        autoplay.against(Box::new(|run| {
            seated(run).map(|session| Box::new(NeverAnswers(session)) as Box<dyn Driven>)
        }))
    };
    autoplay.play().expect_err("a stuck game fails the run")
}

fn assert_soft_lock(failure: &Failure, run: &Run) {
    let printed = failure.to_string();
    assert!(
        matches!(&failure.why, Why::Verdict(why) if why.starts_with(SOFT_LOCK)),
        "{printed}"
    );
    // Ticks count from 0, so the 120th stuck tick is tick 119 at the earliest.
    assert!(failure.tick + 1 >= SOFT_LOCK_TICKS, "{printed}");
    assert!(printed.contains(&run.command()), "{printed}");
    let Start::Deck { deck } = &run.start else {
        panic!("these runs deal a deck");
    };
    assert!(printed.contains(&format!("deck {deck}")), "{printed}");
}

#[test]
fn a_session_that_never_offers_a_decision_fails_as_a_soft_lock() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let run = run(5, Seat::P0, REGULAR_WINDOW);
    assert_soft_lock(&stuck(&run, true, dir.path()), &run);
}

#[test]
fn a_session_that_never_answers_fails_as_a_soft_lock() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let run = run(6, Seat::P1, REGULAR_WINDOW);
    assert_soft_lock(&stuck(&run, false, dir.path()), &run);
}

/// A decision the session never lets close is handed to the completer after
/// `HAND_OVER_ACTIONS` random actions, and fails the run once the completer cannot finish it.
#[test]
fn a_decision_the_completer_cannot_finish_fails_the_run() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let run = run(8, Seat::P0, REGULAR_WINDOW);
    let failure = Autoplay::new(run.clone())
        .recording_to(dir.path().to_owned())
        .against(Box::new(|run| {
            seated(run).map(|session| {
                Box::new(RefusesOne {
                    session,
                    refused: None,
                    replies: Vec::new(),
                }) as Box<dyn Driven>
            })
        }))
        .play()
        .expect_err("a decision that never closes fails the run");
    let printed = failure.to_string();
    let Why::Verdict(why) = &failure.why else {
        panic!("{printed}");
    };
    let shape = why.contains("(pick/") || why.contains("(order/");
    assert!(
        why.starts_with(&format!("{SOFT_LOCK}: decision "))
            && why.contains(") is still open after the completer's ")
            && why.contains(" actions")
            && shape,
        "{printed}"
    );
    let hand_over = usize::try_from(HAND_OVER_ACTIONS).expect("a count");
    assert!(failure.actions.len() > hand_over, "{printed}");
}

/// An ordinary game, where every decision closes, never reaches the hand-over's failure.
#[test]
fn an_ordinary_pinned_seed_still_passes() {
    let run = run(11, Seat::P0, REGULAR_WINDOW);
    let (_, _, failed) = outcome(&run);
    assert!(failed.is_none(), "{failed:?}");
}

/// The recording a failed run writes is a pack the `client` tools' loader reads: one recording
/// named `RECORDING_NAME` from the run's seat, with the card records and the views the run
/// reached, and the failure prints its path and the command that opens it.
#[test]
fn a_failed_run_leaves_a_recording_the_client_tools_open() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let run = run(7, Seat::P1, REGULAR_WINDOW);
    let failure = stuck(&run, false, dir.path());
    let printed = failure.to_string();
    let path = failure
        .recording
        .as_ref()
        .expect("the recording is written");
    assert!(path.starts_with(dir.path()), "{printed}");
    assert!(printed.contains(&path.display().to_string()), "{printed}");
    assert!(
        printed.contains("just client info autoplay --seat opponent"),
        "{printed}"
    );
    let recorded = vellum_inspect::pack::load(path).expect("the pack opens");
    assert_eq!(recorded.len(), 1, "{printed}");
    assert_eq!(recorded[0].name, RECORDING_NAME);
    assert_eq!(recorded[0].seat, Seat::P1);
    let recording = Recording(recorded[0].messages.clone().expect("the run was recorded"));
    assert!(recording.card_records().expect("card records").is_some());
    assert!(!recording.views().expect("views").is_empty());
}

/// Phone input can lay out the table while an opponent's spell is flying. The continuity
/// check must use the track that played when the spell left the hand. The game views alone
/// cannot reproduce the input, so run the client through the drag that exposed the fault.
#[test]
fn a_cast_flight_starts_without_a_jump_after_input() {
    let run = run(108, Seat::P0, COMPACT_WINDOW);
    let dir = tempfile::tempdir().expect("a temporary folder");
    let failure = Autoplay::new(run)
        .recording_to(dir.path().to_owned())
        .checking(Box::new(|_, _| Vec::new()))
        .judged_by(Box::new(StopAt(230)))
        .play()
        .expect_err("the test stops the run");
    assert!(
        matches!(&failure.why, Why::Verdict(why) if why == STOPPED),
        "{failure}"
    );
}

#[test]
fn an_unsettled_client_does_not_fail_as_a_soft_lock() {
    use kit_frame::frame::Frame;
    use vellum_client::autoplay::SoftLock;

    let frame = Frame::with_capacity(0, 0, 0);
    let mut lock = SoftLock::default();
    for number in 0..=SOFT_LOCK_TICKS {
        let tick = Tick {
            number,
            frame: &frame,
            pressable: &[],
            view: None,
            waiting: false,
            settled: false,
        };
        assert_eq!(lock.judge(&tick), None, "tick {number}");
    }
}

/// A run can start at a card spec moment rather than dealing a deck: here Ponder's prompt to
/// put the cards it looked at back in any order, from the caster's seat. The run takes only
/// the completer's actions, finishes that decision, and stops once the next view has arrived;
/// its command line names the scenario in place of a deck.
#[test]
fn a_scenario_run_finishes_its_first_decision_with_the_completer() {
    let run = Run {
        seed: 1,
        start: Start::Scenario {
            card: "ponder".to_owned(),
            scenario: "notion-thief-replaces-ponders-draw-0".to_owned(),
        },
        seat: Seat::P0,
        size: REGULAR_WINDOW,
    };
    assert_eq!(
        run.command(),
        "vellum --autoplay 1 --scenario ponder/notion-thief-replaces-ponders-draw-0 --seat 0 \
         --window 1440x900"
    );
    let finished = Autoplay::new(run.clone())
        .play()
        .unwrap_or_else(|failure| panic!("{failure}"));
    let completed = finished
        .completed
        .unwrap_or_else(|| panic!("`{}` finished no decision", run.command()));
    assert!(
        completed.decision.contains("/arrange)"),
        "`{}` finished {}",
        run.command(),
        completed.decision
    );
    // Every action other than a wait came from the completer.
    let pressed = (finished.actions.iter())
        .filter(|action| !action.ends_with(": wait"))
        .count();
    assert_eq!(
        u32::try_from(pressed).unwrap(),
        completed.actions,
        "{:?}",
        finished.actions
    );
}

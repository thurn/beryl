use super::*;
use crate::tip::CHECKING_GRACE_S;

#[test]
fn a_round_blocked_in_listing_yields_at_the_original_deadline_after_restart() {
    let mut machine = TipMachine::with_work(
        "replacement-grace-across-restart",
        OneCheck {
            block_listing: true,
            ..OneCheck::default()
        },
    );
    // The build phase has entered checking before the other family's listing starts.
    Arc::get_mut(&mut machine.threads)
        .unwrap()
        .ctx
        .config
        .repository
        .green = Some("green".to_owned());
    let ctx = machine.threads.ctx.clone();
    let target = machine.git.tip("staging").unwrap();
    let master = machine.git.tip("master").unwrap();
    let (first, tips) = machine.daemon();
    machine.switch.set(Some(first.clone()));
    let mut first_ctx = ctx.clone();
    // The old loop's thread lives on in this test. Give it a clock that will stop moving when
    // the daemon is replaced so only the new loop can reach the deadline.
    let first_clock = Arc::new(FakeClock::new(T0));
    first_ctx.clock = first_clock.clone();
    let cut = turn_on_a_thread(tips.poll_every(Duration::from_millis(10)), first_ctx);
    assert!(until(|| machine.commands.begun() == 1));
    let (handle, _) = first.running_internal(ROUND_VERB).unwrap();
    assert_eq!(*lock(&machine.landing.owner), Some(handle.clone()));

    let state = first
        .verb_folder(&handle)
        .unwrap()
        .join("replacement-grace.json");
    let candidate = |commit: &Commit| TipCandidate {
        commit: commit.clone(),
        retry_on_new_tip: false,
        fallback: None,
    };
    let replace = |expected: &Commit, by: &Commit| {
        machine.git.set_not_ancestor(by, &master);
        machine.git.set_tip("staging", by.clone());
        assert!(
            machine
                .hub
                .update_tip_candidate(&TipCandidateUpdate {
                    superseding: false,
                    expected: Some(candidate(expected)),
                    replacement: candidate(by),
                })
                .unwrap()
        );
    };
    let wait_for_deadline = |by: &Commit, deadline: Timestamp| {
        assert!(until(|| {
            let expected = serde_json::json!({"by": by, "deadline": deadline});
            fs::read(&state)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                .is_some_and(|saved| saved == expected)
        }));
    };

    let replaced = Commit::new("cccc000").unwrap();
    replace(&target, &replaced);
    wait_for_deadline(&replaced, T0.plus_seconds(CHECKING_GRACE_S));
    first_clock.advance(CHECKING_GRACE_S - 1.0);

    let newer = Commit::new("dddd000").unwrap();
    replace(&replaced, &newer);
    let deadline = T0.plus_seconds(2.0 * CHECKING_GRACE_S - 1.0);
    wait_for_deadline(&newer, deadline);
    // The new replacement gets its own grace. Restart after the first deadline has passed.
    first_clock.advance(2.0);
    machine.clock.set(T0.plus_seconds(CHECKING_GRACE_S + 1.0));
    assert_eq!(machine.switch.stops.load(Ordering::SeqCst), 0);
    machine.switch.set(None);
    drop(first);

    let (second, tips) = machine.daemon();
    assert_eq!(second.running_internal(ROUND_VERB).unwrap().0, handle);
    machine.switch.set(Some(second.clone()));
    assert!(!second.steps().by_handle(&handle).unwrap().stop_requested());
    machine.clock.set(deadline);
    let stopping = turn_on_a_thread(tips.poll_every(Duration::from_millis(10)), ctx.clone());
    assert!(until(|| machine.switch.stops.load(Ordering::SeqCst) > 0));
    machine.commands.finish_all();
    let (tips, turn) = stopping.join().unwrap();
    assert_eq!(
        turn.unwrap(),
        Some((target, TipOutcome::Superseded { by: newer.clone() }))
    );
    assert!(lock(&machine.landing.owner).is_none());
    assert_eq!(machine.threads.work.runs.load(Ordering::SeqCst), 0);

    let checking = turn_on_a_thread(tips, ctx);
    assert!(until(|| machine.commands.begun() == 2));
    machine.commands.finish_all();
    assert!(until(|| machine.commands.begun() == 3));
    machine.commands.finish_all();
    let (_, turn) = checking.join().unwrap();
    assert_eq!(turn.unwrap(), Some((newer, TipOutcome::Verified)));
    assert_eq!(machine.threads.started.load(Ordering::SeqCst), 2);
    let _ = cut.join();
}

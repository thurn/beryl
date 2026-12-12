use super::*;

fn names(count: usize) -> Vec<CheckName> {
    (0..count)
        .map(|i| CheckName::new(format!("unit:t{i:05}")).unwrap())
        .collect()
}

fn costing(names: &[CheckName], each: f64) -> TipCosts {
    TipCosts {
        claim_seconds: 60.0,
        costs: names.iter().map(|n| (n.to_string(), each)).collect(),
    }
}

fn sizes(batches: &[Vec<CheckName>]) -> Vec<usize> {
    batches.iter().map(Vec::len).collect()
}

/// A kernel change made tip verification launch the program behind 9,153 interface checks
/// 183 times, one launch per 50 checks, although one launch runs them all in seconds.
#[test]
fn nine_thousand_checks_of_ten_milliseconds_are_one_or_two_claims() {
    let names = names(9_000);
    let batches = cut(&names, &costing(&names, 0.01));
    assert!(batches.len() <= 2, "{:?}", sizes(&batches));
    assert_eq!(batches.concat(), names);
}

#[test]
fn checks_of_thirty_seconds_are_claimed_two_at_a_time() {
    let names = names(7);
    assert_eq!(sizes(&cut(&names, &costing(&names, 30.0))), [2, 2, 2, 1]);
}

#[test]
fn a_check_with_no_cost_counts_as_the_family_median() {
    let names = names(6);
    let mut costs = costing(&names[..3], 20.0);
    costs.costs.insert(names[1].to_string(), 10.0);
    // The median of 20, 10 and 20 is 20, so the three unmeasured checks cost 20 each.
    assert_eq!(sizes(&cut(&names, &costs)), [4, 2]);
}

#[test]
fn a_family_nobody_measured_starts_at_fifty_and_doubles() {
    let names = names(400);
    assert_eq!(
        sizes(&cut(&names, &TipCosts::unmeasured(60.0))),
        [50, 100, 200, 50]
    );
    assert!(cut(&[], &TipCosts::unmeasured(60.0)).is_empty());
}

fn round(wall_s: f64, listing_s: f64) -> TipRound {
    TipRound {
        commit: Commit::new("abcd").unwrap(),
        machine: MachineId::new("m-1").unwrap(),
        at: Timestamp::EPOCH,
        wall_s,
        ran: 10,
        cached: 5,
        checks_s: wall_s - listing_s,
        listing_s,
        listing_alone_s: None,
        sleep_s: None,
        building_s: 0.0,
        waiting_s: 0.0,
        budget: None,
        decisions: Vec::new(),
        spans: Vec::new(),
    }
}

/// A round at b363ee27d: 3.4 minutes of `list` commands in a 19.8-minute round whose parts, run
/// at once, added up to 26.2 minutes. Summed, listing was 13% and filed a ticket; what
/// counts is the listing nothing else ran beside.
#[test]
fn only_listing_with_nothing_else_running_files() {
    let observed = TipRound {
        checks_s: 612.0,
        listing_s: 204.0,
        building_s: 672.0,
        waiting_s: 84.0,
        ..round(1188.0, 0.0)
    };
    let mut overlapped = TipRound {
        listing_alone_s: Some(30.0),
        ..observed.clone()
    };
    assert_eq!(overlapped.overhead(), None);
    assert!(
        overlapped
            .summary()
            .contains("3.4 listing (0.5 with nothing else running)"),
        "{}",
        overlapped.summary()
    );
    overlapped.listing_alone_s = Some(180.0);
    let (part, share) = overlapped.overhead().unwrap();
    assert_eq!(part, Overhead::Listing);
    assert!((share - 180.0 / 1188.0).abs() < 1e-9, "{share}");
    // A record from a daemon that did not measure it keeps the summed rule.
    assert_eq!(observed.overhead().unwrap().0, Overhead::Listing);
}

#[test]
fn host_sleep_is_reported_separately_from_overhead() {
    let suspended = TipRound {
        wall_s: 3_600.0,
        sleep_s: Some(3_300.0),
        listing_alone_s: Some(0.0),
        ..round(300.0, 0.0)
    };

    assert!(suspended.other_s().abs() < f64::EPSILON);
    assert_eq!(suspended.overhead(), None);
    assert!(suspended.summary().contains("55.0 asleep, 60.0 in all"));
}

#[test]
fn a_round_with_much_overhead_names_its_largest_part() {
    let (part, share) = round(600.0, 180.0).overhead().unwrap();
    assert_eq!(part, Overhead::Listing);
    assert!((share - 0.3).abs() < 1e-9, "{share}");
    // Ten percent or less files nothing, nor does a short round.
    assert_eq!(round(600.0, 60.0).overhead(), None);
    assert_eq!(round(100.0, 90.0).overhead(), None);
}

/// A round at 08c542cb6 waited 26% of its time for cores while three landings held them
/// in the higher `land` class, and filed a ticket asking to cut that wait.
#[test]
fn waiting_for_cores_never_files_a_ticket() {
    let mut waited = round(600.0, 10.0);
    waited.waiting_s = 300.0;
    waited.checks_s = 290.0;
    assert_eq!(waited.overhead(), None);
    assert!(waited.summary().contains("5.0 waiting for cores"));
    // That round's own figures: its listing and Ignite's own work still come to 26%.
    let observed = TipRound {
        checks_s: 36.0,
        listing_s: 24.0,
        building_s: 42.0,
        waiting_s: 42.0,
        ..round(162.0, 0.0)
    };
    let (part, share) = observed.overhead().unwrap();
    assert_eq!(part, Overhead::Listing);
    assert!((share - 24.0 / 162.0).abs() < 1e-9, "{share}");
}

#[test]
fn a_culprit_search_says_how_it_ended() {
    assert_eq!(
        CulpritSearch::Bisected { runs: 1 }.words(),
        "found by running the check at earlier commits (1 run)"
    );
    let ended = CulpritSearch::EndedEarly {
        runs: 10,
        candidates: 40,
        why: "it reached its limit of 10 runs".to_owned(),
    };
    let json = serde_json::to_string(&ended).unwrap();
    assert!(json.contains(r#""kind":"ended_early""#), "{json}");
    assert_eq!(serde_json::from_str::<CulpritSearch>(&json).unwrap(), ended);
}

#[test]
fn the_summary_names_the_budget_and_when_master_moved() {
    let mut round = round(600.0, 60.0);
    assert!(!round.summary().contains("budget"));
    round.budget = Some(RoundBudget {
        seconds: 300.0,
        rate: 39.5,
        forced: 1,
        forced_billions: 2.0,
        within: 40,
        within_billions: 9_000.0,
        after: 1_200,
        after_billions: 200_000.0,
        master_s: Some(270.0),
        ..RoundBudget::default()
    });
    let summary = round.summary();
    assert!(
        summary.ends_with(
            "budget 300 s at 39.5 billion/s = 11,850 billion: 40 checks within (9,000 \
             billion), 1 forced (2 billion), 1200 after (200,000 billion); master moved \
             after 4.5 minutes"
        ),
        "{summary}"
    );
    // A record from before the budget still reads.
    let old: TipRound = serde_json::from_str(
        r#"{"commit":"abcd","machine":"m-1","at":"1970-01-01T00:00:00Z","wall_s":1.0,
            "ran":0,"cached":0,"checks_s":0.0,"listing_s":0.0,"building_s":0.0,
            "waiting_s":0.0}"#,
    )
    .unwrap();
    assert_eq!(old.budget, None);
}

fn span(family: &str, phase: SpanPhase, start_s: f64, end_s: f64) -> FamilySpan {
    FamilySpan {
        family: family.to_owned(),
        phase,
        start_s,
        end_s,
    }
}

/// Overlapping batches and gaps under a second merge within one family and phase; a gap of a
/// second, another phase or another family stays apart.
#[test]
fn close_spans_of_one_family_and_phase_merge() {
    use SpanPhase::{ChecksBefore, Waiting};
    let merged = merge_spans(vec![
        span("unit", ChecksBefore, 30.0, 40.0),
        span("lint", ChecksBefore, 10.5, 12.0),
        span("unit", ChecksBefore, 10.0, 20.0),
        span("unit", Waiting, 9.0, 10.0),
        span("unit", ChecksBefore, 15.0, 25.0),
        span("unit", ChecksBefore, 25.9, 29.0),
        span("unit", Waiting, 29.0, 30.0),
    ]);
    assert_eq!(
        merged,
        [
            span("lint", ChecksBefore, 10.5, 12.0),
            span("unit", Waiting, 9.0, 10.0),
            span("unit", ChecksBefore, 10.0, 29.0),
            span("unit", Waiting, 29.0, 30.0),
            span("unit", ChecksBefore, 30.0, 40.0),
        ]
    );
}

/// A family with more than 64 separate spans keeps 64, the last extended to the end of the
/// rest; another family keeps its own.
#[test]
fn a_family_keeps_at_most_sixty_four_spans() {
    let mut spans: Vec<FamilySpan> = (0..100)
        .map(|i| {
            let start = f64::from(i) * 10.0;
            span("unit", SpanPhase::ChecksBefore, start, start + 5.0)
        })
        .collect();
    spans.push(span("lint", SpanPhase::Listing, 0.0, 1.0));
    let merged = merge_spans(spans);
    let unit: Vec<_> = merged.iter().filter(|s| s.family == "unit").collect();
    assert_eq!(unit.len(), SPANS_PER_FAMILY);
    assert_eq!(
        unit[62],
        &span("unit", SpanPhase::ChecksBefore, 620.0, 625.0)
    );
    assert_eq!(
        unit[63],
        &span("unit", SpanPhase::ChecksBefore, 630.0, 995.0)
    );
    assert_eq!(merged.iter().filter(|s| s.family == "lint").count(), 1);
}

/// Phases go over the wire in lower case, and a round without spans sends none.
#[test]
fn spans_serialise_in_lower_case_and_are_left_out_when_empty() {
    let json = serde_json::to_value(span("unit", SpanPhase::ChecksBefore, 1.0, 2.0)).unwrap();
    assert_eq!(json["phase"], "checksbefore");
    assert_eq!(
        SpanPhase::parse("checksbefore"),
        Some(SpanPhase::ChecksBefore)
    );
    let round = serde_json::to_value(round(10.0, 0.0)).unwrap();
    assert!(round.get("spans").is_none(), "{round}");
}

/// `select` leaves out of `gate::plan` the checks that cannot be chosen; the split must be the
/// one the whole list gives, over budgets from none to more than every check costs.
#[test]
fn leaving_out_checks_that_cannot_be_chosen_keeps_the_split() {
    use crate::budget::Budget;
    use crate::gate::{GateCheck, History};
    use crate::score::{AreaRecord, Cost};
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = |n: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % n
    };
    let start = Timestamp::parse("2026-12-10T12:00:00Z").unwrap();
    let areas = vec!["a".to_owned(), "b".to_owned()];
    for round in 0..40 {
        let count = 50 + next(300) as usize;
        let names: Vec<CheckName> = (0..count)
            .map(|i| CheckName::new(format!("f{}:c{i:04}", next(4))).unwrap())
            .collect();
        let scored: Vec<GateCheck> = names
            .iter()
            .map(|name| {
                let runs = next(60);
                let failures = next(runs + 1) / 3;
                let area = |runs: u64, failures: u64| AreaRecord {
                    runs: u32::try_from(runs).unwrap(),
                    failures: u32::try_from(failures).unwrap(),
                };
                let median = next(4) as f64 * next(200) as f64;
                let history = (next(5) > 0).then(|| History {
                    areas: [
                        ("a".to_owned(), area(runs, failures)),
                        ("c".to_owned(), area(9, 2)),
                    ]
                    .into_iter()
                    .collect(),
                    median_cost: Cost::Billions(median),
                });
                let ago = next(40_000);
                GateCheck {
                    check: name.clone(),
                    always: next(40) == 0,
                    edited: false,
                    inputs_changed: false,
                    digest_changed: false,
                    cached: false,
                    history,
                    family_rate: 0.01 * next(5) as f64,
                    family_median_cost: Cost::Billions(30.0),
                    family_startup: Cost::Billions(next(3) as f64 * 40.0),
                    needs: Vec::new(),
                    group: (next(30) == 0).then_some(format!("g{}", next(3))),
                    regression: None,
                    held: next(25) == 0,
                    last_result: (next(4) > 0).then_some(start.plus_seconds(-(ago as f64))),
                }
            })
            .collect();
        let to_run: Vec<ToRun<'_>> = names
            .iter()
            .map(|check| ToRun {
                check,
                portable: next(2) == 0,
                eligible: next(20) > 0,
                carried: next(50) == 0,
            })
            .collect();
        let recheck: Vec<&CheckName> = names.iter().take(next(3) as usize).collect();
        let budget = Budget {
            threshold: 0.0,
            seconds: f64::from(round) * 25.0,
            rate: 1.0,
        };
        let whole = select::select_with(
            &to_run, &recheck, &areas, &scored, &budget, start, STALE_S, false,
        );
        let narrow = select::select_with(
            &to_run, &recheck, &areas, &scored, &budget, start, STALE_S, true,
        );
        assert_eq!(narrow.after, whole.after, "round {round}");
        assert_eq!(narrow.budget.within, whole.budget.within);
        assert_eq!(narrow.budget.stale, whole.budget.stale);
        assert_eq!(narrow.budget.after, whole.budget.after);
        assert_eq!(narrow.budget.unrun, whole.budget.unrun);
        assert!((narrow.budget.after_billions - whole.budget.after_billions).abs() < 1e-6);
        assert!((narrow.portable_billions - whole.portable_billions).abs() < 1e-6);
    }
}

use super::*;

/// The Tips page shows the newest release candidate on the private listener: a verdict per
/// platform with the checks that failed, and the release build's size.
#[test]
fn tips_show_each_platforms_verdict_for_the_newest_candidate() {
    use ignite_core::config::Os;
    use ignite_core::protocol::hub::{
        CandidateOutcome, CandidateSize, CandidateSizeFile, CandidateSizeReport, CandidateVerdict,
    };
    let conn = seeded();
    assert!(!render(&conn, "/tips", true).1.contains("Release candidate"));
    let verdict =
        |commit: &str, platform: Os, outcome: CandidateOutcome, at: &str| CandidateVerdict {
            commit: commit.parse().unwrap(),
            platform,
            outcome,
            failing: if outcome == CandidateOutcome::Fail {
                vec!["unit:broken".parse().unwrap()]
            } else {
                Vec::new()
            },
            skipped_flaky: Vec::new(),
            missing: Vec::new(),
            machine: "m-j".parse().unwrap(),
            started: None,
            at: at.parse().unwrap(),
        };
    let older = verdict(
        "5555555555",
        Os::Macos,
        CandidateOutcome::Fail,
        "2026-11-16T10:00:00Z",
    );
    hub::candidates::record(&conn, &older).unwrap();
    let mac = verdict(
        "6666666666",
        Os::Macos,
        CandidateOutcome::Pass,
        "2026-11-17T10:00:00Z",
    );
    let windows = verdict(
        "6666666666",
        Os::Windows,
        CandidateOutcome::Fail,
        "2026-11-17T11:00:00Z",
    );
    hub::candidates::record(&conn, &mac).unwrap();
    hub::candidates::record(&conn, &windows).unwrap();
    let size = CandidateSize {
        commit: "6666666666".parse().unwrap(),
        platform: Os::Macos,
        report: CandidateSizeReport {
            files: vec![
                CandidateSizeFile {
                    path: "game.dylib".to_owned(),
                    raw: 30_000_000,
                    compressed: 12_000_000,
                    group: None,
                },
                CandidateSizeFile {
                    path: "cards.tsv".to_owned(),
                    raw: 1_500_000,
                    compressed: 500_000,
                    group: Some("base".to_owned()),
                },
            ],
        },
    };
    assert!(hub::candidates::record_size(&conn, &size).unwrap());

    let (status, body) = render(&conn, "/tips", true);
    assert_eq!(status, 200);
    assert!(body.contains("Release candidate"), "{body}");
    assert!(body.contains("666666666"), "{body}");
    assert!(!body.contains("555555555"), "{body}");
    assert!(body.contains("macos"), "{body}");
    assert!(body.contains("windows"), "{body}");
    assert!(body.contains("unit:broken"), "{body}");
    assert!(body.contains("31.5 MB raw, 12.5 MB compressed"), "{body}");
    // The public listener's page leaves it out.
    assert!(!page(&conn, "/tips").contains("Release candidate"));
}

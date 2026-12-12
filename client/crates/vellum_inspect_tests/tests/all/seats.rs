//! The interface checks leave a recording out of a profile's windows when it seats more
//! players than that profile's table layout handles, as they would if a profile's `seats`
//! were lowered.

use kit_base::data::profiles::{FILES, Profiles, SizeClass, Touch};
use vellum_inspect::locale::Locale;
use vellum_inspect::pages::{self, Windows};
use vellum_inspect::{data, recordings, runner};
use vellum_protocol::Seat;

#[test]
fn a_profile_seating_too_few_players_leaves_a_fixture_out() {
    assert_eq!(recordings::seats("commander-pod-3", Seat::P0), 3);
    assert_eq!(recordings::seats("verbs-zones", Seat::P0), 2);

    // Every profile seats six, so the three-seat fixture plays in the regular-size windows,
    // whose shorter side is 500 points or more, as well as in the phone windows, in English
    // and in a pseudo-locale.
    let pod = runner::tests("commander-pod-3", Windows::All).unwrap();
    assert!(
        pod.iter()
            .any(|test| test.size.width.min(test.size.height) >= 500.0)
    );
    assert!(
        pod.iter()
            .any(|test| test.size.width.min(test.size.height) < 500.0)
    );
    assert!(
        !runner::tests_in_locale("commander-pod-3", Windows::All, Locale::Doubled)
            .unwrap()
            .is_empty()
    );
    assert!(
        !runner::tests("verbs-zones", Windows::All)
            .unwrap()
            .is_empty()
    );

    // With the regular-size profile lowered to two seats, the fixture leaves its windows and
    // keeps the others.
    let directory = data::directory();
    let texts: Vec<(&str, String)> = FILES
        .iter()
        .map(|&file| {
            let text = std::fs::read_to_string(directory.join(file)).unwrap();
            let text = if file.ends_with("desktop.json") {
                assert!(text.contains("\"seats\": 6,"));
                text.replacen("\"seats\": 6,", "\"seats\": 2,", 1)
            } else {
                text
            };
            (file, text)
        })
        .collect();
    let files: Vec<(&str, &str)> = texts.iter().map(|(f, t)| (*f, t.as_str())).collect();
    let card = data::load(&directory).unwrap().card;
    let lowered = Profiles::parse(&files, card)
        .unwrap()
        .with_touch(Touch::TestWindows);
    let regular = lowered.for_size_class(SizeClass::Regular);
    let every = Windows::All.windows();
    let seated = pages::seating(&every, 3, None, &lowered);
    assert!(!seated.is_empty());
    assert!(
        regular
            .test_windows()
            .all(|window| !seated.contains(&window))
    );
    assert_eq!(pages::seating(&every, 2, None, &lowered), every);
}

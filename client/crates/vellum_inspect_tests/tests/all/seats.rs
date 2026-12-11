//! The interface checks leave a recording out of a profile's windows when it seats more
//! players than that profile's table layout handles, and put it back once the profile's
//! `seats` is raised.

use kit_base::data::profiles::{FILES, Profiles, SizeClass, Touch};
use vellum_inspect::locale::Locale;
use vellum_inspect::pages::{self, Windows};
use vellum_inspect::{data, recordings, runner};
use vellum_protocol::Seat;

#[test]
fn a_profile_seating_too_few_players_leaves_a_fixture_out() {
    assert_eq!(recordings::seats("commander-pod-3", Seat::P0), 3);
    assert_eq!(recordings::seats("verbs-zones", Seat::P0), 2);

    // The desktop profile seats two and the phone profiles seat six, so the three-seat
    // fixture plays only in the phone windows, whose shorter side is under 500 points, in
    // English and in a pseudo-locale.
    let pod = runner::tests("commander-pod-3", Windows::All).unwrap();
    assert!(!pod.is_empty());
    assert!(
        pod.iter()
            .all(|test| test.size.width.min(test.size.height) < 500.0)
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

    // With the regular-size profile raised to six seats as well, the fixture plays in its
    // windows too.
    let directory = data::directory();
    let texts: Vec<(&str, String)> = FILES
        .iter()
        .map(|&file| {
            let text = std::fs::read_to_string(directory.join(file)).unwrap();
            let text = if file.ends_with("desktop.json") {
                assert!(text.contains("\"seats\": 2,"));
                text.replacen("\"seats\": 2,", "\"seats\": 6,", 1)
            } else {
                text
            };
            (file, text)
        })
        .collect();
    let files: Vec<(&str, &str)> = texts.iter().map(|(f, t)| (*f, t.as_str())).collect();
    let card = data::load(&directory).unwrap().card;
    let raised = Profiles::parse(&files, card)
        .unwrap()
        .with_touch(Touch::TestWindows);
    let regular = raised.for_size_class(SizeClass::Regular);
    let every = Windows::All.windows();
    let seated = pages::seating(&every, 3, None, &raised);
    assert!(
        regular
            .test_windows()
            .all(|window| seated.contains(&window))
    );
    assert_eq!(pages::seating(&every, 2, None, &raised), every);
}

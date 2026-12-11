//! `just client test` and the interface test runner behind it (docs/vellum-3d.md, "Test speed").

use app_client::driver::Page;
use kit_base::data::profiles::SizeClass;
use kit_ui::input::{Insets, Size};
use serde_json::Value;
use vellum_inspect::cli::{Options, Ran, Spec, main};
use vellum_inspect::faults::PATH_VARIABLE;
use vellum_inspect::pages::{self, Windows};
use vellum_inspect::runner::{self, Limits, Outcome, Test};
use vellum_protocol::protocol::Side;

fn run(line: &[&str]) -> Ran {
    let args: Vec<String> = line.iter().map(|&arg| arg.to_owned()).collect();
    main(&args)
}

#[test]
fn one_test_runs_and_closes_with_one_line() {
    let ran = run(&["test", "client:verbs-zones/you/1600x900"]);
    assert_eq!(ran.code, 0, "{}{}", ran.stdout, ran.stderr);
    let mut lines = ran.stdout.lines();
    assert_eq!(
        lines.next(),
        Some("just client test client:verbs-zones/you/1600x900")
    );
    let rest: Vec<&str> = lines.collect();
    let judged = rest[rest.len() - 3];
    assert!(
        judged.starts_with("judged,") && judged.contains("on-screen "),
        "{judged}"
    );
    let closing = rest[rest.len() - 2];
    assert!(closing.starts_with("1 test, 0 failed"), "{closing}");
    assert!(
        rest[rest.len() - 1].contains("a listed fault"),
        "{}",
        rest[rest.len() - 1]
    );

    let ran = run(&["test", "verbs-zones/you/1600x900", "--json"]);
    let value: Value = serde_json::from_str(&ran.stdout).expect("JSON");
    assert_eq!(value["tests"], 1);
    assert!(value["frames"].as_u64().unwrap_or(0) > 0, "{value}");
}

/// Every test of a recording is in the window matrix from each seat, and each test's name,
/// given to `tree`, shows that test's recording from its seat in its window.
#[test]
fn a_tests_name_opens_its_recording_in_tree() {
    let tests =
        runner::tests("verbs-zones/", Windows::Class(SizeClass::Regular)).expect("the pack opens");
    let names: Vec<String> = tests.iter().map(Test::name).collect();
    assert_eq!(
        names,
        [
            "client:verbs-zones/you/1440x900",
            "client:verbs-zones/you/1600x900@2",
            "client:verbs-zones/you/1920x1080",
            "client:verbs-zones/you/2560x1080",
            "client:verbs-zones/you/5120x1440",
            "client:verbs-zones/you/1920x1080@1.25",
            "client:verbs-zones/you/1920x1080@1.5",
            "client:verbs-zones/you/1180x820@2",
            "client:verbs-zones/you/1024x640",
            "client:verbs-zones/you/1728x1117@2",
            "client:verbs-zones/opponent/1440x900",
            "client:verbs-zones/opponent/1600x900@2",
            "client:verbs-zones/opponent/1920x1080",
            "client:verbs-zones/opponent/2560x1080",
            "client:verbs-zones/opponent/5120x1440",
            "client:verbs-zones/opponent/1920x1080@1.25",
            "client:verbs-zones/opponent/1920x1080@1.5",
            "client:verbs-zones/opponent/1180x820@2",
            "client:verbs-zones/opponent/1024x640",
            "client:verbs-zones/opponent/1728x1117@2",
        ]
    );
    let ran = run(&[
        "tree",
        "client:verbs-zones/opponent/2560x1080",
        "--at",
        "0ms",
    ]);
    assert_eq!(ran.code, 0, "{}", ran.stderr);
    let command = ran.stdout.lines().next().unwrap_or_default();
    assert!(
        command.starts_with("just client tree verbs-zones --seat opponent --size 2560x1080"),
        "{command}"
    );
}

/// The default run plays desktop, landscape tablet and phone windows for each recorded seat.
/// The phone-only run plays the compact windows.
#[test]
fn the_window_matrix_includes_tablets_in_the_regular_size_class() {
    let names = |windows| -> Vec<String> {
        let tests = runner::tests("pay-default/", windows).expect("the pack opens");
        tests.iter().map(Test::name).collect()
    };
    let sizes = [
        "1440x900",
        "1600x900@2",
        "1920x1080",
        "2560x1080",
        "5120x1440",
        "1920x1080@1.25",
        "1920x1080@1.5",
        "1180x820@2",
        "1024x640",
        "1728x1117@2",
        "852x393@3",
        "667x375@2",
        "393x759",
        "375x647",
        "430x932",
    ];
    let every: Vec<String> = ["you", "opponent"]
        .iter()
        .flat_map(|seat| sizes.map(|size| format!("client:pay-default/{seat}/{size}")))
        .collect();
    assert_eq!(names(Windows::All), every);
    let is_compact = |name: &String| sizes[10..].iter().any(|size| name.ends_with(size));
    let regular: Vec<String> = every.iter().filter(|n| !is_compact(n)).cloned().collect();
    let compact: Vec<String> = every.iter().filter(|n| is_compact(n)).cloned().collect();
    assert_eq!(names(Windows::Class(SizeClass::Regular)), regular);
    assert_eq!(names(Windows::Class(SizeClass::Compact)), compact);
}

#[test]
fn the_explicit_profile_plays_only_fixtures_in_its_own_window() {
    let listed = run(&["test", "--profile", "landscape", "--list"]);
    assert_eq!(listed.code, 0, "{}", listed.stderr);
    let names: Vec<_> = listed.stdout.lines().collect();
    assert!(names.contains(&"client:pay-default/you/667x375@2"));
    let fixtures: Value = serde_json::from_str(
        &vellum_test_files::read_to_string("data/client/fixtures.json").expect("fixture list"),
    )
    .expect("fixture JSON");
    let fixtures = fixtures["fixtures"].as_array().expect("fixtures");
    assert!(names.iter().all(|name| {
        let (recording, window) = name.rsplit_once('/').expect("test window");
        let (recording, _) = recording.rsplit_once('/').expect("test seat");
        ["852x393@3", "667x375@2"].contains(&window)
            && fixtures
                .iter()
                .any(|fixture| fixture["name"].as_str() == recording.strip_prefix("client:"))
    }));

    let args = ["tree", "pay-default", "--at", "prompt:1"];
    let normal = run(&[&args[..], &["--layout", "phone", "--size", "759x393"]].concat());
    let preview = run(&[&args[..], &["--profile", "landscape"]].concat());
    assert_eq!(normal.code, 0, "{}", normal.stderr);
    assert_eq!(preview.code, 0, "{}", preview.stderr);
    let (command, tree) = preview
        .stdout
        .split_once('\n')
        .expect("tree and its command");
    assert!(command.contains("--size 852x393"));
    assert!(command.contains("--profile landscape"));
    assert_ne!(tree, normal.stdout.split_once('\n').expect("normal tree").1);
    let size = Size {
        width: 759.0,
        height: 393.0,
    };
    assert_eq!(
        crate::test_data::data().profiles.for_size(size).name,
        "landscape"
    );
}

/// A phone test plays in the phone layout with the fixed phone safe area, and `tree` and
/// `check`, given the test's name, open the same layout and insets: the client draws what the
/// test checked, and a fault is reported against the same safe area.
#[test]
fn a_compact_tests_name_opens_the_same_profile_and_insets_in_test_tree_and_check() {
    let name = "client:pay-default/you/375x647";
    let size = Size {
        width: 375.0,
        height: 647.0,
    };
    let test = Test {
        profile: None,
        recording: "pay-default".to_owned(),
        seat: Side::YOU,
        size,
        scale: 1.0,
        locale: vellum_inspect::locale::Locale::English,
        font_scale: app_client::settings::FontScale::Normal,
    };
    assert_eq!(test.name(), name);
    let insets = pages::safe_area(SizeClass::Compact);
    assert!(insets.top > 0.0 && insets.bottom > 0.0, "{insets:?}");
    for command in ["tree", "check"] {
        let spec = Spec {
            recording: true,
            ..Spec::default()
        };
        let options = Options::parse(command, &[name.to_owned()], spec).expect("a test's name");
        assert_eq!(
            (
                options.name(),
                options.seat,
                options.size_class,
                options.size
            ),
            ("pay-default", Side::YOU, SizeClass::Compact, size)
        );
    }
    // The insets reach the client: the test's page lays out differently from the same page with
    // none, and `tree` prints the test's page.
    let tested = test.page().expect("the page opens").tree();
    let recording = pages::recording("pay-default", Side::YOU).expect("the recording");
    let bare = Page::new(crate::test_data::data(), recording.into(), Side::YOU, size)
        .expect("the page opens")
        .tree();
    assert_ne!(tested, bare, "the safe area changed nothing on the phone");
    let inset = Page::new(
        crate::test_data::data(),
        pages::recording("pay-default", Side::YOU)
            .expect("the recording")
            .into(),
        Side::YOU,
        size,
    )
    .expect("the page opens")
    .with_safe_area(pages::safe_area(SizeClass::Compact))
    .tree();
    assert_eq!(tested, inset);
    let ran = run(&["tree", name]);
    assert_eq!(ran.code, 0, "{}", ran.stderr);
    let command = ran.stdout.lines().next().unwrap_or_default();
    assert_eq!(
        command,
        "just client tree pay-default --seat you --layout phone --size 375x647"
    );
    // A desktop test's name still opens the desktop layout with no safe area.
    let options = Options::parse(
        "check",
        &["client:pay-default/you/1440x900".to_owned()],
        Spec {
            recording: true,
            ..Spec::default()
        },
    )
    .expect("a test's name");
    assert_eq!(options.size_class, SizeClass::Regular);
    assert_eq!(pages::safe_area(options.size_class), Insets::default());
}

/// `--phone-only` plays only the phone windows, names each fault by the phone test that
/// reproduces it, and never writes the list of allowed faults.
#[test]
fn the_compact_matrix_never_updates_the_fault_list() {
    let ran = run(&["test", "pay-default/", "--phone-only", "--json"]);
    assert!(ran.code <= 1, "{}{}", ran.stdout, ran.stderr);
    let value: Value = serde_json::from_str(&ran.stdout).expect("JSON");
    assert_eq!(value["tests"], 10, "{value}");
    assert_eq!(
        value["command"],
        "just client test pay-default/ --phone-only --json"
    );
    for fault in value["faults"].as_array().expect("faults") {
        let test = fault["test"].as_str().unwrap_or_default();
        assert!(
            ["852x393", "667x375", "393x759", "375x647", "430x932"]
                .iter()
                .any(|size| test
                    .rsplit('/')
                    .next()
                    .is_some_and(|window| window.split('@').next() == Some(*size))),
            "{fault}"
        );
    }
    let ran = run(&["test", "pay-default/", "--phone-only", "--update"]);
    assert_eq!(ran.code, 2, "{}", ran.stdout);
    assert!(ran.stderr.contains("--phone-only"), "{}", ran.stderr);
}

#[test]
fn a_prefix_no_test_has_exits_2_and_names_the_nearest_recordings() {
    let ran = run(&["test", "client:verbs-zonez"]);
    assert_eq!(ran.code, 2, "{}", ran.stdout);
    assert!(ran.stderr.contains("verbs-zones"), "{}", ran.stderr);
    assert!(
        ran.stderr
            .contains("client:<recording>/<seat>/<width>x<height>"),
        "{}",
        ran.stderr
    );
}

#[test]
fn a_panic_in_a_test_is_its_error() {
    let caught = runner::caught(|| -> u32 { panic!("an object has no slot") });
    assert_eq!(
        caught,
        Err("the client panicked: an object has no slot".to_owned())
    );
    let each = runner::each(&[1, 2, 3], |&n| runner::caught(|| 10 / (n - 2)));
    assert_eq!(each[0], Ok(-10));
    assert!(each[1].is_err());
    assert_eq!(each[2], Ok(10));
}

#[test]
fn a_panic_that_escapes_each_keeps_its_message() {
    let escaped = runner::caught(|| {
        runner::each(&[1, 2, 3], |&n| {
            assert_ne!(n, 2, "the second item is bad");
            n
        })
    });
    let why = escaped.expect_err("each panics");
    assert!(why.contains("item 1 of 3"), "{why}");
    assert!(why.contains("the second item is bad"), "{why}");
}

fn outcome(recording: &str, frames: usize) -> Outcome {
    Outcome {
        test: Test {
            profile: None,
            recording: recording.to_owned(),
            seat: Side::YOU,
            size: Size {
                width: 1600.0,
                height: 900.0,
            },
            scale: 1.0,
            locale: vellum_inspect::locale::Locale::English,
            font_scale: app_client::settings::FontScale::Normal,
        },
        faults: Vec::new(),
        frames,
        visibility_only_frames: 0,
        judged: kit_probe::agent::Judged::default(),
        error: None,
        seconds: 0.0,
    }
}

#[test]
fn the_frame_limits_name_what_is_over_them() {
    let limits = Limits {
        median_audit_frames: 20,
        most_audit_frames: 50,
    };
    let mut long_flight = outcome("a", 100);
    long_flight.visibility_only_frames = 90;
    let outcomes = [long_flight, outcome("b", 30), outcome("c", 60)];
    let over = limits.over(&outcomes, true);
    assert_eq!(over.len(), 2, "{over:?}");
    assert!(
        over[0].contains("median recorded fixture test evaluates 30 audit frames"),
        "{over:?}"
    );
    assert!(
        over[1].starts_with("client:c/you/1600x900 evaluates 60 audit frames"),
        "{over:?}"
    );
    // A prefix's tests are held to the most, not the median.
    assert_eq!(limits.over(&outcomes, false).len(), 1);
    assert!(limits.over(&outcomes[..1], true).is_empty());
}

#[test]
fn the_median_frame_limit_leaves_out_card_spec_moments() {
    // Card scenarios add spec moments without running The client's lanes, so they must not move
    // the median that every the client push is held to.
    let limits = Limits {
        median_audit_frames: 20,
        most_audit_frames: 500,
    };
    let fixtures = [outcome("a", 10), outcome("b", 20), outcome("c", 20)];
    let moments = (0..10).map(|n| outcome(&format!("card/moment-{n}"), 400));
    let outcomes: Vec<Outcome> = fixtures.into_iter().chain(moments).collect();
    assert_eq!(runner::fixture_median(&outcomes), Some(20));
    assert!(limits.over(&outcomes, true).is_empty());
}

#[test]
fn the_frame_limit_runner_counts_the_frames_the_full_audit_evaluates() {
    use app_client::driver::Mode;

    let windows = Windows::Class(SizeClass::Regular);
    let tests: Vec<Test> = ["verbs-zones/you/1440x900", "screen/start/you/1440x900"]
        .iter()
        .flat_map(|prefix| runner::tests(prefix, windows).expect("the pack opens"))
        .collect();
    assert_eq!(tests.len(), 2);
    let audit = runner::run(&tests, Mode::AtCheckTimes);
    let counts = runner::frame_counts(&tests);
    for (full, scheduled) in audit.iter().zip(&counts) {
        assert_eq!(full.test, scheduled.test);
        assert!(full.error.is_none(), "{:?}", full.error);
        assert!(scheduled.error.is_none(), "{:?}", scheduled.error);
        assert!(full.frames > 0, "{}", full.test.name());
        assert_eq!(full.frames, scheduled.frames, "{}", full.test.name());
        assert_eq!(
            full.visibility_only_frames,
            scheduled.visibility_only_frames,
            "{}",
            full.test.name()
        );
    }
    assert_eq!(counts.len(), tests.len());
}

/// The verdict the run log gets for `name` when `client test` runs it against its entry in the
/// list of allowed faults with `allowed` `rule` faults besides (none when `allowed` is `None`),
/// and the exit status.
fn logged_verdict(name: &str, rule: &str, allowed: Option<usize>, label: &str) -> (String, i32) {
    let dir = std::env::temp_dir().join(format!("vellum-results-{}-{label}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a directory");
    let list = dir.join("test-faults.json");
    let listed = vellum_inspect::faults::Listed::read().expect("the list of allowed faults");
    let mut entry =
        serde_json::to_value(listed.tests.get(name).cloned().unwrap_or_default()).expect("JSON");
    if let Some(n) = allowed {
        entry[rule] = n.into();
    }
    let tests = serde_json::json!({ name: entry });
    std::fs::write(&list, serde_json::json!({ "tests": tests }).to_string()).expect("a list");
    let results = dir.join("results.jsonl");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_client"))
        .args(["test", name])
        .env(PATH_VARIABLE, &list)
        .env("VELLUM_CHECK_RESULTS", &results)
        .output()
        .expect("client runs")
        .status
        .code()
        .unwrap_or(-1);
    let text = std::fs::read_to_string(&results).expect("the run log");
    let _ = std::fs::remove_dir_all(&dir);
    let lines: Vec<Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).expect("JSON"))
        .collect();
    assert_eq!(lines.len(), 1, "{text}");
    assert_eq!(lines[0]["check"], name);
    (
        lines[0]["outcome"].as_str().unwrap_or_default().to_owned(),
        status,
    )
}

/// The run log's verdict is the one the exit status gives: a test whose faults match their
/// allowance passes, as does a stale count. The allowance starts from the test's entry in
/// the list of allowed faults, so a fault listed there today does not decide the verdict;
/// `faults.rs` covers the new and excess counts on made-up outcomes.
#[test]
fn the_run_log_agrees_with_the_allowance_comparison() {
    let name = "client:verbs-piles/you/1440x900";
    assert_eq!(
        logged_verdict(name, "step-shown", None, "same"),
        ("pass".into(), 0)
    );
    assert_eq!(
        logged_verdict(name, "step-shown", Some(1), "stale"),
        ("pass".into(), 0)
    );
}

/// The desktop matrix plays a window at the Retina scale, named with `@2` after its size, and
/// `tree` and `check`, given that name, open the page at the same scale: what the client lays
/// out and the faults it is checked for are those of the desktop app on a Retina Mac.
#[test]
fn a_retina_tests_name_opens_the_same_scale_in_test_tree_and_check() {
    let tests =
        runner::tests("pay-default/you/", Windows::Class(SizeClass::Regular)).expect("the tests");
    let scaled: Vec<&Test> = tests.iter().filter(|test| test.scale > 1.0).collect();
    assert_eq!(scaled.len(), 5, "{tests:?}");
    for (test, (expected, expected_scale)) in scaled.into_iter().zip([
        ("client:pay-default/you/1600x900@2", 2.0_f32),
        ("client:pay-default/you/1920x1080@1.25", 1.25_f32),
        ("client:pay-default/you/1920x1080@1.5", 1.5_f32),
        ("client:pay-default/you/1180x820@2", 2.0_f32),
        ("client:pay-default/you/1728x1117@2", 2.0_f32),
    ]) {
        assert_eq!(test.scale.to_bits(), expected_scale.to_bits());
        let name = test.name();
        assert_eq!(name, expected);
        let page = test.page().expect("the page opens");
        assert_eq!(page.scale().to_bits(), expected_scale.to_bits());
        for command in ["tree", "check"] {
            let spec = Spec {
                recording: true,
                ..Spec::default()
            };
            let options =
                Options::parse(command, std::slice::from_ref(&name), spec).expect("a test's name");
            assert_eq!(
                (options.name(), options.size, options.scale),
                ("pay-default", test.size, expected_scale)
            );
        }
    }
}

#[test]
fn pseudo_locale_variants_list_narrow_windows_and_open_in_tree() {
    for locale in ["doubled", "japanese"] {
        let listed = run(&["test", "verbs-zones/", "--locale", locale, "--list"]);
        assert_eq!(listed.code, 0, "{}", listed.stderr);
        let names: Vec<_> = listed.stdout.lines().collect();
        assert_eq!(
            names,
            [
                format!("client:verbs-zones/you/1440x900/{locale}"),
                format!("client:verbs-zones/you/375x647/{locale}"),
                format!("client:verbs-zones/opponent/1440x900/{locale}"),
                format!("client:verbs-zones/opponent/375x647/{locale}"),
            ]
        );
        let tree = run(&["tree", names[0], "--at", "0ms"]);
        assert_eq!(tree.code, 0, "{}", tree.stderr);
        let command = tree.stdout.lines().next().unwrap_or_default();
        assert!(
            command.contains(&format!("--locale {locale}")),
            "expected --locale {locale} in {command}"
        );
    }
}

#[test]
fn replay_audit_rejects_missing_characters_even_when_the_stub_supplies_an_atlas_cell() {
    use std::sync::Arc;

    use kit_probe::agent::Rule;
    use vellum_inspect::locale::Locale;

    let incomplete_font = include_bytes!("../../../kit_text/tests/fonts/TestScript.ttf");
    let mut page = Page::in_window_with_words_and_font(
        vellum_inspect::data::checkout().unwrap(),
        pages::recording("verbs-zones", Side::YOU).unwrap().into(),
        Side::YOU,
        pages::Window {
            size: Size {
                width: 375.0,
                height: 647.0,
            },
            ..pages::Window::default()
        },
        Locale::Japanese.words(),
        Some(Arc::new(incomplete_font.to_vec())),
    )
    .unwrap();
    // An inspection before the audit may already have filled the stub atlas for this glyph.
    page.frame();
    let checked = page.check_all(app_client::driver::Mode::AtCheckTimes);
    assert!(
        checked.faults.iter().any(|fault| {
            fault.rule == Rule::Drawn && fault.message.contains("glyph 0 (missing character)")
        }),
        "{:?}",
        checked.faults
    );
}
/// A batch of tests from several recordings and locales plays in one run, and a name no test has
/// is a usage error that names it.
#[test]
fn a_tests_file_plays_the_named_tests_across_recordings_and_locales() {
    let names = [
        "client:verbs-zones/you/1440x900",
        "pay-default/you/1440x900",
        "verbs-zones/you/1440x900/doubled",
        "verbs-zones/opponent/375x647/japanese",
    ];
    let dir = std::env::temp_dir().join(format!("tests-file-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("directory");
    let file = dir.join("names.txt");
    std::fs::write(&file, format!("\n  {}  \n\n", names.join("\n"))).expect("file");
    let path = file.to_str().expect("path");

    let listed = run(&["test", "--tests-file", path, "--list"]);
    assert_eq!(listed.code, 0, "{}", listed.stderr);
    assert_eq!(
        listed.stdout.lines().collect::<Vec<_>>(),
        [
            "client:verbs-zones/you/1440x900",
            "client:pay-default/you/1440x900",
            "client:verbs-zones/you/1440x900/doubled",
            "client:verbs-zones/opponent/375x647/japanese",
        ]
    );

    let ran = run(&["test", "--tests-file", path, "--json"]);
    let value: Value = serde_json::from_str(&ran.stdout).expect("JSON");
    assert_eq!(value["tests"], 4, "{}{}", ran.stdout, ran.stderr);

    std::fs::write(
        &file,
        "verbs-zones/you/1440x900\nverbs-zonez/you/1440x900\n",
    )
    .expect("file");
    let unknown = run(&["test", "--tests-file", path]);
    assert_eq!(unknown.code, 2, "{}", unknown.stdout);
    assert!(
        unknown.stderr.contains("client:verbs-zonez/you/1440x900")
            && !unknown.stderr.contains("  client:verbs-zones/you/1440x900"),
        "{}",
        unknown.stderr
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_tests_file_updates_only_the_listed_tests_in_the_fault_list() {
    let dir = std::env::temp_dir().join(format!("tests-file-update-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("directory");
    let faults_file = dir.join("test-faults.json");
    let listed_test = "client:pay-default/you/1440x900";
    let unrelated_test = "client:verbs-zones/you/1440x900";
    std::fs::write(
        &faults_file,
        serde_json::json!({
            "tests": {
                listed_test: { "overlap": 2 },
                unrelated_test: { "overlap": 5 }
            }
        })
        .to_string(),
    )
    .expect("faults file");

    let tests_file = dir.join("names.txt");
    std::fs::write(&tests_file, format!("{listed_test}\n")).expect("tests file");

    let output = std::process::Command::new(env!("CARGO_BIN_EXE_client"))
        .args([
            "test",
            "--tests-file",
            tests_file.to_str().expect("path"),
            "--update",
            "--json",
        ])
        .env(PATH_VARIABLE, &faults_file)
        .output()
        .expect("client runs");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}{stderr}");
    let value: Value = serde_json::from_str(&stdout).expect("JSON");
    assert_eq!(value["tests"], 1, "{stdout}");

    let updated = vellum_inspect::faults::Listed::read_from(&faults_file).expect("updated list");
    assert!(
        !updated.tests.contains_key(listed_test),
        "listed test should be removed when its faults drop to zero: {:?}",
        updated.tests
    );
    assert_eq!(
        updated
            .tests
            .get(unrelated_test)
            .and_then(|rules| rules.get("overlap"))
            .copied(),
        Some(5),
        "unrelated entry must stay untouched: {:?}",
        updated.tests
    );

    let raise_output = std::process::Command::new(env!("CARGO_BIN_EXE_client"))
        .args([
            "test",
            "--tests-file",
            tests_file.to_str().expect("path"),
            "--update",
            "--raise",
            "--json",
        ])
        .env(PATH_VARIABLE, &faults_file)
        .output()
        .expect("client runs");
    assert!(
        raise_output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&raise_output.stdout),
        String::from_utf8_lossy(&raise_output.stderr)
    );

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_tests_file_does_not_go_with_the_other_ways_to_choose_tests() {
    for extra in [
        &["verbs-zones/"][..],
        &["--all"],
        &["--phone-only"],
        &["--profile", "phone"],
        &["--frame-limits"],
        &["--locale", "doubled"],
        &["--font-scale", "150"],
    ] {
        let mut line = vec!["test", "--tests-file", "-"];
        line.extend_from_slice(extra);
        let ran = run(&line);
        assert_eq!(ran.code, 2, "{extra:?}: {}{}", ran.stdout, ran.stderr);
        assert!(ran.stderr.contains("--tests-file"), "{}", ran.stderr);
    }
}

#[test]
fn font_scale_variant_names_and_minimum_text_size_use_drawn_size() {
    use app_client::settings::FontScale;
    use kit_base::data::profiles::Checks;
    use kit_base::geometry::Insets;
    use kit_probe::agent::{Context, Rule, checks};
    use kit_probe::story::Player;

    let test = Test {
        profile: None,
        recording: "pay-default".to_owned(),
        seat: Side::YOU,
        size: Size {
            width: 375.0,
            height: 647.0,
        },
        scale: 1.0,
        locale: vellum_inspect::locale::Locale::English,
        font_scale: FontScale::Percent150,
    };
    assert_eq!(test.name(), "client:pay-default/you/375x647/@150");

    let spec = Spec {
        recording: true,
        ..Spec::default()
    };
    let parsed = vellum_inspect::cli::options::Options::parse("check", &[test.name()], spec)
        .expect("font-scale test name parses");
    assert_eq!(parsed.font_scale, FontScale::Percent150);
    assert_eq!(parsed.recording.as_deref(), Some("pay-default"));

    let mut label = kit_ui::element::text("Small");
    label.style.text.size = 8.0;
    let window = pages::Window {
        size: Size {
            width: 375.0,
            height: 647.0,
        },
        scale: 1.0,
        safe_area: Insets::default(),
        size_class: Some(SizeClass::Compact),
    };
    let data = vellum_inspect::data::checkout().unwrap();
    let context = Context {
        size_class: SizeClass::Compact,
        audit: data.audit,
        checks: Checks {
            target_points: 40.0,
            text_points: Some(11.0),
        },
        size: window.size,
        safe_area: Insets::default(),
        at: 0,
    };

    let mut normal = Player::from_element_with_font_scale(label.clone(), window, data.clone(), 1.0);
    let faults_100 = checks::minimum_sizes(normal.frame(), &context);
    assert!(
        faults_100.iter().any(|f| f.rule == Rule::MinimumSizes),
        "8pt text at 100% must fail 11pt minimum: {faults_100:?}"
    );

    let mut scaled = Player::from_element_with_font_scale(label, window, data, 1.5);
    let faults_150 = checks::minimum_sizes(scaled.frame(), &context);
    assert!(
        faults_150.is_empty(),
        "8pt text at 150% (12pt drawn) must pass 11pt minimum: {faults_150:?}"
    );
}

/// `tree --records` on an order prompt used to panic with a subtraction overflow, because an
/// ability-role element in the prompt's tray has an id below the stack abilities' range.
#[test]
fn records_of_an_order_prompt_do_not_panic() {
    for name in [
        "order-long",
        "choice-trigger-order",
        "upkeep-tabernacle-order",
    ] {
        let ran = run(&["tree", name, "--at", "end", "--records"]);
        assert_eq!(ran.code, 0, "{name}: {}{}", ran.stdout, ran.stderr);
    }
}

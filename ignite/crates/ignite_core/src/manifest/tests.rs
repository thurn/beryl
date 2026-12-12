use super::*;

const RUST: &str = r#"
[family.rust]
kind = "regression"
adapter = "nextest"
platforms = "any"
needs = ["rust-tests"]
inputs = ["crate-closure", "rust/.config/nextest.toml"]

[product.rust-tests]
build = "cargo nextest run --no-run {packages}"
dir = "rust"
inputs = ["crate-closure"]
outputs = ["rust/target"]
"#;

const SHOTS: &str = r#"
[family.shots]
kind = "regression"
adapter = "jsonl"
platforms = ["macos"]
needs = ["cli", "ui-deps"]
resources = ["browser-pages"]
list = "node ui/scripts/capture.mjs --list"
run = "node ui/scripts/capture.mjs {checks}"
inputs = ["ui/src/**", "ui/shots.json", "crate:game_cli"]

[product.cli]
build = "cargo build -p game_cli"
inputs = ["crate:game_cli"]
outputs = ["rust/target"]

[product.ui-deps]
build = "npm ci"
dir = "ui"
inputs = ["ui/package-lock.json"]
outputs = ["ui/node_modules"]
"#;

fn files(list: &[(&str, &str)]) -> Vec<(PathBuf, String)> {
    list.iter()
        .map(|(p, t)| (PathBuf::from(p), (*t).to_owned()))
        .collect()
}

#[test]
fn parses_the_document_examples() {
    let manifest = Manifest::from_files(&files(&[
        ("checks/rust.toml", RUST),
        ("checks/ui.toml", SHOTS),
    ]))
    .unwrap();
    let rust = &manifest.families["rust"];
    assert_eq!(rust.group, "rust");
    assert!(rust.family.platforms.is_any());
    assert_eq!(rust.family.inputs[0], InputPattern::CrateClosure);
    let shots = &manifest.families["shots"].family;
    assert_eq!(shots.platforms, Platforms::Each(vec![Os::Macos]));
    assert_eq!(shots.inputs[2], InputPattern::Crate("game_cli".to_owned()));
    assert_eq!(manifest.products["rust-tests"].outputs, ["rust/target"]);
}

#[test]
fn list_needs_names_declared_products_only() {
    let text = |list_needs: &str| {
        format!(
            "[family.f]\nkind = \"regression\"\nadapter = \"jsonl\"\nplatforms = \"any\"\n\
                 list_needs = {list_needs}\nlist = \"l\"\nrun = \"r\"\ninputs = [\"x\"]\n\
                 [product.a]\nbuild = \"b\"\ninputs = [\"x\"]\noutputs = [\"o\"]\n"
        )
    };
    let load = |t: String| Manifest::from_files(&[("f.toml".into(), t)]);
    assert!(load(text("[\"a\"]")).is_ok());
    assert_eq!(
        load(text("[\"zzz\"]")).unwrap_err().key,
        "family.f.list_needs[0]"
    );
}

#[test]
fn a_missing_product_names_the_file_and_key() {
    let error = Manifest::from_files(&files(&[(
        "checks/rust.toml",
        &RUST[..RUST.find("[product").unwrap()],
    )]))
    .unwrap_err();
    assert_eq!(error.key, "family.rust.needs[0]");
    assert_eq!(error.file, PathBuf::from("checks/rust.toml"));
}

#[test]
fn a_duplicate_family_names_both_files() {
    let error = Manifest::from_files(&files(&[("checks/a.toml", RUST), ("checks/b.toml", RUST)]))
        .unwrap_err();
    assert_eq!(error.file, PathBuf::from("checks/b.toml"));
    assert_eq!(error.key, "family.rust");
    assert!(error.message.contains("checks/a.toml"));
}

#[test]
fn field_errors_name_the_key() {
    let text = SHOTS.replace("list = \"node ui/scripts/capture.mjs --list\"\n", "");
    let error = Manifest::from_files(&files(&[("checks/ui.toml", &text)])).unwrap_err();
    assert_eq!(
        error.to_string(),
        "checks/ui.toml: family.shots.list: is required for the jsonl adapter"
    );
    let text = RUST.replace("platforms = \"any\"", "platforms = \"anywhere\"");
    let error = Manifest::from_files(&files(&[("checks/rust.toml", &text)])).unwrap_err();
    assert!(error.message.contains("platforms"), "{error}");
    let text = RUST.replace("kind = ", "knid = ");
    assert!(Manifest::from_files(&files(&[("checks/rust.toml", &text)])).is_err());
}

#[test]
fn unknown_manifest_keys_are_reported_but_not_refused() {
    let text = RUST.replace("platforms = \"any\"", "platforms = \"any\"\nfuture = 1");
    let (manifest, unknown) =
        Manifest::from_files_with_unknown(&files(&[("checks/rust.toml", &text)])).unwrap();
    assert_eq!(
        manifest,
        Manifest::from_files(&files(&[("checks/rust.toml", RUST)])).unwrap()
    );
    assert_eq!(unknown, ["checks/rust.toml: family.rust.future"]);
}

#[test]
fn only_an_exploration_family_has_a_next_command() {
    let explore = SHOTS
        .replace("kind = \"regression\"", "kind = \"exploration\"")
        .replace(
            "[family.shots]\n",
            "[family.shots]\nnext = \"node seeds.mjs\"\n",
        );
    let manifest = Manifest::from_files(&files(&[("checks/ui.toml", &explore)])).unwrap();
    let shots = &manifest.families["shots"].family;
    assert_eq!(shots.next.as_deref(), Some("node seeds.mjs"));
    let text = SHOTS.replace("kind = \"regression\"", "kind = \"exploration\"");
    let error = Manifest::from_files(&files(&[("checks/ui.toml", &text)])).unwrap_err();
    assert_eq!(error.key, "family.shots.next");
    let text = SHOTS.replace(
        "[family.shots]\n",
        "[family.shots]\nnext = \"node seeds.mjs\"\n",
    );
    let error = Manifest::from_files(&files(&[("checks/ui.toml", &text)])).unwrap_err();
    assert_eq!(error.key, "family.shots.next");
}

#[test]
fn package_inputs_belong_to_their_package_alone() {
    let text = RUST.replace(
        "\n[product.rust-tests]",
        "[family.rust.package_inputs]\ncore = [\"data/cards/**\", \"crate:extra\"]\n\n\
             [product.rust-tests]",
    );
    let manifest = Manifest::from_files(&files(&[("checks/rust.toml", &text)])).unwrap();
    let rust = &manifest.families["rust"].family;
    assert_eq!(
        rust.package_patterns(Some("core")),
        [
            InputPattern::Path("data/cards/**".to_owned()),
            InputPattern::Crate("extra".to_owned())
        ]
    );
    assert!(rust.package_patterns(Some("other")).is_empty());
    assert!(rust.package_patterns(None).is_empty());
    let without = Manifest::from_files(&files(&[("checks/rust.toml", RUST)])).unwrap();
    assert!(without.families["rust"].family.package_inputs.is_empty());
}

#[test]
fn package_inputs_refuse_an_empty_list_and_crate_closure() {
    for (list, message) in [
        ("[]", "must name"),
        ("[\"crate-closure\"]", "belongs in the family's inputs"),
    ] {
        let text = RUST.replace(
            "\n[product.rust-tests]",
            &format!("[family.rust.package_inputs]\ncore = {list}\n\n[product.rust-tests]"),
        );
        let error = Manifest::from_files(&files(&[("checks/rust.toml", &text)])).unwrap_err();
        assert_eq!(error.key, "family.rust.package_inputs.core");
        assert!(error.message.contains(message), "{error}");
    }
}

#[test]
fn digest_inputs_are_read_and_refuse_crate_closure() {
    let declare = |list: &str| {
        RUST.replace(
            "\n[product.rust-tests]",
            &format!("digest_inputs = {list}\n\n[product.rust-tests]"),
        )
    };
    let text = declare("[\"data/pins.json\"]");
    let manifest = Manifest::from_files(&files(&[("checks/rust.toml", &text)])).unwrap();
    assert_eq!(
        manifest.families["rust"].family.digest_inputs,
        [InputPattern::Path("data/pins.json".to_owned())]
    );
    let text = declare("[\"crate-closure\"]");
    let error = Manifest::from_files(&files(&[("checks/rust.toml", &text)])).unwrap_err();
    assert_eq!(error.key, "family.rust.digest_inputs");
}

#[test]
fn input_patterns_round_trip() {
    for text in ["crate-closure", "crate:core", "crate-lib:core", "ui/src/**"] {
        let pattern = InputPattern::from(text.to_owned());
        assert_eq!(String::from(pattern), text);
    }
    assert_eq!(
        InputPattern::from("crate-lib:core".to_owned()),
        InputPattern::CrateLib("core".to_owned())
    );
}

/// `RUST` with one more family, `rust-slow`, that may name a covering family.
fn covered(covered_by: &str) -> Vec<(PathBuf, String)> {
    let slow = RUST
        .split("\n[product.rust-tests]")
        .next()
        .unwrap()
        .replace("[family.rust]", "[family.rust-slow]");
    let text = format!("{RUST}\n{slow}{covered_by}\n");
    files(&[("checks/rust.toml", &text)])
}

#[test]
fn covered_by_names_the_family_that_covers_another() {
    let (manifest, unknown) =
        Manifest::from_files_with_unknown(&covered("covered_by = \"rust\"")).unwrap();
    assert_eq!(manifest.covered_by["rust-slow"], "rust");
    assert_eq!(manifest.covered_by.len(), 1);
    assert!(unknown.is_empty(), "{unknown:?}");
}

#[test]
fn covered_by_refuses_an_unknown_family_and_a_cycle() {
    let error = Manifest::from_files(&covered("covered_by = \"nothing\"")).unwrap_err();
    assert_eq!(error.key, "family.rust-slow.covered_by");
    assert!(error.message.contains("no family named"), "{error}");

    let error = Manifest::from_files(&covered("covered_by = \"rust-slow\"")).unwrap_err();
    assert!(error.message.contains("covers itself"), "{error}");

    // A chain back to the start is refused too: rust covered by rust-slow, covered by rust.
    let mut cycle = covered("covered_by = \"rust\"");
    cycle[0].1 = cycle[0].1.replacen(
        "[family.rust]\n",
        "[family.rust]\ncovered_by = \"rust-slow\"\n",
        1,
    );
    let error = Manifest::from_files(&cycle).unwrap_err();
    assert!(error.message.contains("covers itself"), "{error}");
}

#[test]
fn always_when_narrows_the_always_set_to_changes_it_names() {
    let lint = RUST.replacen(
        "needs = [\"rust-tests\"]\n",
        "needs = [\"rust-tests\"]\nalways = true\nalways_when = [\"rust/viewer/**\"]\n",
        1,
    );
    let (manifest, unknown) =
        Manifest::from_files_with_unknown(&files(&[("checks/rust.toml", &lint)])).unwrap();
    assert!(unknown.is_empty(), "{unknown:?}");
    let family = &manifest.families["rust"].family;
    let changed = |paths: &[&str]| paths.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>();
    assert!(family.always_for(&changed(&["rust/viewer/src/main.rs"])));
    assert!(family.always_for(&changed(&["rust/game/a.rs", "rust/viewer/Cargo.toml"])));
    assert!(!family.always_for(&changed(&["rust/game/a.rs"])));

    // Without `always_when`, `always` holds for every change, and without `always`, for none.
    let plain = Manifest::from_files(&files(&[("checks/rust.toml", RUST)])).unwrap();
    let plain = &plain.families["rust"].family;
    assert!(!plain.always_for(&changed(&["rust/viewer/src/main.rs"])));
    let mut always = plain.clone();
    always.always = true;
    assert!(always.always_for(&changed(&["rust/game/a.rs"])));
}

#[test]
fn gate_inputs_force_only_the_checks_whose_name_prefix_they_are_keyed_by() {
    let family = RUST.replacen(
        "needs = [\"rust-tests\"]\n",
        "needs = [\"rust-tests\"]\ngate_inputs = { \"rust:a::relink\" = [\"rust/Cargo.toml\"] }\n",
        1,
    );
    let manifest = Manifest::from_files(&files(&[("checks/rust.toml", &family)])).unwrap();
    let family = &manifest.families["rust"].family;
    let changed = |paths: &[&str]| paths.iter().map(|p| (*p).to_owned()).collect::<Vec<_>>();
    let touched = |check: &str, paths: &[&str]| {
        family
            .touched_gate_inputs(&changed(paths))
            .iter()
            .any(|prefix| check.starts_with(prefix))
    };
    // Both parameterized variants of the keyed test are forced when the listed path changes.
    assert!(touched("rust:a::relink[dev]", &["rust/Cargo.toml"]));
    assert!(touched("rust:a::relink[test]", &["rust/Cargo.toml"]));
    // An unrelated change, or an unrelated check, keeps its normal score.
    assert!(!touched("rust:a::relink[dev]", &["rust/src/lib.rs"]));
    assert!(!touched("rust:a::other", &["rust/Cargo.toml"]));
}

#[test]
fn builds_marks_a_family_whose_checks_fail_when_the_code_does_not_compile() {
    let plain = Manifest::from_files(&files(&[("checks/rust.toml", RUST)])).unwrap();
    assert!(!plain.families["rust"].family.builds);
    let builds = RUST.replacen(
        "needs = [\"rust-tests\"]\n",
        "needs = [\"rust-tests\"]\nbuilds = true\n",
        1,
    );
    let (manifest, unknown) =
        Manifest::from_files_with_unknown(&files(&[("checks/rust.toml", &builds)])).unwrap();
    assert!(unknown.is_empty(), "{unknown:?}");
    assert!(manifest.families["rust"].family.builds);
}

#[test]
fn deferral_names_only_the_platforms_that_run_a_family() {
    let named = SHOTS.replace(
        "platforms = [\"macos\"]",
        "platforms = [\"macos\", \"windows\"]\ndefer_platforms = [\"windows\"]",
    );
    let load = |text: &str| Manifest::from_files(&files(&[("checks/test.toml", text)]));
    let manifest = load(&named).unwrap();
    assert_eq!(
        manifest.families["shots"].family.defer_platforms,
        [Os::Windows]
    );
    assert!(
        load(SHOTS).unwrap().families["shots"]
            .family
            .defer_platforms
            .is_empty()
    );

    for platforms in ["[\"macos\"]", "\"any\""] {
        let undeclared = named.replace("[\"macos\", \"windows\"]", platforms);
        assert_eq!(
            load(&undeclared).unwrap_err().key,
            "family.shots.defer_platforms"
        );
    }
}

#[test]
fn single_batch_marks_a_family_that_runs_in_one_tip_batch() {
    let plain = Manifest::from_files(&files(&[("checks/rust.toml", RUST)])).unwrap();
    assert!(!plain.families["rust"].family.single_batch);
    let batched = RUST.replacen(
        "needs = [\"rust-tests\"]\n",
        "needs = [\"rust-tests\"]\nsingle_batch = true\n",
        1,
    );
    let (manifest, unknown) =
        Manifest::from_files_with_unknown(&files(&[("checks/rust.toml", &batched)])).unwrap();
    assert!(unknown.is_empty(), "{unknown:?}");
    assert!(manifest.families["rust"].family.single_batch);
}

#[test]
fn digest_changes_run_in_gate_requires_jsonl_and_digest_inputs() {
    let valid = SHOTS.replace(
        "platforms = [\"macos\"]",
        "platforms = [\"macos\", \"linux\"]\ndefer_platforms = [\"linux\"]\n\
         digest_changes_run_in_gate = true\ndigest_inputs = [\"data/faults.json\"]",
    );
    let load = |text: &str| Manifest::from_files(&files(&[("checks/test.toml", text)]));
    let manifest = load(&valid).unwrap();
    let family = &manifest.families["shots"].family;
    assert!(family.digest_changes_run_in_gate);
    assert_eq!(family.required_platforms(), [Os::Macos]);
    assert_eq!(
        family.digest_gate_patterns(&["data/faults.json".to_owned()]),
        ["**"]
    );
    assert!(
        family
            .digest_gate_patterns(&["src/lib.rs".to_owned()])
            .is_empty()
    );

    let missing_inputs = SHOTS.replace(
        "platforms = [\"macos\"]",
        "platforms = [\"macos\"]\ndigest_changes_run_in_gate = true",
    );
    assert_eq!(
        load(&missing_inputs).unwrap_err().key,
        "family.shots.digest_changes_run_in_gate"
    );

    let nextest = RUST.replacen(
        "needs = [\"rust-tests\"]\n",
        "needs = [\"rust-tests\"]\ndigest_changes_run_in_gate = true\n\
         digest_inputs = [\"data/faults.json\"]\n",
        1,
    );
    assert_eq!(
        Manifest::from_files(&files(&[("checks/rust.toml", &nextest)]))
            .unwrap_err()
            .key,
        "family.rust.digest_changes_run_in_gate"
    );
}

#[test]
fn explicit_paths_narrow_the_digest_gate_trigger() {
    let paths = "digest_gate_inputs = { \"replay:*/forge\" = [\"src/export.py\"] }";
    let gated = SHOTS.replace(
        "platforms = [\"macos\"]",
        &format!(
            "platforms = [\"macos\"]\ndigest_changes_run_in_gate = true\n\
             digest_inputs = [\"data/**\"]\n{paths}"
        ),
    );
    let load =
        |text: &str| Manifest::from_files_with_unknown(&files(&[("checks/test.toml", text)]));
    let (manifest, unknown) = load(&gated).unwrap();
    assert!(unknown.is_empty(), "{unknown:?}");
    let family = &manifest.families["shots"].family;
    assert_eq!(
        family.digest_gate_patterns(&["src/export.py".to_owned()]),
        ["replay:*/forge"]
    );
    for path in ["data/faults.json", "src/reader.py"] {
        assert!(family.digest_gate_patterns(&[path.to_owned()]).is_empty());
    }

    let disabled = gated.replace("digest_changes_run_in_gate = true\n", "");
    assert_eq!(
        load(&disabled).unwrap_err().key,
        "family.shots.digest_gate_inputs"
    );
}

#[test]
fn tip_claim_seconds_is_a_family_claim_length_above_zero() {
    let plain = Manifest::from_files(&files(&[("checks/rust.toml", RUST)])).unwrap();
    assert_eq!(plain.families["rust"].family.tip_claim_seconds, None);
    let set = |seconds: &str| {
        RUST.replacen(
            "needs = [\"rust-tests\"]\n",
            &format!("needs = [\"rust-tests\"]\ntip_claim_seconds = {seconds}\n"),
            1,
        )
    };
    let (manifest, unknown) =
        Manifest::from_files_with_unknown(&files(&[("checks/rust.toml", &set("300"))])).unwrap();
    assert!(unknown.is_empty(), "{unknown:?}");
    assert_eq!(
        manifest.families["rust"].family.tip_claim_seconds,
        Some(300)
    );
    let error = Manifest::from_files(&files(&[("checks/rust.toml", &set("0"))])).unwrap_err();
    assert_eq!(error.key, "family.rust.tip_claim_seconds");
}

#[test]
fn test_limit_caps_the_checks_one_ignite_test_runs() {
    let plain = Manifest::from_files(&files(&[("checks/rust.toml", RUST)])).unwrap();
    assert_eq!(plain.families["rust"].family.test_limit, None);
    let limited = RUST.replacen(
        "needs = [\"rust-tests\"]\n",
        "needs = [\"rust-tests\"]\ntest_limit = 2000\n",
        1,
    );
    let (manifest, unknown) =
        Manifest::from_files_with_unknown(&files(&[("checks/rust.toml", &limited)])).unwrap();
    assert!(unknown.is_empty(), "{unknown:?}");
    assert_eq!(manifest.families["rust"].family.test_limit, Some(2000));
}

#[test]
fn stage_defaults_to_the_gate_and_reads_tip_and_after_master() {
    let plain = Manifest::from_files(&files(&[("checks/rust.toml", RUST)])).unwrap();
    assert_eq!(plain.families["rust"].family.stage, Stage::Gate);
    for (text, stage) in [("tip", Stage::Tip), ("after-master", Stage::AfterMaster)] {
        let staged = RUST.replacen(
            "needs = [\"rust-tests\"]\n",
            &format!("needs = [\"rust-tests\"]\nstage = \"{text}\"\n"),
            1,
        );
        let (manifest, unknown) =
            Manifest::from_files_with_unknown(&files(&[("checks/rust.toml", &staged)])).unwrap();
        assert!(unknown.is_empty(), "{unknown:?}");
        assert_eq!(manifest.families["rust"].family.stage, stage);
    }
}

#[test]
fn any_of_parses_names_its_home_platform_and_is_validated() {
    let load = |platforms: &str| {
        let text = SHOTS.replace("platforms = [\"macos\"]", platforms);
        Manifest::from_files(&files(&[("checks/test.toml", &text)]))
    };
    let manifest =
        load("platforms = { any_of = [\"linux\", \"macos\"] }\ndefer_platforms = [\"linux\"]")
            .unwrap();
    let family = &manifest.families["shots"].family;
    assert_eq!(
        family.platforms,
        Platforms::AnyOf(vec![Os::Linux, Os::Macos])
    );
    assert!(family.platforms.supports(Os::Linux));
    assert!(family.platforms.supports(Os::Macos));
    assert!(!family.platforms.supports(Os::Windows));
    assert!(!family.platforms.is_any());
    assert_eq!(family.platforms.tip_platforms(), Some(&[Os::Linux][..]));
    // Deferring the home platform leaves tip verification nothing to wait for, as it does for
    // `platforms = ["linux"]`.
    assert!(family.required_platforms().is_empty());
    let home = load("platforms = { any_of = [\"linux\", \"macos\"] }").unwrap();
    assert_eq!(
        home.families["shots"].family.required_platforms(),
        [Os::Linux]
    );

    for (platforms, message) in [
        ("platforms = { any_of = [\"linux\"] }", "at least two"),
        ("platforms = { any_of = [\"linux\", \"linux\"] }", "twice"),
    ] {
        let error = load(platforms).unwrap_err();
        assert_eq!(error.key, "family.shots.platforms", "{error}");
        assert!(error.message.contains(message), "{error}");
    }
    let error =
        load("platforms = { any_of = [\"linux\", \"macos\"] }\ndefer_platforms = [\"windows\"]")
            .unwrap_err();
    assert_eq!(error.key, "family.shots.defer_platforms");
    assert!(load("platforms = { one_of = [\"linux\", \"macos\"] }").is_err());
}

#[test]
fn a_landing_gate_admits_an_any_of_family_only_through_its_dispatch_paths() {
    let load = |extra: &str| {
        let text = SHOTS.replace("platforms = [\"macos\"]", extra);
        Manifest::from_files(&files(&[("checks/test.toml", &text)])).unwrap()
    };
    let changed = |path: &str| vec![path.to_owned()];
    let named = load(
        "platforms = { any_of = [\"linux\", \"macos\"] }\ndispatch_paths = [\"ui/shots.json\"]",
    );
    let family = &named.families["shots"].family;
    assert!(family.gate_admits(&changed("ui/shots.json")));
    // `ui/src/**` is an input, but inputs alone never add the family to a gate.
    assert!(!family.gate_admits(&changed("ui/src/app.ts")));
    let unnamed = load("platforms = { any_of = [\"linux\", \"macos\"] }");
    assert!(
        !unnamed.families["shots"]
            .family
            .gate_admits(&changed("ui/shots.json"))
    );
    let each = load("platforms = [\"macos\"]");
    assert!(
        each.families["shots"]
            .family
            .gate_admits(&changed("ui/src/app.ts"))
    );
}

/// A family that lists one of macOS and Linux and requires itself from its ordinary inputs keeps
/// tickets off the other system; one that lists both, names its host paths in `dispatch_paths`,
/// or defers every platform it lists does not.
#[test]
fn a_family_tying_ordinary_inputs_to_one_system_fails_the_lint() {
    let load = |text: &str| Manifest::from_files(&files(&[("checks/ui.toml", text)])).unwrap();
    let tied = load(SHOTS);
    assert_eq!(
        tied.families["shots"].family.ties_ordinary_work_from(),
        Some(Os::Linux)
    );
    let lines = tied.system_ties();
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("family shots ties ordinary work to one system"));
    assert!(lines[0].contains("linux machine"), "{}", lines[0]);

    let linux_only = SHOTS.replace(r#"["macos"]"#, r#"["linux"]"#);
    assert_eq!(
        load(&linux_only).families["shots"]
            .family
            .ties_ordinary_work_from(),
        Some(Os::Macos)
    );

    let passing = [
        SHOTS.replace(
            r#"platforms = ["macos"]"#,
            "platforms = [\"macos\", \"windows\", \"linux\"]\n\
             defer_platforms = [\"windows\", \"linux\"]",
        ),
        SHOTS.replace(
            r#"platforms = ["macos"]"#,
            "platforms = [\"macos\"]\ndispatch_paths = [\"ui/shots.json\"]",
        ),
        SHOTS.replace(
            r#"platforms = ["macos"]"#,
            "platforms = [\"macos\"]\ndefer_platforms = [\"macos\"]",
        ),
        SHOTS.replace(r#"platforms = ["macos"]"#, "platforms = [\"windows\"]"),
    ];
    for text in passing {
        let lines = load(&text).system_ties();
        assert!(lines.is_empty(), "{text}\n{lines:?}");
    }
}

#[test]
fn check_inputs_name_paths_of_a_jsonl_family() {
    let load = |text: &str| Manifest::from_files(&files(&[("checks/test.toml", text)]));
    let with = |inputs: &str| {
        SHOTS.replace(
            "platforms = [\"macos\"]",
            &format!("platforms = [\"macos\"]\ncheck_inputs = {inputs}"),
        )
    };
    let manifest = load(&with("[\"ui/fixtures.json\"]")).unwrap();
    assert_eq!(
        manifest.families["shots"].family.check_inputs,
        ["ui/fixtures.json"]
    );
    assert_eq!(
        load(&with("[\"crate:game_cli\"]")).unwrap_err().key,
        "family.shots.check_inputs"
    );
    let nextest = RUST.replacen(
        "needs = [\"rust-tests\"]\n",
        "needs = [\"rust-tests\"]\ncheck_inputs = [\"data/faults.json\"]\n",
        1,
    );
    assert_eq!(
        load(&nextest).unwrap_err().key,
        "family.rust.check_inputs"
    );
}

use super::*;

/// The design document's examples, joined into one file with the sections they leave out.
const DOCUMENT_EXAMPLES: &str = r#"
[repository]
remote = "origin"
staging = "staging"
master = "master"
trees = ".worktrees"
checks = "ignite/checks"

[hub]
url = "https://hub.example.ts.net:8443"
project = "demo"

[gate]                 # example values
threshold = 0.004      # expected failures per billion instructions
seconds = 60           # of running checks per landing, builds not counted

[resources.browser-pages]
per_core = 0.5

[machine.jarvis]
os = "macos"

[machine.jarvis.resources]
oracle = 1
bench-vm = 1

[machine.cygnus]
os = "windows"
families = ["rust", "clippy", "format", "source-rules", "python"]
tip_build_cores = 6

[[rebuild]]
name = "kernel-body"
edit = "append a no-op item to a module of the kernel crate"
file = "rust/crates/kernel/src/counters.rs"
append = "\nconst _: () = ();\n"
products = ["clippy", "rust-tests"]
[[rebuild]]
name = "one-card"
edit = "append a no-op item to one card file"
file = "rust/cards/one_card.rs"
append = "\nconst _: () = ();\n"
products = ["clippy", "rust-tests"]
"#;

#[test]
fn parses_the_document_examples() {
    let config = Config::parse("ignite.toml", DOCUMENT_EXAMPLES).unwrap();
    assert!((config.gate.threshold - 0.004).abs() < 1e-12);
    assert_eq!(config.improvement, Improvement::default());
    assert_eq!(config.rules, Rules::default());
    let jarvis = config.machine("jarvis").unwrap();
    assert_eq!(
        config.resources["browser-pages"],
        Resource { per_core: 0.5 }
    );
    assert_eq!(jarvis.resources["oracle"], 1);
    assert_eq!(jarvis.resources["bench-vm"], 1);
    assert_eq!(jarvis.families, None);
    assert_eq!(jarvis.tip_build_cores, None);
    let cygnus = config.machine("cygnus").unwrap();
    assert_eq!(cygnus.os, Some(Os::Windows));
    assert_eq!(cygnus.tip_build_cores, Some(6));
    assert_eq!(config.rebuild[1].name, "one-card");
}

#[test]
fn stall_reverts_are_opt_in() {
    let text = format!("{DOCUMENT_EXAMPLES}\n[revert]\nbroken_build = true\n");
    assert_eq!(
        Config::parse("ignite.toml", &text)
            .unwrap()
            .revert
            .stall_minutes,
        None
    );

    let text = format!("{text}stall_minutes = 120\n");
    let (config, unknown) = Config::parse_with_unknown("ignite.toml", &text).unwrap();
    assert!(unknown.is_empty(), "{unknown:?}");
    assert_eq!(config.revert.stall_minutes, Some(120));
}

#[test]
fn machines_are_found_whatever_the_hostname_case() {
    let config = Config::parse("ignite.toml", DOCUMENT_EXAMPLES).unwrap();
    let declared = config.machine("jarvis").unwrap();
    assert!(std::ptr::eq(config.machine("JARVIS").unwrap(), declared));
    assert!(config.machine("Jarvis").is_some());
    assert!(config.machine("nobody").is_none());
}

#[test]
fn the_express_lane_covers_a_landing_only_when_every_changed_file_matches() {
    let text = format!(
        "{DOCUMENT_EXAMPLES}\n[express]\npaths = [\"ignite/**\", \"ignite.toml\"]\n\
         tree = \".worktrees/express\"\ndir = \"ignite\"\ncommands = [\"cargo fmt --check\"]\n\
         families = [\"ignite\"]\n"
    );
    let (config, unknown) = Config::parse_with_unknown("ignite.toml", &text).unwrap();
    assert!(unknown.is_empty(), "{unknown:?}");
    let express = config.express.unwrap();
    let paths = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    assert!(express.covers(&paths(&["ignite/crates/a.rs", "ignite.toml"])));
    assert!(!express.covers(&paths(&["ignite/crates/a.rs", "rust/Cargo.toml"])));
    assert!(!express.covers(&[]));
    assert_eq!(express.families, ["ignite"]);
}

#[test]
fn unknown_keys_are_reported_but_not_refused() {
    let text = DOCUMENT_EXAMPLES
        .replace("seconds = 60", "seconds = 60\nsecondz = 1")
        .replace("[repository]", "[repository]\nfuture_key = \"x\"");
    let (config, unknown) = Config::parse_with_unknown("ignite.toml", &text).unwrap();
    assert_eq!(
        config,
        Config::parse("ignite.toml", DOCUMENT_EXAMPLES).unwrap()
    );
    assert_eq!(unknown.len(), 2, "{unknown:?}");
    assert!(
        unknown.iter().any(|k| k.ends_with("secondz")),
        "{unknown:?}"
    );
    assert!(
        unknown.contains(&"repository.future_key".to_owned()),
        "{unknown:?}"
    );
    let (_, none) = Config::parse_with_unknown("ignite.toml", DOCUMENT_EXAMPLES).unwrap();
    assert!(none.is_empty(), "{none:?}");
}

#[test]
fn a_tip_claim_defaults_to_a_minute_and_must_be_above_zero() {
    let config = Config::parse("ignite.toml", DOCUMENT_EXAMPLES).unwrap();
    assert!((config.tip.claim_seconds - 60.0).abs() < f64::EPSILON);
    let text = format!("{DOCUMENT_EXAMPLES}\n[tip]\nclaim_seconds = 30\n");
    let config = Config::parse("ignite.toml", &text).unwrap();
    assert!((config.tip.claim_seconds - 30.0).abs() < f64::EPSILON);
    let text = format!("{DOCUMENT_EXAMPLES}\n[tip]\nclaim_seconds = 0\n");
    let error = Config::parse("ignite.toml", &text).unwrap_err();
    assert_eq!(error.key, "tip.claim_seconds");
}

/// A file written before the two budgets has `cap` and no `seconds`: it still parses, with
/// the default budgets, and `cap` is reported as a key this build does not know.
#[test]
fn a_file_from_before_the_budgets_parses_with_the_default_seconds() {
    let text = DOCUMENT_EXAMPLES.replace("seconds = 60", "cap = 8890");
    let (config, unknown) = Config::parse_with_unknown("ignite.toml", &text).unwrap();
    assert!((config.gate.seconds - 60.0).abs() < f64::EPSILON);
    assert!((config.tip.seconds - 300.0).abs() < f64::EPSILON);
    assert_eq!(unknown, ["gate.cap"]);
    let text = format!("{DOCUMENT_EXAMPLES}\n[tip]\nclaim_seconds = 60\nseconds = 0\n");
    assert_eq!(
        Config::parse("ignite.toml", &text).unwrap_err().key,
        "tip.seconds"
    );
}

#[test]
fn syntax_errors_still_name_the_file() {
    let text = DOCUMENT_EXAMPLES.replace("seconds = 60", "seconds = = 60");
    let error = Config::parse("ignite.toml", &text).unwrap_err();
    assert_eq!(error.file, "ignite.toml");
}

#[test]
fn semantic_errors_name_the_key() {
    let text = DOCUMENT_EXAMPLES.replace("name = \"one-card\"", "name = \"kernel-body\"");
    assert_eq!(
        Config::parse("ignite.toml", &text).unwrap_err().key,
        "rebuild[1].name"
    );
}

#[test]
fn the_repository_configuration_parses() {
    let text = crate::test_files::read_to_string("ignite.toml").unwrap();
    let (config, unknown) = Config::parse_with_unknown("ignite.toml", &text).unwrap();
    assert!(unknown.is_empty(), "{unknown:?}");
    assert!(config.machine.len() >= 3);
    assert_eq!(
        config.rules,
        Rules {
            freeze_after_hours: DEFAULT_FREEZE_AFTER_HOURS,
            protected: [
                "native-app",
                "native-ios",
                "native-android",
                "clippy",
                "pyre",
                "source",
                "oracle",
                "oracle-generated",
                "recording-references",
                "client-clippy",
                "ignite-lint",
                "ignite-clippy",
                "rust-format",
                "client-format",
                "black",
            ]
            .map(str::to_owned)
            .into(),
            budgets: ["counts", "client-frame-counts"].map(str::to_owned).into(),
            adequacy: vec![
                "rust:vellum_cards::mutation::every_mutant_of_a_card_is_killed_by_its_scenarios"
                    .to_owned(),
            ],
            defer_unproven: true,
            ..Rules::default()
        },
    );
}

#[test]
fn a_model_id_comes_from_the_apps_table_or_is_the_tier_when_there_is_none() {
    let text = format!("{DOCUMENT_EXAMPLES}\n[pool.models.claude]\nopus = \"the-big-one\"\n");
    let config = Config::parse("ignite.toml", &text).unwrap();
    assert_eq!(
        config.pool.model_id("claude", "opus"),
        Some("the-big-one".to_owned())
    );
    assert_eq!(config.pool.model_id("claude", "sonnet"), None);
    assert_eq!(
        config.pool.model_id("codex", "sonnet"),
        Some("sonnet".to_owned())
    );
    let config = Config::parse("ignite.toml", DOCUMENT_EXAMPLES).unwrap();
    assert_eq!(config.pool, PoolConfig::default());
    let text = format!("{DOCUMENT_EXAMPLES}\n[pool.models.claude]\nopus = \" \"\n");
    assert_eq!(
        Config::parse("ignite.toml", &text).unwrap_err().key,
        "pool.models.claude.opus"
    );
}

#[test]
fn default_effort_is_configured_per_app() {
    let text = format!("{DOCUMENT_EXAMPLES}\n[pool.default_effort]\ncodex = \"high\"\n");
    let config = Config::parse("ignite.toml", &text).unwrap();
    assert_eq!(config.pool.default_effort("codex"), "high");
    assert_eq!(config.pool.default_effort("claude"), "medium");

    let text = format!("{DOCUMENT_EXAMPLES}\n[pool.default_effort]\ncodex = \" \"\n");
    assert_eq!(
        Config::parse("ignite.toml", &text).unwrap_err().key,
        "pool.default_effort.codex"
    );
}

#[test]
fn a_check_is_protected_by_its_own_name_or_its_family() {
    let rules = Rules {
        freeze_after_hours: DEFAULT_FREEZE_AFTER_HOURS,
        report_only: Vec::new(),
        protected: vec!["lint".to_owned(), "tests:boots".to_owned()],
        budgets: vec!["counts".to_owned()],
        adequacy: vec!["rust:cards::mutation".to_owned()],
        defer_unproven: false,
    };
    assert!(rules.is_protected("lint:workspace"));
    assert!(rules.is_protected("tests:boots"));
    assert!(!rules.is_protected("tests:other"));
    assert!(!rules.is_protected("linter:workspace"));
    assert!(rules.is_budget("counts:rollouts"));
    assert!(!rules.is_budget("client-counts:boards"));
    assert!(rules.fixes_catch_no_defect("counts:rollouts"));
    assert!(rules.fixes_catch_no_defect("rust:cards::mutation"));
    assert!(!rules.fixes_catch_no_defect("rust:cards::scenarios"));
}

#[test]
fn freeze_after_hours_rejects_zero_negative_and_above_ceiling() {
    for bad in ["0", "-1", "24.1", "25", "inf", "nan"] {
        let text = format!(
            "{DOCUMENT_EXAMPLES}\n[rules]\nreport_only = []\nprotected = []\nfreeze_after_hours = {bad}\n"
        );
        let error = Config::parse("ignite.toml", &text).unwrap_err();
        assert_eq!(error.key, "rules.freeze_after_hours", "value {bad}");
    }
    for good in ["0.5", "6", "24"] {
        let text = format!(
            "{DOCUMENT_EXAMPLES}\n[rules]\nreport_only = []\nprotected = []\nfreeze_after_hours = {good}\n"
        );
        let config = Config::parse("ignite.toml", &text).unwrap();
        let expected: f64 = good.parse().unwrap();
        assert!((config.rules.freeze_after_hours - expected).abs() < f64::EPSILON);
    }
}

#[test]
fn old_capacity_and_pool_settings_load_as_unknown_keys() {
    let providers = r#"
[pool.cli.claude]
program = "claude"
args = ["--dangerously-skip-permissions"]
[pool.cli.codex]
program = "codex"
"#;
    let current = format!("{DOCUMENT_EXAMPLES}{providers}");
    let legacy = current.replace(
        "[machine.jarvis.resources]",
        r#"ticket_trees = 24
landing_trees = 3
trees_disk_gb = 400
floor = { batch = 8, tip = 2 }
express_cores = 3
[machine.jarvis.pool.codex]
mode = "desktop"
slots = 2
[machine.jarvis.resources]"#,
    ) + r#"
[pool]
default_owner = "jarvis/codex"
usage_hold_percent = 85
"#;
    let (config, unknown) = Config::parse_with_unknown("ignite.toml", &legacy).unwrap();
    assert_eq!(config, Config::parse("ignite.toml", &current).unwrap());
    let mut keys = unknown.iter().map(String::as_str).collect::<Vec<_>>();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "machine.jarvis.express_cores",
            "machine.jarvis.floor",
            "machine.jarvis.landing_trees",
            "machine.jarvis.pool",
            "machine.jarvis.ticket_trees",
            "machine.jarvis.trees_disk_gb",
            "pool.default_owner",
            "pool.usage_hold_percent",
        ]
    );
    assert_eq!(config.cli_program("other"), None);
    let claude = config.cli_program("claude").unwrap();
    assert_eq!(claude.program, "claude");
    assert_eq!(claude.args, ["--dangerously-skip-permissions"]);
    assert!(config.cli_program("codex").unwrap().args.is_empty());
}

#[test]
fn cli_dialects_default_to_the_provider_name_and_must_be_registered() {
    let tables = r#"
[pool.cli.codex]
program = "codex"
[pool.cli.fake]
program = "fake-cli"
dialect = "codex"
"#;
    let text = format!("{DOCUMENT_EXAMPLES}{tables}");
    let config = Config::parse("ignite.toml", &text).unwrap();
    let codex = config.cli_program("codex").unwrap();
    let fake = config.cli_program("fake").unwrap();
    assert_eq!(codex.dialect("codex"), "codex");
    assert_eq!(fake.dialect("fake"), "codex");

    let error = Config::parse(
        "ignite.toml",
        &text.replace("dialect = \"codex\"", "dialect = \"unknown\""),
    )
    .unwrap_err();
    assert_eq!(error.key, "pool.cli.fake.dialect");

    let error = Config::parse(
        "ignite.toml",
        &text.replace("pool.cli.fake", "pool.cli.fake-slot"),
    )
    .unwrap_err();
    assert_eq!(error.key, "pool.cli.fake-slot");
}

/// One family that must pass on macOS and Windows, beside one that may pass anywhere.
const PLATFORM_FAMILIES: &str = r#"
[family.platform]
kind = "regression"
adapter = "nextest"
platforms = ["macos", "windows"]
list = "cargo nextest list"
run = "cargo nextest run"
inputs = ["crate-closure"]

[family.rust]
kind = "regression"
adapter = "nextest"
platforms = "any"
list = "cargo nextest list"
run = "cargo nextest run"
inputs = ["crate-closure"]
"#;

fn platform_manifest() -> crate::manifest::Manifest {
    crate::manifest::Manifest::from_files(&[(
        PathBuf::from("checks/rest.toml"),
        PLATFORM_FAMILIES.to_owned(),
    )])
    .unwrap()
}

#[test]
fn the_cloud_runs_every_linux_family_but_its_skips_and_each_skip_has_a_reason() {
    let cloud = |skips: &str| {
        let text = format!(
            "{DOCUMENT_EXAMPLES}\n[pool.cloud]\nlauncher = \"jarvis\"\nenvironment = \"env_1\"\n\
             repository = \"https://example.com/repo\"\nlaunch_tier = \"haiku\"\n\
             skips = {{ {skips} }}\n"
        );
        Config::parse("ignite.toml", &text).unwrap()
    };
    let manifest = platform_manifest();
    // `platform` does not run on Linux, so with no skips a container runs `rust`, and would run
    // any family added later.
    let config = cloud("");
    let families = |config: &Config| config.cloud_machine("cloud-cse_1", &manifest).unwrap();
    assert_eq!(families(&config).families, Some(vec!["rust".to_owned()]));
    assert_eq!(families(&config).os, Some(Os::Linux));
    assert!(config.cloud_machine("jarvis", &manifest).is_none());
    let config = cloud("rust = \"needs a GPU\"");
    assert_eq!(families(&config).families, Some(Vec::new()));
    assert!(config.unjustified_cloud_skips(&manifest).is_empty());
    // A skip of a family that is gone, of one Linux cannot run anyway, or with no reason.
    let config = cloud("rust = \" \", platform = \"needs Windows\", gone = \"was removed\"");
    assert_eq!(
        config.unjustified_cloud_skips(&manifest),
        vec![
            ("gone".to_owned(), "names no family"),
            (
                "platform".to_owned(),
                "names a family that does not run on Linux anyway"
            ),
            ("rust".to_owned(), "needs a reason"),
        ]
    );
}

#[test]
fn a_cloud_refusal_that_matches_no_file_is_reported() {
    let text = format!(
        "{DOCUMENT_EXAMPLES}\n[pool.cloud]\nlauncher = \"jarvis\"\nenvironment = \"env_1\"\n\
         repository = \"https://example.com/repo\"\nlaunch_tier = \"haiku\"\n\
         refuse_paths = [\"client/**\", \"clinet/**\"]\n"
    );
    let config = Config::parse("ignite.toml", &text).unwrap();
    let tracked = ["client/app/src/x.rs".to_owned(), "engine/a.rs".to_owned()];
    assert_eq!(config.unmatched_cloud_refusals(&tracked), ["clinet/**"]);
    let refused = config.pool.cloud.as_ref().unwrap().refused(&tracked);
    assert_eq!(refused, ["client/app/src/x.rs"]);
}

#[test]
fn a_family_no_machine_of_its_platform_runs_is_unrunnable() {
    // The only Windows machine lists its families and leaves out `platform`, which must pass
    // on Windows, so tip verification would wait for it forever.
    let config = Config::parse("ignite.toml", DOCUMENT_EXAMPLES).unwrap();
    assert_eq!(
        config.unrunnable_families(&platform_manifest()),
        vec![("platform".to_owned(), Some(Os::Windows))]
    );

    let listed = DOCUMENT_EXAMPLES.replace("\"python\"]", "\"python\", \"platform\"]");
    let config = Config::parse("ignite.toml", &listed).unwrap();
    assert!(config.unrunnable_families(&platform_manifest()).is_empty());
}

#[test]
fn a_deferred_platform_with_no_machine_does_not_make_a_family_unrunnable() {
    // No Linux machine is declared, and the family defers Linux, so tip verification does not
    // wait for it. Without the deferral the family is unrunnable on Linux.
    let family = |defer: &str| {
        format!(
            "[family.native]\nkind = \"regression\"\nadapter = \"nextest\"\n\
             platforms = [\"macos\", \"linux\"]\n{defer}list = \"cargo nextest list\"\n\
             run = \"cargo nextest run\"\ninputs = [\"crate-closure\"]\n"
        )
    };
    let manifest = |text: String| {
        crate::manifest::Manifest::from_files(&[(PathBuf::from("checks/rest.toml"), text)]).unwrap()
    };
    let listed = DOCUMENT_EXAMPLES.replace("\"python\"]", "\"python\", \"native\"]");
    let config = Config::parse("ignite.toml", &listed).unwrap();
    assert_eq!(
        config.unrunnable_families(&manifest(family(""))),
        vec![("native".to_owned(), Some(Os::Linux))]
    );
    let deferred = manifest(family("defer_platforms = [\"linux\"]\n"));
    assert!(config.unrunnable_families(&deferred).is_empty());
}

#[test]
fn a_machine_without_a_declared_os_runs_only_families_that_pass_anywhere() {
    let text = DOCUMENT_EXAMPLES.replace("os = \"macos\"\n", "");
    let config = Config::parse("ignite.toml", &text).unwrap();
    assert!(config.runs_family(None, "rust"));
    assert!(!config.runs_family(Some(Os::Macos), "rust"));
    assert_eq!(
        config.unrunnable_families(&platform_manifest()),
        vec![
            ("platform".to_owned(), Some(Os::Macos)),
            ("platform".to_owned(), Some(Os::Windows)),
        ]
    );
}

#[test]
fn every_family_of_the_repository_has_a_machine_on_each_of_its_platforms() {
    let text = crate::test_files::read_to_string("ignite.toml").unwrap();
    let config = Config::parse("ignite.toml", &text).unwrap();
    let dir = &config.repository.checks;
    let mut paths: Vec<PathBuf> = crate::test_files::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    paths.sort();
    let files: Vec<(PathBuf, String)> = paths
        .into_iter()
        .map(|path| {
            let name = path.file_name().unwrap().to_owned();
            let text = crate::test_files::read_to_string(dir.join(&name)).unwrap();
            (path, text)
        })
        .collect();
    let manifest = crate::manifest::Manifest::from_files(&files).unwrap();
    let missing = config.unrunnable_families(&manifest);
    assert!(
        missing.is_empty(),
        "no machine in ignite.toml can run these families on these platforms; add each family \
         to the `families` of a `[machine.*]` with that `os`: {missing:?}"
    );
}

#[test]
fn a_family_left_out_of_every_machines_tip_families_is_unrunnable() {
    // Cygnus, the only Windows machine, runs `platform` but leaves it out of the families it
    // verifies in tip rounds, so no tip round ever passes it on Windows.
    let listed = DOCUMENT_EXAMPLES.replace(
        "\"python\"]",
        "\"python\", \"platform\"]\ntip_families = [\"rust\"]",
    );
    let config = Config::parse("ignite.toml", &listed).unwrap();
    let cygnus = config.machine("cygnus").unwrap();
    assert_eq!(cygnus.tip_families, Some(vec!["rust".to_owned()]));
    assert_eq!(config.machine("jarvis").unwrap().tip_families, None);
    assert!(config.runs_family(Some(Os::Windows), "rust"));
    assert!(!config.runs_family(Some(Os::Windows), "platform"));
    assert_eq!(
        config.unrunnable_families(&platform_manifest()),
        vec![("platform".to_owned(), Some(Os::Windows))]
    );

    let verified = listed.replace("[\"rust\"]", "[\"rust\", \"platform\"]");
    let config = Config::parse("ignite.toml", &verified).unwrap();
    assert!(config.unrunnable_families(&platform_manifest()).is_empty());
}

#[test]
fn a_machine_may_let_the_monitor_restart_it_when_its_storage_is_stuck() {
    let cygnus = "[machine.cygnus]\nos = \"windows\"\n";
    let keys = "stuck_storage_reboot_after_s = 1800\n\
                stuck_storage_force_command = [\"schtasks\", \"/Run\", \"/TN\", \"force\"]\n";
    let text = DOCUMENT_EXAMPLES.replace(cygnus, &format!("{cygnus}{keys}"));
    let (config, unknown) = Config::parse_with_unknown("ignite.toml", &text).unwrap();
    assert!(unknown.is_empty(), "{unknown:?}");
    let machine = config.machine("cygnus").unwrap();
    assert_eq!(machine.stuck_storage_reboot_after_s, Some(1800));
    assert_eq!(
        machine.stuck_storage_force_command.as_deref(),
        Some(&["schtasks", "/Run", "/TN", "force"].map(String::from)[..])
    );
    // Unset, the monitor never restarts the machine.
    let jarvis = config.machine("jarvis").unwrap();
    assert_eq!(jarvis.stuck_storage_reboot_after_s, None);

    for (bad, key) in [
        (
            "stuck_storage_reboot_after_s = 0\n",
            "machine.cygnus.stuck_storage_reboot_after_s",
        ),
        (
            "stuck_storage_force_command = []\n",
            "machine.cygnus.stuck_storage_force_command",
        ),
    ] {
        let text = DOCUMENT_EXAMPLES.replace(cygnus, &format!("{cygnus}{bad}"));
        assert_eq!(Config::parse("ignite.toml", &text).unwrap_err().key, key);
    }
}

#[test]
fn capabilities_and_the_cloud_pool_parse_with_their_defaults() {
    let config = Config::parse("ignite.toml", DOCUMENT_EXAMPLES).unwrap();
    assert_eq!(config.capabilities, Capabilities::default());
    assert_eq!(config.pool.cloud, None);
    assert!(config.cloud_offers().is_empty());
    let text = format!(
        "{DOCUMENT_EXAMPLES}\n\
         [capabilities]\n\
         fleet = \"the hub's private data\"\n\
         gpu = \"a real GPU\"\n\
         person = \"offered by no machine\"\n\
         [capabilities.paths]\n\
         \"tools/cloud/**\" = \"fleet\"\n\
         [pool.cloud]\n\
         launcher = \"jarvis\"\n\
         environment = \"env_1\"\n\
         repository = \"https://example.com/repo\"\n\
         skips = {{ native = \"needs a macOS host\" }}\n\
         launch_tier = \"haiku\"\n"
    )
    .replace("os = \"windows\"", "os = \"windows\"\nlacks = [\"gpu\"]");
    let (config, unknown) = Config::parse_with_unknown("ignite.toml", &text).unwrap();
    assert!(unknown.is_empty(), "{unknown:?}");
    assert_eq!(config.capabilities.names.len(), 3);
    assert_eq!(config.capabilities.paths["tools/cloud/**"], "fleet");
    let cloud = config.pool.cloud.as_ref().unwrap();
    assert_eq!(
        (cloud.cores, cloud.program.as_str(), cloud.offers.len()),
        (4, "claude", 0)
    );
    assert_eq!(cloud.skips["native"], "needs a macOS host");
    // Unset, a container keeps the fleet's default tree ceiling; set, it has its own.
    assert_eq!(cloud.tree_ceiling_gb, None);
    let sized = text.replace(
        "launch_tier = \"haiku\"\n",
        "launch_tier = \"haiku\"\ntree_ceiling_gb = 40\n",
    );
    let (sized, unknown) = Config::parse_with_unknown("ignite.toml", &sized).unwrap();
    assert!(unknown.is_empty(), "{unknown:?}");
    assert_eq!(sized.pool.cloud.unwrap().tree_ceiling_gb, Some(40));
    assert_eq!(config.machine("cygnus").unwrap().lacks, ["gpu"]);
    assert_eq!(
        config
            .machine_offers("cygnus")
            .into_iter()
            .collect::<Vec<_>>(),
        ["fleet", "person"]
    );
    assert_eq!(config.machine_offers("jarvis").len(), 3);
    assert!(config.cloud_offers().is_empty());
    for (from, to, key) in [
        (
            "lacks = [\"gpu\"]",
            "lacks = [\"arena\"]",
            "machine.cygnus.lacks",
        ),
        (
            "= \"fleet\"\n[pool",
            "= \"bench\"\n[pool",
            "capabilities.paths.\"tools/cloud/**\"",
        ),
        (
            "launcher = \"jarvis\"",
            "launcher = \"nobody\"",
            "pool.cloud.launcher",
        ),
        (
            "launch_tier = \"haiku\"",
            "launch_tier = \"haiku\"\noffers = [\"oracle\"]",
            "pool.cloud.offers",
        ),
        (
            "launch_tier = \"haiku\"",
            "launch_tier = \"haiku\"\ncores = 0",
            "pool.cloud.cores",
        ),
        (
            "environment = \"env_1\"",
            "environment = \" \"",
            "pool.cloud.environment",
        ),
        (
            "gpu = \"a real GPU\"",
            "GPU = \"a real GPU\"",
            "capabilities.GPU",
        ),
    ] {
        let broken = text.replace(from, to);
        assert_ne!(broken, text, "{from}");
        assert_eq!(Config::parse("ignite.toml", &broken).unwrap_err().key, key);
    }
}

#[test]
fn cli_required_file_is_optional_and_must_not_be_empty() {
    let text = format!(
        "{DOCUMENT_EXAMPLES}\n[pool.cli.codex]\nprogram = 'codex'\nrequire_file = '.config/key'\n"
    );
    let config = Config::parse("ignite.toml", &text).unwrap();
    let program = config.cli_program("codex").unwrap();
    assert_eq!(program.require_file.as_deref(), Some(".config/key"));
    assert!(!program.requirements_met(None));
    let error = Config::parse("ignite.toml", &text.replace(".config/key", " ")).unwrap_err();
    assert_eq!(error.key, "pool.cli.codex.require_file");
    assert!(CliProgram::default().requirements_met(None));
}

#[test]
fn an_any_of_family_needs_a_machine_only_on_its_home_platform() {
    // No Linux machine is declared. With Linux first the family can never pass at the tip;
    // with macOS first a Mac runs it, and Linux is never waited for.
    let manifest = |platforms: &str| {
        let text = format!(
            "[family.native]\nkind = \"regression\"\nadapter = \"nextest\"\n\
             platforms = {{ any_of = {platforms} }}\nlist = \"cargo nextest list\"\n\
             run = \"cargo nextest run\"\ninputs = [\"crate-closure\"]\n"
        );
        crate::manifest::Manifest::from_files(&[(PathBuf::from("checks/rest.toml"), text)]).unwrap()
    };
    let listed = DOCUMENT_EXAMPLES.replace("\"python\"]", "\"python\", \"native\"]");
    let config = Config::parse("ignite.toml", &listed).unwrap();
    assert_eq!(
        config.unrunnable_families(&manifest("[\"linux\", \"macos\"]")),
        vec![("native".to_owned(), Some(Os::Linux))]
    );
    assert!(
        config
            .unrunnable_families(&manifest("[\"macos\", \"linux\"]"))
            .is_empty()
    );
}

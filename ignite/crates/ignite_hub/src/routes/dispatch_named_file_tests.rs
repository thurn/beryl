use super::{
    areas, named_files, named_files_in_repository, named_implementation_files, resolve_named_file,
    resolved_files,
};

#[test]
fn a_short_path_gets_the_area_of_the_file_it_resolves_to() {
    let known = ["rust/crates/scene/src/a.rs".to_owned()];
    let short = ["scene/src/a.rs".to_owned()];
    assert_eq!(areas(&resolved_files(&short, &known)), areas(&known));
    assert_ne!(areas(&short), areas(&known));
}

#[test]
fn a_ticket_names_the_paths_on_its_files_line() {
    let text = "Fix the parser.\n\n\
                Files: game_scene/src/element/style.rs, `tools/b.py` (the parser), \
                docs/a.md, `e/f.rs`.\n\
                - **Files:** ui/src/x.ts; the `why` command in ignite/crates/ignite_cli\n\
                Not a files line: c/d.rs";
    assert_eq!(
        named_files(text),
        vec![
            "tools/b.py",
            "e/f.rs",
            "game_scene/src/element/style.rs",
            "docs/a.md",
            "ui/src/x.ts",
        ]
    );
}

#[test]
fn a_short_path_resolves_to_the_one_tracked_file_it_ends() {
    let tracked: Vec<String> = [
        "rust/client/crates/game_scene/src/style.rs",
        "rust/a/src/lib.rs",
        "rust/b/src/lib.rs",
        "docs/a.md",
    ]
    .map(str::to_owned)
    .to_vec();
    let resolve = |path: &str| resolve_named_file(path, &tracked);
    assert_eq!(resolve("docs/a.md").as_deref(), Some("docs/a.md"));
    assert_eq!(
        resolve("game_scene/src/style.rs").as_deref(),
        Some("rust/client/crates/game_scene/src/style.rs")
    );
    // Two crates hold a `src/lib.rs`, and nothing holds `scene/src/style.rs` as a whole part.
    assert_eq!(resolve("src/lib.rs"), None);
    assert_eq!(resolve("scene/src/style.rs"), None);
    assert_eq!(resolve("docs/missing.md"), None);
}

#[test]
fn grouped_paths_expand_with_their_shared_prefix_and_suffix() {
    assert_eq!(
        named_files(
            "Start with `src/{first.rs, nested/second.rs}`.
             Files: `tools/{first, second}.py`, src/first.rs, docs/guide.md"
        ),
        [
            "src/first.rs",
            "src/nested/second.rs",
            "tools/first.py",
            "tools/second.py",
            "docs/guide.md",
        ]
    );
}

#[test]
fn prose_names_a_path_under_a_known_top_directory() {
    let known: Vec<String> = [
        "client/crates/a/src/lib.rs",
        "engine/src/lib.rs",
        "Cargo.toml",
    ]
    .map(str::to_owned)
    .to_vec();
    let text = "The brief named client/crates/app/src/main.rs in prose (see \
                ./engine/src/rules.rs).\n\
                Files: docs/a.md\n\
                Keep `tools/b.py`, src/main.rs, a_crate/src/x.rs, and/or.txt, ../client/x.rs, \
                /client/y.rs and https://github.com/x/client/crates/z.rs as they were.";
    assert_eq!(
        named_files_in_repository(text, &known),
        [
            "tools/b.py",
            "docs/a.md",
            "client/crates/app/src/main.rs",
            "engine/src/rules.rs",
        ]
    );
    // With no known files, prose adds nothing to what `named_files` reads.
    assert_eq!(named_files_in_repository(text, &[]), named_files(text));
}

#[test]
fn only_unambiguous_crates_declared_for_edits_add_files() {
    let known = [
        "client/crates/game_hud/src/view.rs",
        "client/crates/game_hud/src/prompts.rs",
        "client/crates/game_hud_test/src/lib.rs",
        "engine/crates/shared/src/lib.rs",
        "client/crates/shared/src/lib.rs",
        "tools/analyzer/Cargo.toml",
        "tools/analyzer/src/main.rs",
    ]
    .map(str::to_owned);
    let text = "Review `game_hud_test` and run `cargo test -p game_hud`.\n\
                - **Edit crates:** `game_hud`, shared, analyzer, missing\n\
                Files: client/crates/game_hud/src/view.rs";
    assert_eq!(
        named_implementation_files(text, &known),
        [
            "client/crates/game_hud/src/view.rs",
            "client/crates/game_hud/src/prompts.rs",
            "tools/analyzer/Cargo.toml",
            "tools/analyzer/src/main.rs",
        ]
    );
    assert!(
        named_implementation_files(
            "Review `game_hud` and run `cargo test -p game_hud`.",
            &known
        )
        .is_empty()
    );
}

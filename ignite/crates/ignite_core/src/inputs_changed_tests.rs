use super::super::tests::graph;
use super::super::{InputPattern, path_matches, touched, touches};
use super::*;

/// Paths chosen so that sorting puts siblings such as `a-b` and `a.c` between `a` and `a/...`,
/// with test and benchmark directories inside packages and a file at the root.
const PATHS: &[&str] = &[
    "a",
    "a-b/x.rs",
    "a.c",
    "a/b/c.rs",
    "a/b/tests/d.rs",
    "ab/e.md",
    "README.md",
    "ws/Cargo.lock",
    "ws/crates/app/src/main.rs",
    "ws/crates/core/tests/it.rs",
    "ws/crates/base/benches/b.rs",
    "rust-toolchain.toml",
];

const PATTERNS: &[&str] = &[
    "",
    "a",
    "a/",
    "a/**",
    "a/b",
    "a-b",
    "a/b/*.rs",
    "a/**/d.rs",
    "a/**/**",
    "**/*.md",
    "*.md",
    "a*/x.rs",
    "a/?/c.rs",
    "**/tests",
    "ws/crates/*/src/**",
    "missing/**",
    "missing/*.rs",
    "ab",
    "b",
];

fn changed(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|p| (*p).to_owned()).collect()
}

#[test]
fn any_matches_gives_the_answer_of_matching_every_path() {
    for n in 0..=PATHS.len() {
        // Every prefix of the list, so that each pattern is tried with and without the path it
        // names.
        let paths = changed(&PATHS[..n]);
        let index = ChangedPaths::new(&paths);
        for pattern in PATTERNS {
            let expected = paths.iter().any(|p| path_matches(pattern, p));
            assert_eq!(
                index.any_matches(pattern),
                expected,
                "{pattern:?} against {paths:?}"
            );
        }
    }
}

#[test]
fn a_prefix_of_a_check_name_is_found_only_at_a_separator() {
    let index = ChangedPaths::new(&changed(&["tools/tests/test_a.py", "data"]));
    assert!(index.holds_prefix_of("tools/tests/test_a.py::one"));
    assert!(index.holds_prefix_of("tools/tests/test_a.py"));
    assert!(index.holds_prefix_of("data/x.json"));
    assert!(!index.holds_prefix_of("tools/tests/test_a.pyc"));
    assert!(!index.holds_prefix_of("database"));
    assert!(!index.holds_prefix_of(""));
}

#[test]
fn touches_gives_the_answer_of_touched() {
    let graph = graph();
    let patterns = [
        vec![InputPattern::Crate("app".to_owned())],
        vec![InputPattern::Crate("base".to_owned())],
        vec![InputPattern::CrateLib("app".to_owned())],
        vec![InputPattern::CrateLib("core".to_owned())],
        vec![InputPattern::CrateClosure],
        vec![InputPattern::Path("a/**/d.rs".to_owned())],
        vec![InputPattern::Path("nothing".to_owned())],
    ];
    for n in 0..=PATHS.len() {
        let paths = changed(&PATHS[..n]);
        let index = ChangedPaths::new(&paths);
        for patterns in &patterns {
            let expected = !touched(patterns, &graph, &paths).unwrap().is_empty();
            assert_eq!(
                touches(patterns, &graph, &index).unwrap(),
                expected,
                "{patterns:?} against {paths:?}"
            );
        }
    }
    let unknown = [InputPattern::Crate("gone".to_owned())];
    assert!(touches(&unknown, &graph, &ChangedPaths::new(&[])).is_err());
}

/// Testing one pattern against a change costs a lookup, not a visit to each changed path.
#[test]
fn a_pattern_is_tested_without_visiting_every_changed_path() {
    let paths: Vec<String> = (0..10_000)
        .map(|i| format!("src/m{}/f{i}.rs", i % 100))
        .collect();
    let index = ChangedPaths::new(&paths);
    let before = crate::inputs::matches_tried();
    assert!(index.any_matches("src/m7/f7.rs"));
    assert!(!index.any_matches("other/**"));
    assert!(index.any_matches("src/*/f9999.rs"));
    assert!(!index.any_matches("src/m1/*.py"));
    assert!(index.holds_prefix_of("src/m3/f3.rs::a_test"));
    assert!(crate::inputs::matches_tried() - before < 300);
}

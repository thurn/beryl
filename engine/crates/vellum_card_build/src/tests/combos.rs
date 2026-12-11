use crate::combos::combos_source;

use super::Scratch;

#[test]
fn a_missing_combos_directory_makes_an_empty_table() {
    let scratch = Scratch::new("combos-missing");
    let source = combos_source(&scratch.0.join("combos"), &scratch.0).unwrap();
    assert!(source.contains("pub static COMBOS: &[&vellum_card::ComboDef] = &[\n];"));
}

#[test]
fn each_combo_file_is_a_module_in_the_table_and_its_card_names_are_constants() {
    let scratch = Scratch::new("combos-files");
    scratch.write("src/combos/b_loop.rs", "card: Card::Counterspell,");
    scratch.write(
        "src/combos/a_loop.rs",
        "card: Card::AncestralRecall, Card::Counterspell",
    );
    scratch.write("src/combos/notes.txt", "Card::Island");
    let out = scratch.0.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let source = combos_source(&scratch.0.join("src/combos"), &out).unwrap();
    assert!(source.contains("#[path = \"../src/combos\"]"), "{source}");
    assert!(
        source.contains("    pub mod a_loop;\n    pub mod b_loop;\n"),
        "{source}"
    );
    assert!(source.contains("&combos::a_loop::COMBO,\n    &combos::b_loop::COMBO,\n];"));
    assert!(
        source.contains(
            "pub const AncestralRecall: &str = vellum_card_names::names::ANCESTRAL_RECALL;"
        )
    );
    assert_eq!(source.matches("pub const Counterspell").count(), 1);
    assert!(!source.contains("Island"), "{source}");
}

#[test]
fn a_combo_file_whose_name_is_no_module_fails_the_build() {
    let scratch = Scratch::new("combos-bad-name");
    scratch.write("combos/Big-Loop.rs", "");
    let error = combos_source(&scratch.0.join("combos"), &scratch.0).unwrap_err();
    assert!(error.contains("snake_case"), "{error}");
}

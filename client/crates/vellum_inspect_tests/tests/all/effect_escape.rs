use vellum_inspect::cli::main;

#[test]
fn effect_story_loads_the_definition() {
    let args = ["tree", "story/kit_fx/escape", "--at", "200ms"].map(str::to_owned);
    let ran = main(&args);
    assert_eq!(ran.code, 0, "{}", ran.stderr);
}

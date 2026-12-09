//! The build script's scanner, fed synthetic Fluent text.

use crate::scan_source::{constructors, scan};

/// Each id with its parameters, each marked `true` when it is a number.
type Params = Vec<(String, Vec<(String, bool)>)>;

fn params(text: &str) -> Result<Params, String> {
    let messages = scan("test.ftl", text)?;
    let built = constructors(&messages)?;
    Ok(built.into_iter().map(|c| (c.key, c.params)).collect())
}

fn param(name: &str, numeric: bool) -> (String, bool) {
    (name.to_owned(), numeric)
}

#[test]
fn variables_selectors_attributes_and_quoted_braces_are_found() {
    let text = r#"
### A file comment.
# A message comment.
cost = Pay { "{T}" } and { $mana } for { $name }:
    { $count ->
        [one] one { $what }
       *[other] { $count } { $what }s
    }
    .title = { NUMBER($most) ->
        [one] One
       *[other] Many
    }
"#;
    assert_eq!(
        params(text).unwrap(),
        [
            (
                "cost".into(),
                vec![
                    param("mana", false),
                    param("name", false),
                    param("count", true),
                    param("what", false)
                ]
            ),
            ("cost.title".into(), vec![param("most", true)]),
        ]
    );
}

#[test]
fn a_referenced_message_s_variables_are_taken_by_the_referrer() {
    let text = "outer = Then { inner }\ninner = { $player } wins\n";
    assert_eq!(
        params(text).unwrap(),
        [
            ("outer".into(), vec![param("player", false)]),
            ("inner".into(), vec![param("player", false)])
        ]
    );
}

#[test]
fn a_client_variable_is_left_out() {
    let text = "# client: picked, of\nsubmit = Submit { $picked } of { $of } { $what }\n";
    assert_eq!(
        params(text).unwrap(),
        [("submit".into(), vec![param("what", false)])]
    );
}

#[test]
fn a_variable_that_only_the_client_supplies_through_a_reference_fails() {
    let text = "outer = Chosen: { inner }\n# client: picked\ninner = { $picked } picked\n";
    let error = params(text).unwrap_err();
    assert!(
        error.contains("`outer`") && error.contains("$picked"),
        "{error}"
    );
}

#[test]
fn a_client_declaration_the_message_does_not_use_fails() {
    let error = params("# client: picked\nsubmit = Submit\n").unwrap_err();
    assert!(
        error.contains("`submit`") && error.contains("$picked"),
        "{error}"
    );
}

#[test]
fn a_reference_to_an_undefined_message_fails() {
    let error = params("outer = { missing }\n").unwrap_err();
    assert!(error.contains("`missing`"), "{error}");
}

#[test]
fn an_unclosed_placeable_fails() {
    let error = scan("test.ftl", "broken = { $count\n").unwrap_err();
    assert!(error.contains("broken"), "{error}");
}

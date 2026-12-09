//! English from the compiled-in files, which must read exactly as the client's old text.

use vellum_messages::{Arg, ArgName, Msg};
use vellum_words::Words;

#[test]
fn formats_the_compiled_english() {
    let words = Words::english();
    assert_eq!(words.format(&Msg::prompt_pass()), "Pass");
    assert_eq!(
        words.format(&Msg::prompt_discard_cards(1)),
        "Discard a card."
    );
    assert_eq!(
        words.format(&Msg::prompt_discard_cards(2)),
        "Discard 2 cards."
    );
    assert_eq!(
        words.format(&Msg::prompt_discard_optional_title(3)),
        "Discard up to 3 cards?"
    );
    assert_eq!(
        words.format(&Msg::prompt_discard_optional_decline()),
        "Decline"
    );
    assert_eq!(words.format(&Msg::Literal("Llanowar".into())), "Llanowar");
}

/// Fluent would otherwise wrap each variable's value in U+2068 and U+2069.
#[test]
fn variables_are_not_wrapped_in_isolation_marks() {
    let words = Words::english();
    let text = words.format(&Msg::log_plays_first("Opponent"));
    assert_eq!(text, "Opponent plays first");
    let dealt = words.format(&Msg::log_dealt(Arg::Text("You".into())));
    assert_eq!(dealt, "Dealt opening hands. You plays first");
}

#[test]
fn the_client_adds_arguments_at_format_time() {
    let words = Words::english();
    let submit = Msg::prompt_submit();
    assert_eq!(
        words.format_with(&submit, &[(ArgName::Picked, Arg::Number(2))]),
        "Submit 2"
    );
    // The cache keeps the two apart.
    assert_eq!(
        words.format_with(&submit, &[(ArgName::Picked, Arg::Number(0))]),
        "Submit 0"
    );
    words.clear_cache();
    assert_eq!(
        words.format_with(&submit, &[(ArgName::Picked, Arg::Number(2))]),
        "Submit 2"
    );
}

#[test]
fn a_nested_message_is_formatted_first() {
    let words = Words::english();
    let message = Msg::error_save_joined_table(Msg::hud_library());
    assert_eq!(
        words.format(&message),
        "Could not save the joined table: Library"
    );
}

#[test]
fn a_list_of_alternatives_leaves_out_empty_items() {
    let words = Words::english();
    let colors = |first: Msg, second: Msg| Msg::prompt_candidate_colors(first, second, "", "", "");
    let blue = colors(Msg::prompt_candidate_blue(), Msg::literal(""));
    assert_eq!(
        words.format(&Msg::prompt_candidate_exile_colored(blue)),
        "exile a blue card"
    );
    let two = colors(Msg::prompt_candidate_white(), Msg::prompt_candidate_blue());
    assert_eq!(words.format(&two), "white or blue");
}

#[test]
fn english_operations_match_the_client() {
    let words = Words::english();
    let items = |names: &[&str]| names.iter().map(|&n| n.to_owned()).collect::<Vec<_>>();
    // `listed` in the client's log lines.
    assert_eq!(words.list(&[]), "");
    assert_eq!(words.list(&items(&["a"])), "a");
    assert_eq!(words.list(&items(&["a", "b"])), "a and b");
    assert_eq!(words.list(&items(&["a", "b", "c"])), "a, b and c");
    assert_eq!(words.list_or(&items(&["a", "b"])), "a or b");
    assert_eq!(words.list_or(&items(&["a", "b", "c"])), "a, b or c");
    assert_eq!(words.signed(3), "+3");
    assert_eq!(words.signed(0), "0");
    assert_eq!(words.signed(-3), "\u{2212}3");
    assert_eq!(words.signed(i64::MIN), "\u{2212}9,223,372,036,854,775,808");
    assert_eq!(words.number(12_345), "12,345");
    assert_eq!(words.possessive("Opponent", '\''), "Opponent's");
    assert_eq!(words.possessive("Opponent", '’'), "Opponent’s");
    assert_eq!(words.lower("Your Turn"), "your turn");
    assert_eq!(words.upper("Your Turn"), "YOUR TURN");
}

/// The compiled-in files are the ones `vellum_messages` generates its ids from.
#[test]
fn every_english_file_is_compiled_in() {
    let words = Words::english();
    let compiled: Vec<&str> = Words::english_files().collect();
    assert_eq!(
        compiled,
        vellum_messages::FILES,
        "vellum_words' compiled-in list (`ENGLISH` in src/bundle.rs) differs from data/words/en-US"
    );
    // Every id has English text, so none formats as its own id.
    for &id in vellum_messages::MessageId::ALL {
        let text = words.format(&Msg::Id(id, Vec::new()));
        assert_ne!(text, id.as_str(), "no English text for {}", id.as_str());
    }
}

#[test]
fn words_are_shared_between_threads() {
    fn shared<T: Send + Sync + Clone>() {}
    shared::<Words>();
    let words = Words::english();
    let other = words.clone();
    let text = std::thread::spawn(move || other.format(&Msg::prompt_pass()))
        .join()
        .expect("the thread formats");
    assert_eq!(text, words.format(&Msg::prompt_pass()));
}

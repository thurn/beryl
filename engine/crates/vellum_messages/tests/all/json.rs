use vellum_messages::{Arg, Msg};

fn round_trip(msg: &Msg) -> String {
    let json = serde_json::to_string(msg).unwrap();
    assert_eq!(&serde_json::from_str::<Msg>(&json).unwrap(), msg, "{json}");
    json
}

#[test]
fn a_message_is_its_id_and_an_argument_map() {
    assert_eq!(
        round_trip(&Msg::prompt_discard_cards(2)),
        r#"{"id":"prompt-discard-cards","args":{"count":2}}"#
    );
    assert_eq!(round_trip(&Msg::prompt_pass()), r#"{"id":"prompt-pass"}"#);
}

#[test]
fn nested_messages_text_and_literals_round_trip() {
    round_trip(&Msg::log_dealt(Msg::Literal("Opponent".into())));
    round_trip(&Msg::log_dealt("Opponent"));
    round_trip(&Msg::log_dealt(Msg::log_plays_first(Arg::Number(1))));
    assert_eq!(round_trip(&Msg::Literal("Pass".into())), r#""Pass""#);
}

#[test]
fn a_bare_string_reads_as_a_literal() {
    assert_eq!(
        serde_json::from_str::<Msg>(r#""Discard a card.""#).unwrap(),
        Msg::Literal("Discard a card.".into())
    );
}

#[test]
fn an_unknown_id_is_refused() {
    let error = serde_json::from_str::<Msg>(r#"{"id":"prompt-nothing"}"#).unwrap_err();
    assert!(error.to_string().contains("prompt-nothing"), "{error}");
}

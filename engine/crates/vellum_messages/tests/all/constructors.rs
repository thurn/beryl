use vellum_messages::{Arg, ArgName, FILES, MessageId, Msg};

#[test]
fn a_message_without_variables_has_a_constructor_without_arguments() {
    assert_eq!(
        Msg::prompt_pass(),
        Msg::Id(MessageId::PromptPass, Vec::new())
    );
}

#[test]
fn a_plural_message_takes_its_count_as_a_number() {
    assert_eq!(
        Msg::prompt_discard_cards(2),
        Msg::Id(
            MessageId::PromptDiscardCards,
            vec![(ArgName::Count, Arg::Number(2))]
        )
    );
}

#[test]
fn each_attribute_has_its_own_id_and_constructor() {
    assert_eq!(
        Msg::prompt_discard_optional_title(1),
        Msg::Id(
            MessageId::PromptDiscardOptionalTitle,
            vec![(ArgName::Most, Arg::Number(1))]
        )
    );
    assert_eq!(
        MessageId::PromptDiscardOptionalDecline.as_str(),
        "prompt-discard-optional.decline"
    );
}

#[test]
fn a_client_variable_is_left_out_of_the_constructor() {
    assert_eq!(
        Msg::prompt_submit(),
        Msg::Id(MessageId::PromptSubmit, Vec::new())
    );
}

#[test]
fn a_nested_message_s_variables_are_the_referrer_s_too() {
    assert_eq!(
        Msg::log_dealt("Opponent"),
        Msg::Id(
            MessageId::LogDealt,
            vec![(ArgName::Player, Arg::Text("Opponent".into()))]
        )
    );
}

#[test]
fn ids_and_argument_names_parse_back() {
    for id in MessageId::ALL {
        assert_eq!(MessageId::parse(id.as_str()), Some(*id));
    }
    for name in ArgName::ALL {
        assert_eq!(ArgName::parse(name.as_str()), Some(*name));
    }
    assert_eq!(MessageId::parse("prompt-nothing"), None);
}

#[test]
fn the_file_list_names_every_area() {
    for area in ["prompts", "table", "log", "hud", "screens", "errors"] {
        assert!(
            FILES.contains(&format!("{area}.ftl").as_str()),
            "{area}.ftl"
        );
    }
}

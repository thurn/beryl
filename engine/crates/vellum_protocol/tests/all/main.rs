#[path = "../../src/wire_fingerprint.rs"]
mod wire_fingerprint;
#[path = "../../wire_schema.rs"]
mod wire_schema;

fn fingerprint(source: &str) -> u64 {
    wire_schema::fingerprint(0xcbf2_9ce4_8422_2325, source).unwrap()
}

#[test]
fn serde_names_and_types_affect_the_wire_fingerprint() {
    let action = r#"#[derive(Serialize, Deserialize)]
        enum Action { Draw { #[serde(rename = "seat")] player: u8 } }"#;
    let baseline = fingerprint(action);
    assert_ne!(
        fingerprint(&action.replace("\"seat\"", "\"player\"")),
        baseline
    );
    assert_ne!(fingerprint(&action.replace("u8", "u32")), baseline);
}

#[test]
fn documentation_and_trailing_derive_commas_do_not_affect_the_wire_fingerprint() {
    let documented = r"//! Module docs.
        #[derive(Serialize, Deserialize,)]
        enum Message {
            /// Variant docs.
            Update(u32),
        }";
    let rust = "#[derive(Serialize, Deserialize)] enum Message { Update(u32), }";
    assert_eq!(fingerprint(documented), fingerprint(rust));
}

#[test]
fn the_wire_hash_covers_additional_definitions() {
    use vellum_protocol::{WIRE_HASH, wire_hash};

    assert_eq!(WIRE_HASH.len(), 16);
    assert!(WIRE_HASH.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_eq!(wire_hash(&[]), WIRE_HASH);
    assert_ne!(wire_hash(&["action"]), WIRE_HASH);
    assert_ne!(
        wire_hash(&["action", "lobby"]),
        wire_hash(&["action", "log"])
    );
    assert_ne!(wire_hash(&["act", "ion"]), wire_hash(&["action"]));
}

#[test]
fn each_prompt_purpose_round_trips_as_its_name() {
    use vellum_messages::Msg;
    use vellum_protocol::prompt::{PartName, PromptView, Purpose, ShapeBody, Words};

    for &purpose in Purpose::ALL {
        let view = PromptView {
            revision: 0,
            purpose,
            part: PartName::Pick,
            title: Msg::default(),
            subtitle: Msg::default(),
            words: Words::default(),
            count: None,
            about: Vec::new(),
            from: None,
            marks: Vec::new(),
            unmarked_clicks: Vec::new(),
            previews: Vec::new(),
            buttons: Vec::new(),
            body: ShapeBody::Candidates,
        };
        let json = serde_json::to_value(&view).unwrap();
        assert_eq!(json["purpose"], purpose.name());
        assert_eq!(
            serde_json::from_value::<PromptView>(json).unwrap().purpose,
            purpose
        );
    }
}

/// A prompt view as the session wrote it when its wording was plain strings, as recordings made
/// then hold it, reads back with each string as a literal message.
#[test]
fn a_prompt_view_with_plain_strings_reads_as_literals() {
    use vellum_messages::Msg;
    use vellum_protocol::prompt::{PromptView, ShapeBody};

    let json = r#"{
        "revision": 2,
        "purpose": "search",
        "part": "pick",
        "title": "Choose a color",
        "subtitle": "Click an option below to select it.",
        "words": {
            "confirm": "Done", "counted": "Find {picked}/{of}", "decline": "Find Nothing",
            "yes": "", "no": "", "auto": "Auto Pay", "cancel": "Cancel",
            "piles": ["Bottom", "Top"]
        },
        "count": null,
        "about": [],
        "from": null,
        "marks": [],
        "buttons": [{
            "id": {"kind": "decline"}, "label": "Next", "caption": "To Main 2",
            "enabled": true, "primary": true
        }],
        "body": {"shape": "catalog", "entries": ["White", "Blue"], "chosen": 1}
    }"#;
    let view: PromptView = serde_json::from_str(json).unwrap();
    assert_eq!(view.title, Msg::literal("Choose a color"));
    assert_eq!(
        view.subtitle,
        Msg::literal("Click an option below to select it.")
    );
    assert_eq!(view.words.counted, Msg::literal("Find {picked}/{of}"));
    assert_eq!(view.words.yes, Msg::default());
    assert_eq!(
        view.words.piles,
        [Msg::literal("Bottom"), Msg::literal("Top")]
    );
    assert_eq!(view.buttons[0].label, Msg::literal("Next"));
    assert_eq!(view.buttons[0].caption, Msg::literal("To Main 2"));
    let ShapeBody::Catalog { entries, .. } = &view.body else {
        panic!("a catalog: {:?}", view.body);
    };
    assert_eq!(entries, &[Msg::literal("White"), Msg::literal("Blue")]);
    assert_eq!(
        view.to_string().lines().next(),
        Some("pick search: Choose a color")
    );

    // An empty subtitle stays off the wire, as it did when it was a string.
    let mut quiet = view;
    quiet.subtitle = Msg::default();
    let written = serde_json::to_value(&quiet).unwrap();
    assert!(written.get("subtitle").is_none(), "{written}");
}

mod side;

/// A request from before `StartRequest::deck` existed names no deck, and plays a random one.
#[test]
fn a_start_request_with_no_deck_names_the_random_deck() {
    let request: vellum_protocol::StartRequest =
        serde_json::from_str(r#"{"agent":"greedy","seed":7}"#).unwrap();
    assert_eq!(request.deck, vellum_protocol::RANDOM_DECK);
}

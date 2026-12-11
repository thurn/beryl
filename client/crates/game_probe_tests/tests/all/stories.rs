use game_probe::story::{Body, Capture, SettingsStory, Story};
use vellum_protocol::protocol::{CardType, ObjectId, Side, Status, ZoneName};
use vellum_protocol::script::Act;
use vellum_protocol::testing::{ScriptBuilder, object};

#[test]
fn a_table_story_expands_card_lines_and_plays_a_script_into_a_prompt() {
    let mut island = object(
        ObjectId(8),
        ZoneName::Battlefield,
        Side::YOU,
        Some("Island"),
    );
    island.types = vec![CardType::Land];
    island.tapped = true;
    let script = ScriptBuilder::default()
        .beat([Act::Tap { object: island }])
        .build();
    let script = serde_json::to_string(&script).unwrap();
    let source = format!(
        r#"story table 1600x900 desktop
life yours 14
life theirs 9
  card "Island" #8 battlefield.yours.lands 12,15 70x98 interactive note("two words")
card "Forest {{n}}" #100 battlefield.theirs.lands tapped x40
card #45 hand.theirs
card "Spell" #49 stack.theirs
ability 10 {{"kind":"ability","source":8,"ability":0,"granted":false,"name":"Island","triggered":true,"nth":0,"controller":"you","targets":[],"x":0}}
prompt {{"id":{{"session":1,"seq":1}},"kind":"priority","prompt":{{"revision":0,"purpose":"choose","part":"pick","title":"Choose a card","words":{{"confirm":"","counted":"","decline":"","yes":"","no":"","auto":"","cancel":"","piles":["",""]}},"about":[],"marks":[],"previews":[],"buttons":[],"body":{{"shape":"candidates"}}}},"candidates":[],"halt":false,"cancellable":false,"undo":0,"undoDepth":0,"refused":[]}}
script {script}
"#
    );
    let story = Story::parse(&source).unwrap();
    let Body::Table(table) = story.body else {
        panic!("expected a table story");
    };
    let [start, end] = table.views.as_slice() else {
        panic!("a script adds a view");
    };
    assert_eq!(start.players.you().life, 14);
    assert_eq!(start.players.at(Side::OPPONENT).life, 9);
    assert_eq!(start.objects[0].slot, ObjectId(8));
    assert!(!start.objects[0].tapped);
    assert_eq!(start.objects[0].note.as_deref(), Some("two words"));
    assert_eq!(start.objects[40].name.as_deref(), Some("Forest 40"));
    assert_eq!(start.objects[40].slot, ObjectId(139));
    assert_eq!(start.objects[41].name, None);
    assert_eq!(start.objects[42].controller, Side::OPPONENT);
    assert_eq!(start.stack.len(), 2);
    assert_eq!(
        start
            .script
            .as_ref()
            .unwrap()
            .reset
            .as_ref()
            .unwrap()
            .abilities,
        [10]
    );
    assert!(
        end.objects
            .iter()
            .any(|card| card.slot == ObjectId(8) && card.tapped)
    );
    let Status::Deciding { decision } = &end.status else {
        panic!("the final view should open the prompt");
    };
    assert_eq!(decision.prompt.title, "Choose a card");
    let capture = Capture {
        source: "authored".to_owned(),
        at: 101,
        seat: Side::YOU,
        scale: 1.0,
        catch_up: true,
        messages: table.messages(),
        story_catalog: None,
        end_press: Some("button \"View Table\"".to_owned()),
        actions: Vec::new(),
    };
    assert_eq!(capture.messages.len(), 3);
    let written = capture.write(story.header, None, None).unwrap();
    assert!(written.contains("card \"Island\" #8 battlefield.yours.lands tapped |"));
    assert_eq!(
        Story::parse(&written).unwrap().body,
        Body::Capture {
            feature: None,
            capture
        }
    );
}

#[test]
fn a_settings_story_round_trips_editable_feature_inputs() {
    let source = "story feature 393x759 phone\nfeature settings\nscreen game\nconfirm-concede true\ngame-over false\nmusic 19\nmuted true\ngraphics enhanced\nenhanced-available false\nkey-binding confirm none\nbutton-binding cancel south\n";
    let story = Story::parse(source).unwrap();
    let Body::Settings(settings) = &story.body else {
        panic!("expected settings");
    };
    assert_eq!(
        settings,
        &SettingsStory {
            screen: Some("game".to_owned()),
            confirm_concede: true,
            music: Some(19),
            muted: Some(true),
            graphics: Some("enhanced".to_owned()),
            enhanced_available: Some(false),
            input: kit_scene::rebinds::Overrides {
                keyboard: [("confirm".to_owned(), None)].into(),
                controller: [("cancel".to_owned(), Some("south".to_owned()))].into(),
            },
            ..SettingsStory::default()
        }
    );
    assert_eq!(
        Story::parse(&settings.write(story.header, None)).unwrap(),
        story
    );
}

#[test]
fn invalid_card_ids_report_the_responsible_line() {
    let source = "story table 1600x900 desktop\ncard \"Island\" #8 hand.yours x2\ncard \"Plains\" #9 stack\n";
    assert_eq!(
        Story::parse(source).unwrap_err(),
        "line 3: card id #9 is already used"
    );
}

#[test]
fn a_settings_story_round_trips_every_setting() {
    let source = "story feature 1280x800 desktop\nfeature settings\nscreen start\ntab graphics\nconfirm-concede false\ngame-over false\ninfo quality\nlanguages-open true\nmaster 40\nmusic 19\neffects 80\nmuted false\nmute-in-background false\nfull-control true\nauto-tap false\nauto-order false\nauto-replacement false\ncollect-crash-reports true\ncollect-gameplay-logs true\ncolourblind true\nfps-monitor true\ngraphics baseline\nlocale german\nfps-limit 60\nwindow-mode windowed\nrender-scale 85\nwindow-size 1500x1000\nfont-scale 150\nreduce-motion off\n";
    let story = Story::parse(source).unwrap();
    let Body::Settings(settings) = &story.body else {
        panic!("expected settings");
    };
    assert_eq!(settings.tab.as_deref(), Some("graphics"));
    assert!(settings.languages_open);
    assert_eq!(settings.info.as_deref(), Some("quality"));
    assert_eq!(settings.master, Some(40));
    assert_eq!(settings.mute_in_background, Some(false));
    for value in [
        settings.auto_tap,
        settings.auto_order,
        settings.auto_replacement,
    ] {
        assert_eq!(value, Some(false));
    }
    for value in [
        settings.collect_crash_reports,
        settings.collect_gameplay_logs,
        settings.colourblind,
    ] {
        assert_eq!(value, Some(true));
    }
    for (key, value) in [
        ("graphics", "baseline"),
        ("locale", "german"),
        ("fps-limit", "60"),
        ("window-mode", "windowed"),
        ("render-scale", "85"),
        ("window-size", "1500x1000"),
        ("font-scale", "150"),
        ("reduce-motion", "off"),
    ] {
        assert_eq!(settings.choice(key), Some(value), "{key}");
    }
    let written = settings.write(story.header, None);
    assert_eq!(written, source);
    assert_eq!(Story::parse(&written).unwrap(), story);
    for line in [
        "locale klingon",
        "window-size 0x720",
        "fps-limit 45",
        "tab unknown",
        "languages-open maybe",
    ] {
        let bad = format!("story feature 1280x800 desktop\nfeature settings\n{line}\n");
        assert!(Story::parse(&bad).is_err(), "{line}");
    }
}
#[test]
fn table_story_accepts_colourblind_header_key() {
    let source = "story table 1440x900 desktop\ncolourblind on\ncard \"Serra Angel\" #8 battlefield.yours.creatures stats(4/4)\n";
    let story = Story::parse(source).unwrap();
    let Body::Table(table) = story.body else {
        panic!("expected a table story");
    };
    assert!(table.extra.iter().any(|message| matches!(
        message,
        vellum_protocol::ipc::FixtureMessage::Event { event, payload }
            if event == "vellum-client-colourblind" && payload == &serde_json::Value::Bool(true)
    )));
    assert!(Story::parse("story table 1440x900 desktop\ncolourblind maybe\n").is_err());
}

#[test]
fn story_header_accepts_font_scale() {
    let source = "story feature 1280x800 desktop\nfont-scale 150\nfeature settings\nscreen start\n";
    let story = Story::parse(source).expect("valid font-scale header");
    assert_eq!(story.font_scale, Some(150));

    let bad = "story feature 1280x800 desktop\nfont-scale 125\nfeature settings\nscreen start\n";
    let why = Story::parse(bad).unwrap_err();
    assert!(why.contains("font-scale"), "{why}");
}

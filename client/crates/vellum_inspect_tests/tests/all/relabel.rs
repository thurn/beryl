//! `just client relabel`: recorded English becomes message ids where the protocol holds a
//! message, and stays as it is where the text is data or the field holds a string.

use vellum_inspect::relabel::{self, Matcher, Report};
use vellum_messages::Msg;
use vellum_protocol::AgentView;
use vellum_protocol::ipc::FixtureMessage;
use vellum_words::Words;

/// A story with a recorded `list_agents` answer, whose agents' titles and descriptions are
/// messages and whose names are strings.
const STORY: &str = concat!(
    "story feature 1600x900 desktop\n",
    "// Agents recorded before message ids.\n",
    "feature table\n",
    "replay\n",
    r#"message {"kind":"response","command":"list_agents","value":["#,
    r#"{"name":"Cancel","title":"Keep or mulligan?","description":"Keep 7"},"#,
    r#"{"name":"lapse","title":"Memory Lapse","description":"Undid: Drew a card"}]}"#,
    "\n",
);

fn agents(story: &str) -> Vec<AgentView> {
    let line = story
        .lines()
        .find_map(|line| line.strip_prefix("message "))
        .expect("the story has a message line");
    let FixtureMessage::Response { value, .. } =
        serde_json::from_str(line).expect("the line reads as a fixture message")
    else {
        panic!("the line is a response");
    };
    serde_json::from_value(value).expect("the answer reads as agents")
}

#[test]
fn recorded_english_becomes_message_ids_and_data_stays_text() {
    let matcher = Matcher::english();
    let mut report = Report::default();
    let rewritten = relabel::story(&matcher, STORY, &mut report).expect("the story reads");
    let agents = agents(&rewritten);

    // A fixed title, a title with a number, and a message nested in another.
    assert_eq!(agents[0].title, Msg::prompt_mulligan_title());
    assert_eq!(agents[0].description, Msg::prompt_candidate_keep(7_i64));
    assert_eq!(
        agents[1].description,
        Msg::table_log_undid(Msg::table_log_drew(Msg::table_log_a_card()))
    );
    // A card's name matches no message, and a name is a `String` field, which refuses a
    // message even where its text is one ("Cancel").
    assert_eq!(agents[1].title, Msg::literal("Memory Lapse"));
    assert_eq!(agents[0].name, "Cancel");
    assert_eq!(report.rewritten, 3);

    // The English reads as it did, and every other line is kept.
    let words = Words::english();
    let before = self::agents(STORY);
    for (old, new) in before.iter().zip(&agents) {
        assert_eq!(words.format(&new.title), words.format(&old.title));
        assert_eq!(
            words.format(&new.description),
            words.format(&old.description)
        );
    }
    let kept = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|line| !line.starts_with("message "))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(kept(&rewritten), kept(STORY));

    // A second run finds nothing left to rewrite.
    let mut again = Report::default();
    let twice = relabel::story(&matcher, &rewritten, &mut again).expect("the story reads");
    assert_eq!(twice, rewritten);
    assert_eq!(again.rewritten, 0);
}

#[test]
fn an_old_count_template_becomes_the_message_the_client_counts() {
    let matcher = Matcher::english();
    // The old client filled `{picked}` and `{s}` itself; the message selects its plural.
    let found = matcher.messages("{picked} Blocker{s}");
    assert!(
        found
            .iter()
            .any(|candidate| candidate.msg == Msg::prompt_block_picked()),
        "{found:?}"
    );
}

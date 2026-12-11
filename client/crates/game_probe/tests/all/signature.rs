use game_probe::signature::{Measure, Signature};
use game_table::table::Window;
use vellum_messages::Msg;
use vellum_protocol::GameUpdate;
use vellum_protocol::ipc::FixtureMessage;
use vellum_protocol::prompt::{Purpose, ShapeBody};
use vellum_protocol::protocol::{
    Candidate, CandidateView, Combat, DecisionId, DecisionView, Kind, ObjectId, PowerToughness,
    SessionId, Side, Status, Step, ZoneName,
};
use vellum_protocol::testing::{self, ScriptBuilder, ViewBuilder};

fn moment(name: &str, title: &str, candidates: &[u16], tapped: bool) -> GameUpdate {
    let mut builder = ViewBuilder::new();
    builder.card(ZoneName::Battlefield, Side::YOU, name).tapped = tapped;
    builder.card(ZoneName::Battlefield, Side::OPPONENT, "Forest");
    let mut update = builder.update();
    let prompt = testing::prompt(Purpose::Choose, title, Vec::new(), ShapeBody::Candidates);
    update.view.status = Status::Deciding {
        decision: DecisionView {
            id: DecisionId {
                session: SessionId(1),
                seq: 1,
            },
            kind: Kind::Priority,
            prompt: Box::new(prompt),
            candidates: candidates
                .iter()
                .map(|&slot| CandidateView {
                    label: Msg::literal("Choose this card"),
                    option: Candidate::Object {
                        slot: ObjectId(slot),
                    },
                    payments: Vec::new(),
                    blocks: Vec::new(),
                    nth: None,
                    text: None,
                    targets: Vec::new(),
                })
                .collect(),
            resolving: None,
            pass_to: None,
            pass_on: None,
            source: None,
            halt: false,
            cancellable: false,
            undo: 0,
            undo_depth: 0,
            refused: Vec::new(),
            acting_for: None,
            combos: Vec::new(),
        },
    };
    update
}

fn signature(update: &GameUpdate) -> Signature {
    Measure::new(&crate::test_data::data(), &[Window::default()])
        .recording(&[FixtureMessage::game_update(update)])
        .unwrap()
}

#[test]
fn renaming_a_card_without_changing_the_layout_keeps_the_signature() {
    assert_eq!(
        signature(&moment("Island", "Choose Island", &[0], false)),
        signature(&moment("Plains", "Choose Plains", &[0], false))
    );
}

#[test]
fn mana_symbols_with_different_names_take_the_same_prompt_space() {
    let prompt = |symbol| format!("Pay {}", [symbol; 12].join(" "));
    assert_eq!(
        signature(&moment("Island", &prompt("{1}"), &[0], false)),
        signature(&moment("Island", &prompt("{W/U}"), &[0], false)),
    );
}

#[test]
fn another_candidate_a_wrapped_title_and_a_tapped_card_each_change_the_signature() {
    let title = "Choose a card";
    let base = signature(&moment("Island", title, &[0], false));
    let wrapped = "Choose a card and read the text in this prompt before choosing another card and confirming the first selection.";
    assert_ne!(base, signature(&moment("Island", title, &[0, 1], false)));
    assert_ne!(base, signature(&moment("Island", wrapped, &[0], false)));
    assert_ne!(base, signature(&moment("Island", title, &[0], true)));
}

#[test]
fn battlefield_twins_and_tucked_cards_change_the_signature() {
    let mut builder = ViewBuilder::new();
    let host = builder
        .card(ZoneName::Battlefield, Side::YOU, "Island")
        .slot;
    let guest = builder
        .card(ZoneName::Battlefield, Side::YOU, "Plains")
        .slot;
    let separated = builder.update();
    let mut twins = separated.clone();
    twins.view.objects[usize::from(guest.0)].name = Some("Island".to_owned());
    assert_ne!(signature(&separated), signature(&twins));
    let mut tucked = separated.clone();
    tucked.view.objects[usize::from(guest.0)].attached_to = Some(host);
    assert_ne!(signature(&separated), signature(&tucked));
}

#[test]
fn changing_which_library_card_is_on_top_changes_the_signature() {
    let mut builder = ViewBuilder::new();
    builder.card(ZoneName::Library, Side::YOU, "Island");
    builder.card(ZoneName::Library, Side::YOU, "Plains").name = Some("Plains".to_owned());
    let original = builder.update();
    let mut swapped = original.clone();
    swapped.view.players.you_mut().library.swap(0, 1);
    assert_ne!(signature(&original), signature(&swapped));
}

#[test]
fn a_notice_pill_and_a_banner_have_different_signatures() {
    use vellum_protocol::script::{Act, Notice};

    let mut pill = ViewBuilder::new().update();
    pill.view.script = Some(
        ScriptBuilder::default()
            .beat([Act::Announce {
                notice: Notice::Scry {
                    player: Side::YOU,
                    top: 0,
                    bottom: 1,
                },
            }])
            .build(),
    );
    let mut banner = pill.clone();
    banner.view.script.as_mut().unwrap().beats[0][0].act = Act::Announce {
        notice: Notice::Shuffle,
    };
    assert_ne!(signature(&pill), signature(&banner));
}

#[test]
fn a_wider_or_lethal_incoming_damage_badge_changes_the_signature() {
    let mut builder = ViewBuilder::new();
    let attacker = builder.card(ZoneName::Battlefield, Side::YOU, "Attacker");
    attacker.pt = Some(PowerToughness {
        power: 2,
        toughness: 2,
    });
    attacker.combat = Some(Combat::Attacking {
        planeswalker: None,
        target_departed: None,
        blocked: false,
    });
    let mut base = builder.update();
    base.view.turn.step = Step::DeclareBlockers;
    base.view.players.at_mut(Side::OPPONENT).life = 19;

    let mut wider = base.clone();
    wider.view.objects[0].pt.as_mut().unwrap().power = 10;
    assert_ne!(signature(&base), signature(&wider));

    let mut lethal = base.clone();
    lethal.view.objects[0].pt.as_mut().unwrap().power = 19;
    assert_ne!(signature(&wider), signature(&lethal));
}

#[test]
fn large_counter_and_stat_values_change_the_signature() {
    let mut builder = ViewBuilder::new();
    let card = builder.card(ZoneName::Battlefield, Side::YOU, "Colossus");
    card.pt = Some(PowerToughness {
        power: 99,
        toughness: 99,
    });
    card.counters.push(vellum_protocol::protocol::CounterView {
        kind: vellum_protocol::protocol::Counter::Charge,
        count: 99,
    });
    let base = builder.update();

    let mut big_counter = base.clone();
    big_counter.view.objects[0].counters[0].count = 123_456;
    assert_ne!(signature(&base), signature(&big_counter));

    let mut big_pt = base.clone();
    big_pt.view.objects[0].pt = Some(PowerToughness {
        power: 123_456,
        toughness: 654_321,
    });
    assert_ne!(signature(&base), signature(&big_pt));
}

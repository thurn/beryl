//! Desktop game log layering and hit-testing over opening hands and eligible battlefield cards.
//!
//! Generic story checks do not toggle the desktop game log open during an opening hand or while a
//! targeting prompt marks a permanent in the log's column as eligible (K20).

use app_client::driver::{Page, Recording};
use kit_ui::input::Size;
use vellum_card_records::{TokenMakers, fixture_message};
use vellum_messages::Msg;
use vellum_protocol::ipc::FixtureMessage;
use vellum_protocol::prompt::{ButtonId, ButtonKind, Marked, PromptButton, Purpose, ShapeBody};
use vellum_protocol::protocol::{
    CardType, DecisionView, Facing, GameEvent, Kind, SharedPiles, Side, StackItem, Status,
    TargetRef, ZoneName,
};
use vellum_protocol::script::{Mark, Subject};
use vellum_protocol::testing::{self, ScriptBuilder, ViewBuilder};

use super::flat_layer::decision;

const WINDOW: Size = Size {
    width: 1440.0,
    height: 900.0,
};

fn mulligan_status() -> Status {
    let buttons = vec![
        PromptButton {
            id: ButtonId::Option { index: 0 },
            label: Msg::literal("Keep 7"),
            caption: Msg::default(),
            primary: true,
            enabled: true,
            kind: ButtonKind::Other,
        },
        PromptButton {
            id: ButtonId::Option { index: 1 },
            label: Msg::literal("Mulligan"),
            caption: Msg::default(),
            primary: false,
            enabled: true,
            kind: ButtonKind::Mulligan,
        },
    ];
    let prompt = testing::prompt(
        Purpose::Mulligan,
        "Keep or mulligan?",
        buttons,
        ShapeBody::Mode {
            about: Vec::new(),
            selection: None,
            displays: Vec::new(),
        },
    );
    Status::Deciding {
        decision: DecisionView {
            id: decision(),
            kind: Kind::Priority,
            candidates: Vec::new(),
            resolving: None,
            prompt: Box::new(prompt),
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
    }
}

#[test]
fn opening_hand_game_log_stays_reachable_and_clear_of_cards() {
    for shared in [false, true] {
        let mut builder = ViewBuilder::new();
        builder.script(ScriptBuilder::reset().build());
        for name in [
            "Plains",
            "Island",
            "Counterspell",
            "Swords to Plowshares",
            "Brainstorm",
            "Memory Lapse",
            "Dandân",
        ] {
            builder.card(ZoneName::Hand, Side::YOU, name);
        }
        let lib_a = builder.card(ZoneName::Library, Side::YOU, "Island").slot;
        let lib_b = builder.card(ZoneName::Library, Side::YOU, "Island").slot;
        let mut update = builder.update();
        update.view.turn.number = 0;
        update.view.turn.starting = Some(Side::YOU);
        update.view.status = mulligan_status();
        update.view.events = vec![GameEvent::LifeGain {
            player: Side::YOU,
            amount: 2,
        }];
        if shared {
            for object in &mut update.view.objects {
                if object.zone == ZoneName::Library {
                    object.facing = Facing::Down;
                    object.name = None;
                    object.zone_side = None;
                }
            }
            update.view.players.you_mut().library.clear();
            update.view.players.at_mut(Side::OPPONENT).library.clear();
            update.view.shared = Some(SharedPiles {
                library: vec![lib_a, lib_b],
                graveyard: Vec::new(),
            });
        }

        let mut messages = vec![FixtureMessage::game_update(&update)];
        messages.insert(0, fixture_message(&messages, TokenMakers::NONE));
        let mut page = Page::new(
            crate::test_data::data(),
            Recording(messages).into(),
            Side::YOU,
            WINDOW,
        )
        .unwrap();
        page.still();
        page.press("button \"Show log\"");
        page.still();
        page.find("list \"Game log\"");
        page.check();

        page.press("button \"Hide log\"");
        page.still();
        page.find("button \"Keep 7\"");
        page.check();
    }
}

#[test]
fn targeting_prompt_game_log_passes_overlap_and_reachability() {
    let mut builder = ViewBuilder::new();
    builder.script(ScriptBuilder::reset().build());
    let lib_a = builder.card(ZoneName::Library, Side::YOU, "Island").slot;
    let lib_b = builder.card(ZoneName::Library, Side::YOU, "Island").slot;
    let opp_island = {
        let card = builder.card(ZoneName::Battlefield, Side::OPPONENT, "Island");
        card.types = vec![CardType::Land];
        card.slot
    };
    builder
        .card(ZoneName::Battlefield, Side::YOU, "Island")
        .types = vec![CardType::Land];
    let mut update = builder.update();
    for object in &mut update.view.objects {
        if object.zone == ZoneName::Library {
            object.facing = Facing::Down;
            object.name = None;
            object.zone_side = None;
        }
    }
    update.view.players.you_mut().library.clear();
    update.view.players.at_mut(Side::OPPONENT).library.clear();
    update.view.shared = Some(SharedPiles {
        library: vec![lib_a, lib_b],
        graveyard: Vec::new(),
    });
    update.view.events = (1..=8)
        .map(|amount| GameEvent::LifeGain {
            player: Side::YOU,
            amount,
        })
        .collect();
    let mut prompt = testing::prompt(
        Purpose::Target,
        "Choose a target.",
        Vec::new(),
        ShapeBody::Pick {
            tray: Vec::new(),
            least: 1,
            most: 1,
            picked: Vec::new(),
            warned: Vec::new(),
            blocked: Vec::new(),
        },
    );
    prompt.marks = vec![Marked {
        on: Subject::Object { slot: opp_island },
        mark: Mark::Eligible,
    }];
    update.view.status = Status::Deciding {
        decision: DecisionView {
            id: decision(),
            kind: Kind::Target,
            candidates: Vec::new(),
            resolving: None,
            prompt: Box::new(prompt),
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

    let mut messages = vec![FixtureMessage::game_update(&update)];
    messages.insert(0, fixture_message(&messages, TokenMakers::NONE));
    let mut page = Page::new(
        crate::test_data::data(),
        Recording(messages).into(),
        Side::YOU,
        WINDOW,
    )
    .unwrap();
    page.still();
    page.press("button \"Show log\"");
    page.still();
    page.find("list \"Game log\"");
    page.check();

    page.press("button \"Hide log\"");
    page.still();
    page.check();
}

#[test]
fn shared_library_hover_while_log_open_hides_pile_count() {
    let mut builder = ViewBuilder::new();
    builder.script(ScriptBuilder::reset().build());
    let library: Vec<_> = (0..10)
        .map(|_| builder.card(ZoneName::Library, Side::YOU, "Island").slot)
        .collect();
    let chart = builder
        .card(ZoneName::Graveyard, Side::YOU, "Chart a Course")
        .slot;
    builder
        .card(ZoneName::Battlefield, Side::YOU, "Island")
        .types = vec![CardType::Land];
    let mut update = builder.update();
    for object in &mut update.view.objects {
        if object.zone == ZoneName::Library {
            object.facing = Facing::Down;
            object.name = None;
            object.zone_side = None;
        }
    }
    update.view.players.you_mut().library.clear();
    update.view.players.at_mut(Side::OPPONENT).library.clear();
    update.view.players.you_mut().graveyard.clear();
    update.view.shared = Some(SharedPiles {
        library,
        graveyard: vec![chart],
    });
    update.view.events = (0..10)
        .map(|_| GameEvent::ZoneChange {
            slot: chart,
            from: ZoneName::Stack,
            to: ZoneName::Graveyard,
            reason: vellum_protocol::protocol::Why::Resolve,
            library_top: None,
            count: 1,
        })
        .collect();

    let mut messages = vec![FixtureMessage::game_update(&update)];
    messages.insert(0, fixture_message(&messages, TokenMakers::NONE));
    let mut page = Page::new(
        crate::test_data::data(),
        Recording(messages).into(),
        Side::YOU,
        WINDOW,
    )
    .unwrap();
    page.still();
    page.press("button \"Show log\"");
    page.still();
    page.find("list \"Game log\"");
    // Hover the shared library pile while the desktop log panel is open.
    page.move_to(glam::Vec2::new(60.0, 430.0));
    page.still();
    assert!(page.try_find("text \"Library 10\"").is_err());
    page.check();
}

fn shared_metamorphose_yes_no_message(prompt_text: &str) -> FixtureMessage {
    let mut builder = ViewBuilder::new();
    builder.script(ScriptBuilder::reset().build());
    let library: Vec<_> = (0..5)
        .map(|_| builder.card(ZoneName::Library, Side::YOU, "Island").slot)
        .collect();
    let dandan = builder
        .card(ZoneName::Battlefield, Side::YOU, "Dandân")
        .slot;
    let metamorphose = builder
        .card(ZoneName::Stack, Side::OPPONENT, "Metamorphose")
        .slot;
    let mut update = builder.update();
    for object in &mut update.view.objects {
        if object.zone == ZoneName::Library {
            object.facing = Facing::Down;
            object.name = None;
            object.zone_side = None;
        }
    }
    update.view.players.you_mut().library.clear();
    update.view.players.at_mut(Side::OPPONENT).library.clear();
    update.view.shared = Some(SharedPiles {
        library,
        graveyard: Vec::new(),
    });
    let item = StackItem::Spell {
        slot: metamorphose,
        x: 0,
        paid: Vec::new(),
        targets: vec![TargetRef::Object { slot: dandan }],
        count: 1,
    };
    update.view.stack = vec![item.clone()];
    update.view.events = vec![GameEvent::Cast {
        slot: metamorphose,
        controller: Side::OPPONENT,
        item,
    }];
    let buttons = vec![
        PromptButton {
            id: ButtonId::Option { index: 0 },
            label: Msg::literal("Yes"),
            caption: Msg::default(),
            primary: true,
            enabled: true,
            kind: ButtonKind::Other,
        },
        PromptButton {
            id: ButtonId::Option { index: 1 },
            label: Msg::literal("No"),
            caption: Msg::default(),
            primary: false,
            enabled: true,
            kind: ButtonKind::Other,
        },
    ];
    let prompt = testing::prompt(
        Purpose::Move,
        prompt_text,
        buttons,
        ShapeBody::YesNo {
            about: Vec::new(),
            places: None,
        },
    );
    update.view.status = Status::Deciding {
        decision: DecisionView {
            id: decision(),
            kind: Kind::YesNo,
            candidates: Vec::new(),
            resolving: None,
            prompt: Box::new(prompt),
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
    FixtureMessage::game_update(&update)
}

#[test]
fn prompt_heading_keeps_clear_of_open_game_log() {
    let prompt_text = "Put an artifact, creature, enchantment, or land card onto the battlefield?";
    let update = shared_metamorphose_yes_no_message(prompt_text);

    let mut messages = vec![update];
    messages.insert(0, fixture_message(&messages, TokenMakers::NONE));
    let mut page = Page::new(
        crate::test_data::data(),
        Recording(messages).into(),
        Side::YOU,
        WINDOW,
    )
    .unwrap();
    page.still();
    page.press("button \"Show log\"");
    page.still();
    page.find("list \"Game log\"");
    page.find("text \"Opponent cast Metamorphose targeting Dandân\"");
    page.find(&format!("text \"{prompt_text}\""));
    page.check();

    page.press("button \"Hide log\"");
    page.still();
    page.check();
}

//! The text field, driven through the `Page` test driver: the bug report's description field,
//! edited in place with typing, keys, the clipboard and an input method, and typed into over the
//! table a bug report froze.

use app_client::Input;
use app_client::command::Request;
use app_client::driver::{Duration, KeyChord, Moment, Page, Recording};
use game_probe::story::{Body, Story};
use glam::Vec2;
use kit_base::tokens::color;
use kit_frame::frame::Material;
use kit_probe::agent::Rule;
use kit_ui::input::Input as DeviceInput;
use kit_ui::input::{
    Button, Key, KeyCode, KeyPhase, Modifiers, Pointer, PointerKind, PointerPhase, Size, TextChange,
};
use vellum_protocol::ipc::FixtureMessage;
use vellum_protocol::protocol::Side;
use vellum_protocol::testing::{ScriptBuilder, ViewBuilder};

const FIELD: &str = "field \"description\"";

/// The sample table with the bug report describing the whole window, whose description field
/// is empty.
fn bug_report() -> Page {
    let mut view = ViewBuilder::sample();
    view.script(ScriptBuilder::reset().build());
    let recording = Recording(vec![FixtureMessage::game_update(&view.update())]);
    let size = Size {
        width: 1600.0,
        height: 900.0,
    };
    let mut page = Page::new(crate::test_data::data(), recording.into(), Side::YOU, size).unwrap();
    page.still();
    page.chord("Cmd+B");
    // The table freezes for its picture, then Space takes the whole window and the sheet
    // fades in.
    page.still();
    page.key(KeyCode::Space);
    page.still();
    page
}

/// Every request the client has made since the last call.
fn requests(page: &mut Page) -> Vec<Request> {
    std::iter::from_fn(|| page.next_request()).collect()
}

/// How many of the flat layer's panels are drawn in the color of type: the caret and the
/// underline of composing text. The text's glyphs, drawn in that color too, are not panels.
fn type_marks(page: &mut Page) -> usize {
    let frame = page.frame();
    (frame.draws[frame.layer as usize..].iter())
        .filter(|draw| draw.material == Material::Panel as u8 && draw.tint == color::TYPE)
        .count()
}

#[test]
fn the_text_cursor_shows_over_the_field_and_the_default_after_leaving_it() {
    use app_client::command::Cursor;
    let mut page = bug_report();
    requests(&mut page);
    let over = on_text(&mut page, 2.0);
    page.give_input(mouse(PointerPhase::Move, over));
    assert_eq!(requests(&mut page), vec![Request::SetCursor(Cursor::Text)]);
    // Moving within the field says nothing more.
    page.give_input(mouse(PointerPhase::Move, over + Vec2::new(3.0, 0.0)));
    assert_eq!(requests(&mut page), vec![]);
    page.give_input(mouse(PointerPhase::Move, Vec2::new(1.0, 1.0)));
    assert_eq!(
        requests(&mut page),
        vec![Request::SetCursor(Cursor::Default)]
    );
}

#[test]
fn backspace_after_moving_left_deletes_the_letter_before_the_caret() {
    let mut page = bug_report();
    page.type_text(FIELD, "abc");
    page.key(KeyCode::ArrowLeft);
    page.key(KeyCode::ArrowLeft);
    page.key(KeyCode::Backspace);
    let field = page.field("description");
    assert_eq!(field.text, "bc");
    assert_eq!(field.caret, 0, "the caret is at the text's start");
    assert_eq!(field.selection, None);
}

#[test]
fn cmd_x_copies_the_selection_and_leaves_the_rest() {
    let mut page = bug_report();
    page.type_text(FIELD, "abc");
    page.chord("Shift+ArrowLeft");
    page.chord("Shift+ArrowLeft");
    assert_eq!(page.field("description").selection, Some(1..3));
    requests(&mut page);
    page.chord("Cmd+X");
    assert_eq!(requests(&mut page), vec![Request::Copy("bc".to_owned())]);
    assert_eq!(page.field("description").text, "a");
}

#[test]
fn a_paste_inserts_the_clipboard_at_the_caret() {
    let mut page = bug_report();
    page.type_text(FIELD, "ab");
    page.key(KeyCode::ArrowLeft);
    requests(&mut page);
    page.chord("Cmd+V");
    assert_eq!(requests(&mut page), vec![Request::Paste]);
    page.give_input(Input::Device(DeviceInput::Paste("xy".to_owned())));
    let field = page.field("description");
    assert_eq!(field.text, "axyb");
    assert_eq!(field.caret, 3, "the caret is after the pasted text");
}

#[test]
fn composing_text_is_underlined_and_joins_the_text_when_committed() {
    let mut page = bug_report();
    page.type_text(FIELD, "a");
    assert_eq!(type_marks(&mut page), 1, "the caret");
    page.give_input(Input::Device(DeviceInput::Text(TextChange::Preedit(
        "ka".to_owned(),
    ))));
    assert_eq!(type_marks(&mut page), 2, "the caret and the underline");
    assert_eq!(
        page.field("description").text,
        "a",
        "not yet part of the text"
    );
    page.give_input(Input::Device(DeviceInput::Text(TextChange::Insert(
        "か".to_owned(),
    ))));
    assert_eq!(page.field("description").text, "aか");
    assert_eq!(type_marks(&mut page), 1, "the underline is gone");
}

#[test]
fn the_field_focused_as_the_form_opens_begins_text_entry_over_it() {
    let mut page = bug_report();
    let field = page.find(FIELD);
    let begun = requests(&mut page)
        .into_iter()
        .find_map(|request| match request {
            Request::BeginTextEntry { rect, text, .. } => Some((rect, text)),
            _ => None,
        });
    let (rect, text) = begun.expect("text entry begins");
    assert_eq!(text, "");
    assert!(
        (rect.x - field.rect().x).abs() < 0.01 && (rect.width - field.rect().width).abs() < 0.01,
        "over the field: {rect:?} and {:?}",
        field.rect()
    );
}

/// The primary button going `phase` at `point`.
fn mouse(phase: PointerPhase, point: Vec2) -> Input {
    Input::Device(DeviceInput::Pointer(Pointer {
        id: 0,
        kind: PointerKind::Mouse,
        phase,
        position: point,
        button: Button::Primary,
        wheel: Vec2::ZERO,
        modifiers: Modifiers::default(),
    }))
}

/// A point on the first line of the field's text, `x` points in from its start: inside the
/// field's padding of 12 points at the side and 10 above.
fn on_text(page: &mut Page, x: f32) -> Vec2 {
    let field = page.find(FIELD).rect();
    Vec2::new(field.x + 12.0 + x, field.y + 10.0 + 8.0)
}

#[test]
fn a_double_click_selects_a_word_and_a_drag_selects_what_it_crosses() {
    let mut page = bug_report();
    page.type_text(FIELD, "one two");
    let start = on_text(&mut page, 2.0);
    for _ in 0..2 {
        page.give_input(mouse(PointerPhase::Down, start));
        page.give_input(mouse(PointerPhase::Up, start));
    }
    assert_eq!(page.field("description").selection, Some(0..3), "the word");
    page.step(Duration::from_millis(600));
    page.give_input(mouse(PointerPhase::Down, start));
    let end = on_text(&mut page, 400.0);
    page.give_input(mouse(PointerPhase::Move, end));
    page.give_input(mouse(PointerPhase::Up, end));
    let field = page.field("description");
    assert_eq!(
        field.selection,
        Some(0..7),
        "from the word's start to the end"
    );
}

#[test]
fn home_end_and_select_all() {
    let mut page = bug_report();
    page.type_text(FIELD, "one two");
    page.key(KeyCode::Home);
    assert_eq!(page.field("description").caret, 0);
    page.chord("Shift+End");
    assert_eq!(page.field("description").selection, Some(0..7));
    page.chord("Cmd+A");
    page.key(KeyCode::Delete);
    assert_eq!(page.field("description").text, "");
}

#[test]
fn a_field_is_named_and_its_text_fits() {
    let mut page = bug_report();
    page.type_text(
        FIELD,
        "The opponent's Opt never resolved after I passed priority.",
    );
    let faults: Vec<String> = (page.faults().iter())
        .filter(|fault| matches!(fault.rule, Rule::Named | Rule::TextFits))
        .map(|fault| fault.message.clone())
        .collect();
    assert_eq!(faults, Vec::<String>::new());
}

/// The table a player was typing a bug report over when they reported that typing lagged: a
/// shared-deck game at turn 10 with a spell resolving, in their 1728 by 1117 window, with the
/// report open over it, its whole window chosen and its description field focused.
fn reported_table() -> Page {
    let source = include_str!("../../../game_table/stories/bug-report-typing.story");
    let Body::Capture { capture, .. } = Story::parse(source).expect("the story parses").body else {
        panic!("bug-report-typing is a capture story");
    };
    let size = Size {
        width: 1728.0,
        height: 1117.0,
    };
    let recording = Recording(capture.messages).into();
    let mut page = Page::new(crate::test_data::data(), recording, Side::YOU, size)
        .expect("the views can be read")
        .with_catch_up(capture.catch_up);
    page.seek(&Moment::At(Duration(capture.at)))
        .expect("the reported moment");
    page.chord("Cmd+B");
    page.still();
    page.key(KeyCode::Space);
    page.still();
    requests(&mut page);
    page
}

/// How many glyphs the flat layer draws in the color of typed text, which the sheet's other
/// words share.
fn typed_glyphs(page: &mut Page) -> usize {
    let frame = page.frame();
    (frame.draws[frame.layer as usize..].iter())
        .filter(|draw| draw.material == Material::Glyph as u8 && draw.tint == color::TYPE)
        .count()
}

/// The draws under the flat layer: the table the report froze.
fn table_draws(page: &mut Page) -> Vec<kit_frame::frame::Draw> {
    let frame = page.frame();
    frame.draws[..frame.layer as usize].to_vec()
}

/// A player said typing into the bug report lagged. Their frame log showed that the client
/// drew every frame on time, but took the key presses in bursts about 100 ms apart. This types
/// the start of what they typed, as the desktop host sends it (each key going down, its text,
/// and the key going up), and checks that the client's own part stays small. The frame after
/// each key shows its character. The table under the report does not move. And no key asks
/// the host for anything, such as a new picture of the table or a restart of the input method
/// over the field, which on macOS asks the input method for the field's place again.
#[test]
fn typing_over_a_reported_table_shows_each_character_next_frame_and_nothing_else() {
    let mut page = reported_table();
    let table = table_draws(&mut page);
    let before = typed_glyphs(&mut page);
    let typed = "there is a lot of lag";
    for (index, character) in typed.char_indices() {
        let name = if character == ' ' {
            "Space".to_owned()
        } else {
            character.to_ascii_uppercase().to_string()
        };
        let code = KeyChord::parse(&name).expect("a key's name").code;
        let key = |phase| {
            Input::Device(DeviceInput::Key(Key {
                code,
                phase,
                modifiers: Modifiers::default(),
            }))
        };
        page.give_input(key(KeyPhase::Down));
        page.give_input(Input::Device(DeviceInput::Text(TextChange::Insert(
            character.to_string(),
        ))));
        let so_far = &typed[..=index];
        assert_eq!(page.field("description").text, so_far);
        let glyphs = so_far.chars().count();
        assert_eq!(
            typed_glyphs(&mut page) - before,
            glyphs,
            "the frame after {character:?} draws {so_far:?}"
        );
        page.give_input(key(KeyPhase::Up));
        assert_eq!(requests(&mut page), Vec::new(), "typing {character:?}");
    }
    assert!(
        table_draws(&mut page) == table,
        "the table under the report stays as it froze"
    );
}

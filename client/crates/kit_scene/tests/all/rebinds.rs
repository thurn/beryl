//! The player's keys and buttons over the defaults of `data/client/input.json`.

use std::collections::BTreeMap;

use kit_base::data::input::Input;
use kit_scene::rebinds::{Device, Overrides, Rebinds, validate};
use kit_ui::input::{Key, KeyCode, KeyPhase, Modifiers};

const INPUT: &str = include_str!("../../../../../data/client/input.json");

fn shipped() -> Input {
    Input::parse(INPUT).expect("repository input table")
}

fn rebinds() -> Rebinds<'static> {
    static INPUT: std::sync::LazyLock<Input> = std::sync::LazyLock::new(shipped);
    Rebinds::new(&INPUT.actions)
}

fn press(code: KeyCode, modifiers: Modifiers) -> Key {
    Key {
        code,
        phase: KeyPhase::Down,
        modifiers,
    }
}

#[test]
fn every_shipped_default_is_readable_and_unique_in_its_context() {
    assert_eq!(validate(&shipped()), Ok(()));
}

#[test]
fn a_default_key_that_cannot_be_read_or_is_used_twice_is_refused() {
    let unreadable = INPUT.replacen("\"PageUp\"", "\"Hyper+PageUp\"", 1);
    let error = validate(&Input::parse(&unreadable).unwrap()).unwrap_err();
    assert!(error.contains("scroll_up"), "{error}");
    let twice = INPUT.replacen("\"PageUp\"", "\"PageDown\"", 1);
    let error = validate(&Input::parse(&twice).unwrap()).unwrap_err();
    assert!(
        error.contains("scroll_down") && error.contains("scroll_up"),
        "{error}"
    );
}

#[test]
fn a_default_button_used_twice_in_a_context_or_unknown_is_refused() {
    let twice = INPUT.replacen("\"east\"", "\"south\"", 1);
    let error = Input::parse(&twice).unwrap_err();
    assert!(error.contains("\"south\""), "{error}");
    let unknown = INPUT.replacen("\"east\"", "\"circle\"", 1);
    assert!(Input::parse(&unknown).unwrap_err().contains("circle"));
}

#[test]
fn keys_and_buttons_give_their_default_actions() {
    let rebinds = rebinds();
    let enter = press(KeyCode::Enter, Modifiers::default());
    assert_eq!(
        rebinds.action_for_key("game", &enter, true),
        Some("confirm")
    );
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let back_tab = press(KeyCode::Tab, shift);
    assert_eq!(
        rebinds.action_for_key("manual", &back_tab, false),
        Some("previous_group")
    );
    assert_eq!(rebinds.action_for_button("game", "east"), Some("cancel"));
    assert_eq!(
        rebinds.action_for_button("game", "start"),
        Some("settings")
    );
    assert_eq!(rebinds.binding("inspect", Device::Controller), Some("west"));
}

#[test]
fn binding_takes_a_key_from_its_owner_and_says_so() {
    let mut rebinds = rebinds();
    let displaced = rebinds.bind("inspect", Device::Keyboard, "Return", true);
    assert_eq!(displaced.as_deref(), Some("confirm"));
    assert_eq!(rebinds.binding("confirm", Device::Keyboard), None);
    assert_eq!(rebinds.binding("inspect", Device::Keyboard), Some("Return"));
    let enter = press(KeyCode::Enter, Modifiers::default());
    assert_eq!(
        rebinds.action_for_key("game", &enter, true),
        Some("inspect")
    );
    assert_eq!(
        rebinds.owner("global", Device::Keyboard, "I", true),
        None,
        "inspect's old key is free"
    );
    // A button is taken the same way, and binding an action's own key displaces nothing.
    let displaced = rebinds.bind("cancel", Device::Controller, "south", false);
    assert_eq!(displaced.as_deref(), Some("confirm"));
    assert_eq!(
        rebinds.bind("cancel", Device::Controller, "south", false),
        None
    );
    // A key that cannot be read and a button that does not exist change nothing.
    let before = rebinds.clone();
    assert_eq!(
        rebinds.bind("cancel", Device::Keyboard, "Hyper+Q", true),
        None
    );
    assert_eq!(
        rebinds.bind("cancel", Device::Controller, "circle", false),
        None
    );
    assert_eq!(rebinds, before);
}

#[test]
fn a_chord_matches_however_it_is_written() {
    let mut rebinds = rebinds();
    rebinds.bind("scroll_up", Device::Keyboard, "Cmd+U", false);
    // Elsewhere `Cmd` is Control, so `Ctrl+U` names the same chord.
    assert_eq!(
        rebinds.owner("global", Device::Keyboard, "Ctrl+U", false),
        Some("scroll_up")
    );
    assert_eq!(
        rebinds.owner("global", Device::Keyboard, "Ctrl+U", true),
        None
    );
}

#[test]
fn reset_restores_every_default() {
    let mut rebinds = rebinds();
    rebinds.bind("inspect", Device::Keyboard, "Return", true);
    rebinds.bind("cancel", Device::Controller, "start", false);
    rebinds.reset();
    assert_eq!(rebinds, self::rebinds());
    assert_eq!(rebinds.binding("confirm", Device::Keyboard), Some("Return"));
    assert_eq!(rebinds.binding("cancel", Device::Controller), Some("east"));
}

#[test]
fn an_unknown_id_survives_a_round_trip() {
    let overrides = Overrides {
        keyboard: BTreeMap::from([
            ("a_later_action".to_owned(), Some("Cmd+K".to_owned())),
            ("confirm".to_owned(), None),
        ]),
        controller: BTreeMap::from([("another_later_action".to_owned(), None)]),
    };
    let input = shipped();
    let mut rebinds = Rebinds::from_overrides(&input.actions, overrides.clone());
    assert_eq!(rebinds.overrides(), &overrides);
    assert_eq!(rebinds.binding("confirm", Device::Keyboard), None);
    assert_eq!(rebinds.binding("a_later_action", Device::Keyboard), None);
    rebinds.bind("inspect", Device::Keyboard, "F2", true);
    let kept = rebinds.overrides();
    assert_eq!(
        kept.keyboard.get("a_later_action"),
        Some(&Some("Cmd+K".to_owned()))
    );
    assert_eq!(kept.controller.get("another_later_action"), Some(&None));
}

#[test]
fn a_context_action_wins_over_a_global_one_on_the_same_key() {
    let mut input = shipped();
    let mut own = input.actions[0].clone();
    own.id = "manual_up".to_owned();
    own.context = "manual".to_owned();
    input.actions.push(own);
    assert_eq!(validate(&input), Ok(()));
    let rebinds = Rebinds::new(&input.actions);
    let up = press(KeyCode::ArrowUp, Modifiers::default());
    assert_eq!(
        rebinds.action_for_key("manual", &up, true),
        Some("manual_up")
    );
    assert_eq!(rebinds.action_for_key("game", &up, true), Some("move_up"));
}

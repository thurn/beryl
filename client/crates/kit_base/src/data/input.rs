//! The actions a key or a controller button can give, with their default keys and buttons, and
//! the numbers that turn a controller's stick into directions, from `data/client/input.json`.
//! The player's own keys and buttons are kept in the settings and laid over these defaults by
//! `kit_scene::rebinds::Rebinds`.

use serde::Deserialize;

use super::tuning::{fraction, positive_fraction, read};

/// The contexts an action can belong to. A key or button gives at most one action of a
/// context, and a default may use the same key in two contexts. An action of `global` is given
/// in every context where no action of that context has the same key or button. `start` and
/// `testing` hold the keys of the start screen and of the testing screen's playground dock, which
/// the navigation stage never reads, so they cannot take a key from a navigation action.
pub const CONTEXTS: &[&str] = &[
    "global", "game", "manual", "table", "sheet", "lobby", "start", "testing",
];

/// The controller buttons a binding can name, by their position on the pad rather than the
/// letter or symbol printed on them, so that one name means the same place on every brand of
/// controller. These are the names the controller event type is written with.
pub const BUTTONS: &[&str] = &[
    "south",
    "east",
    "west",
    "north",
    "left_shoulder",
    "right_shoulder",
    "left_trigger",
    "right_trigger",
    "start",
    "select",
    "dpad_up",
    "dpad_down",
    "dpad_left",
    "dpad_right",
    "left_stick",
    "right_stick",
];

/// The whole file.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Input {
    /// Every action, in the order the Input tab of the settings sheet lists them.
    pub actions: Vec<InputAction>,
    pub pad: Pad,
}

/// One action and the key and button it has until the player changes them.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct InputAction {
    /// The name settings files store the player's bindings under. Never renamed, or a player's
    /// saved binding for it is lost.
    pub id: String,
    /// The words the Input tab shows for the action.
    pub label: String,
    /// One of `CONTEXTS`.
    pub context: String,
    /// The default key, written as `kit_ui::element::Chord::parse` reads it, with `Cmd` for
    /// the Mac's Command key and Control elsewhere; `None` for no key.
    pub key: Option<String>,
    /// Alternative default keys, which stop applying when the player changes the key.
    #[serde(default)]
    pub key_aliases: Vec<String>,
    /// The default controller button, one of `BUTTONS`; `None` for no button.
    pub button: Option<String>,
}

/// How the host turns the left stick's position into directions, and repeats a held direction.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Pad {
    /// How far from the centre, as a share of the stick's full travel, the stick must be pushed
    /// before it gives a direction.
    #[serde(deserialize_with = "positive_fraction")]
    pub dead_zone: f32,
    /// How much nearer the centre than `dead_zone` the stick must come back before the
    /// direction ends, so that a stick resting at the edge does not flicker on and off.
    #[serde(deserialize_with = "fraction")]
    pub hysteresis: f32,
    /// How long a direction is held before it first repeats.
    pub repeat_delay_ms: u64,
    /// How long between later repeats while it is still held.
    pub repeat_interval_ms: u64,
}

impl Input {
    /// Reads `input.json`'s text. Keys are checked by `kit_scene::rebinds::validate`, which can
    /// read them; this checks everything else.
    ///
    /// # Errors
    ///
    /// Returns the key at fault if the text is not a valid input table: an unknown context or
    /// button, a repeated or empty id, two actions of one context on one button, or a stick
    /// that could never leave its dead zone or never repeat.
    pub fn parse(text: &str) -> Result<Self, String> {
        let input: Self = read("input.json", text)?;
        let fault = |index: usize, why: String| format!("input.json: actions[{index}]: {why}");
        for (index, action) in input.actions.iter().enumerate() {
            if action.id.is_empty() || action.label.is_empty() {
                return Err(fault(index, "id and label must not be empty".to_owned()));
            }
            if !CONTEXTS.contains(&action.context.as_str()) {
                let context = &action.context;
                return Err(fault(index, format!("unknown context {context:?}")));
            }
            if let Some(button) = &action.button
                && !BUTTONS.contains(&button.as_str())
            {
                return Err(fault(index, format!("unknown button {button:?}")));
            }
            let earlier = &input.actions[..index];
            if earlier.iter().any(|other| other.id == action.id) {
                return Err(fault(index, format!("id {:?} is used twice", action.id)));
            }
            if let Some(other) = earlier.iter().find(|other| {
                other.context == action.context
                    && other.button.is_some()
                    && other.button == action.button
            }) {
                let (id, button) = (&other.id, action.button.as_deref().unwrap_or_default());
                return Err(fault(index, format!("button {button:?} is also {id:?}'s")));
            }
        }
        let pad = input.pad;
        if pad.hysteresis >= pad.dead_zone {
            return Err("input.json: pad.hysteresis must be less than pad.dead_zone".to_owned());
        }
        if pad.repeat_delay_ms == 0 || pad.repeat_interval_ms == 0 {
            return Err("input.json: pad repeat times must be positive".to_owned());
        }
        Ok(input)
    }
}

//! The keys and controller buttons the player has bound to actions, laid over the defaults of
//! `data/client/input.json` (`kit_base::data::input`). Binding a key or button to an action
//! takes it from the action of the same context that had it, which is left with none, and Reset
//! puts every action back on its defaults. The player's changes are kept in the settings as
//! `Overrides`.

use std::collections::BTreeMap;

use kit_base::data::input::{BUTTONS, Input, InputAction};
use kit_ui::element::Chord;
use kit_ui::input::Key;

/// The context whose actions are given wherever the current context has no action on the same
/// key or button.
pub const GLOBAL: &str = "global";

/// Which kind of input a binding is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    /// A key with the modifiers held with it, written as `Chord::parse` reads it, such as
    /// `Cmd+Shift+L`.
    Keyboard,
    /// A controller button, named by its position (`kit_base::data::input::BUTTONS`).
    Controller,
}

/// The actions whose key or button the player changed, by action id and device: the binding
/// each now has, or `None` for an action that lost its key or button to another. Every other
/// action keeps its default. An id no action has is kept, as it may be an action of a later
/// version that shares the settings file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overrides {
    pub keyboard: BTreeMap<String, Option<String>>,
    pub controller: BTreeMap<String, Option<String>>,
}

impl Overrides {
    fn of(&self, device: Device) -> &BTreeMap<String, Option<String>> {
        match device {
            Device::Keyboard => &self.keyboard,
            Device::Controller => &self.controller,
        }
    }

    fn of_mut(&mut self, device: Device) -> &mut BTreeMap<String, Option<String>> {
        match device {
            Device::Keyboard => &mut self.keyboard,
            Device::Controller => &mut self.controller,
        }
    }
}

/// The input table's actions with the player's overrides laid over their defaults.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rebinds {
    actions: Vec<InputAction>,
    overrides: Overrides,
}

impl Rebinds {
    /// Every action of `actions` on its defaults.
    #[must_use]
    pub fn new(actions: &[InputAction]) -> Self {
        Self::from_overrides(actions, Overrides::default())
    }

    /// The actions of `actions` with the player's `overrides`, as the settings file keeps them.
    /// Every entry is kept, including one for an id `actions` lacks, so that saving the settings
    /// again does not lose a later version's bindings.
    #[must_use]
    pub fn from_overrides(actions: &[InputAction], overrides: Overrides) -> Self {
        Self {
            actions: actions.to_vec(),
            overrides,
        }
    }

    /// The player's changes, as `from_overrides` takes them back.
    #[must_use]
    pub const fn overrides(&self) -> &Overrides {
        &self.overrides
    }

    /// The actions, in the input table's order.
    #[must_use]
    pub fn actions(&self) -> &[InputAction] {
        &self.actions
    }

    /// The key or button `id` has now on `device`: the player's, or else its default. `None`
    /// for an action with none, or an id no action has.
    #[must_use]
    pub fn binding(&self, id: &str, device: Device) -> Option<&str> {
        let action = self.actions.iter().find(|action| action.id == id)?;
        self.binding_of(action, device)
    }

    fn binding_of<'a>(&'a self, action: &'a InputAction, device: Device) -> Option<&'a str> {
        match self.overrides.of(device).get(&action.id) {
            Some(given) => given.as_deref(),
            None => match device {
                Device::Keyboard => action.key.as_deref(),
                Device::Controller => action.button.as_deref(),
            },
        }
    }

    /// The id of the action of exactly `context` that `input` on `device` gives, if any. For
    /// the keyboard, `input` is a binding read for the Mac if `mac`, and two bindings that name
    /// the same chord match; for a controller it is a button's name.
    #[must_use]
    pub fn owner(&self, context: &str, device: Device, input: &str, mac: bool) -> Option<&str> {
        let wanted = Bound::new(device, input, mac)?;
        self.owner_of(context, &wanted, mac)
    }

    fn owner_of(&self, context: &str, wanted: &Bound<'_>, mac: bool) -> Option<&str> {
        let device = wanted.device();
        self.actions
            .iter()
            .filter(|action| action.context == context)
            .find(|action| {
                (self.binding_of(action, device))
                    .and_then(|binding| Bound::new(device, binding, mac))
                    .is_some_and(|bound| bound == *wanted)
            })
            .map(|action| action.id.as_str())
    }

    /// Binds `input` on `device` to the action `id`, read for the Mac if `mac` when it is a key,
    /// and takes it from the action of the same context that had it, whose id is returned. That
    /// action is left with nothing on `device`. Nothing changes, and `None` is returned, for an
    /// unknown id, a key binding `Chord::parse` cannot read, or an unknown button.
    pub fn bind(&mut self, id: &str, device: Device, input: &str, mac: bool) -> Option<String> {
        let wanted = Bound::new(device, input, mac)?;
        let action = self.actions.iter().find(|action| action.id == id)?;
        let displaced = (self.owner_of(&action.context, &wanted, mac))
            .filter(|owner| *owner != id)
            .map(str::to_owned);
        let overrides = self.overrides.of_mut(device);
        if let Some(owner) = &displaced {
            overrides.insert(owner.clone(), None);
        }
        overrides.insert(id.to_owned(), Some(input.to_owned()));
        displaced
    }

    /// Puts every action back on its default key and button.
    pub fn reset(&mut self) {
        self.overrides = Overrides::default();
    }

    /// The action that a press of `key` gives in `context`, on the Mac if `mac`: the action of
    /// `context` on that key, or else the global action on it.
    #[must_use]
    pub fn action_for_key(&self, context: &str, key: &Key, mac: bool) -> Option<&str> {
        self.action_for(context, &Bound::Key(Chord::of(key)), mac)
    }

    /// The action that a press of the controller button named `button` gives in `context`: the
    /// action of `context` on that button, or else the global action on it.
    #[must_use]
    pub fn action_for_button(&self, context: &str, button: &str) -> Option<&str> {
        self.action_for(context, &Bound::Button(button), false)
    }

    fn action_for(&self, context: &str, wanted: &Bound<'_>, mac: bool) -> Option<&str> {
        (self.owner_of(context, wanted, mac)).or_else(|| self.owner_of(GLOBAL, wanted, mac))
    }
}

/// A key or button as bindings are compared: a key by the chord it names, so that `Cmd+Z`
/// and `Ctrl+Z` match on Windows, and a button by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bound<'a> {
    Key(Chord),
    Button(&'a str),
}

impl<'a> Bound<'a> {
    fn new(device: Device, input: &'a str, mac: bool) -> Option<Self> {
        match device {
            Device::Keyboard => Chord::parse(input, mac).map(Self::Key),
            Device::Controller => BUTTONS.contains(&input).then_some(Self::Button(input)),
        }
    }

    const fn device(&self) -> Device {
        match self {
            Self::Key(_) => Device::Keyboard,
            Self::Button(_) => Device::Controller,
        }
    }
}

/// Checks the default keys of `input`, which `Input::parse` cannot read: every key must be one
/// `Chord::parse` reads on the Mac and elsewhere, and no two actions of one context may have
/// keys that name the same chord on either.
///
/// # Errors
///
/// Names the action at fault and why.
pub fn validate(input: &Input) -> Result<(), String> {
    for (index, action) in input.actions.iter().enumerate() {
        let Some(key) = &action.key else { continue };
        for mac in [true, false] {
            let Some(chord) = Chord::parse(key, mac) else {
                return Err(format!(
                    "input.json: {}: cannot read key {key:?}",
                    action.id
                ));
            };
            let clash = input.actions[..index].iter().find(|other| {
                other.context == action.context
                    && (other.key.as_deref())
                        .is_some_and(|key| Chord::parse(key, mac) == Some(chord))
            });
            if let Some(other) = clash {
                let (id, other) = (&action.id, &other.id);
                return Err(format!("input.json: {id}: key {key:?} is also {other:?}'s"));
            }
        }
    }
    Ok(())
}

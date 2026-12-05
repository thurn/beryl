//! The keys and controller buttons the player has bound to actions, laid over the defaults of
//! the input action list. Binding a key or button takes it from the action of the same context
//! that had it, and Reset restores the defaults. Settings keep the player's changes as `Overrides`.

use std::borrow::Cow;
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

/// An action that can supply defaults to the bindings store.
pub trait BindingAction {
    /// The id used to save the player's override.
    fn id(&self) -> &str;

    /// The context in which this action's bindings apply.
    fn context(&self) -> &str;

    /// The primary default for this device.
    fn default_binding(&self, device: Device) -> Option<&str>;

    /// The alternative keys that also apply while the action is on its default.
    fn key_aliases(&self) -> impl Iterator<Item = &str>;
}

impl BindingAction for InputAction {
    fn id(&self) -> &str {
        &self.id
    }

    fn context(&self) -> &str {
        &self.context
    }

    fn default_binding(&self, device: Device) -> Option<&str> {
        match device {
            Device::Keyboard => self.key.as_deref(),
            Device::Controller => self.button.as_deref(),
        }
    }

    fn key_aliases(&self) -> impl Iterator<Item = &str> {
        self.key_aliases.iter().map(String::as_str)
    }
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rebinds<'a, A = InputAction> {
    actions: &'a [A],
    overrides: Cow<'a, Overrides>,
}

impl<A: BindingAction> Default for Rebinds<'_, A> {
    fn default() -> Self {
        Self::new(&[])
    }
}

impl<'a, A: BindingAction> Rebinds<'a, A> {
    /// Every action of `actions` on its defaults.
    #[must_use]
    pub fn new(actions: &'a [A]) -> Self {
        Self::from_overrides(actions, Overrides::default())
    }

    /// The actions of `actions` with the player's `overrides`, as the settings file keeps them.
    /// Every entry is kept, including one for an id `actions` lacks, so that saving the settings
    /// again does not lose a later version's bindings.
    #[must_use]
    pub fn from_overrides(actions: &'a [A], overrides: Overrides) -> Self {
        Self {
            actions,
            overrides: Cow::Owned(overrides),
        }
    }

    /// A view of settings that copies the overrides only when edited.
    #[must_use]
    pub const fn borrow(actions: &'a [A], overrides: &'a Overrides) -> Self {
        Self {
            actions,
            overrides: Cow::Borrowed(overrides),
        }
    }

    /// The player's changes, as `from_overrides` takes them back.
    #[must_use]
    pub fn overrides(&self) -> &Overrides {
        &self.overrides
    }

    /// Takes the player's changes for the settings to keep.
    #[must_use]
    pub fn into_overrides(self) -> Overrides {
        self.overrides.into_owned()
    }

    /// The actions, in the input table's order.
    #[must_use]
    pub fn actions(&self) -> &[A] {
        self.actions
    }

    /// The key or button `id` has now on `device`: the player's, or else its default. `None`
    /// for an action with none, or an id no action has.
    #[must_use]
    pub fn binding(&self, id: &str, device: Device) -> Option<&str> {
        let action = self.actions.iter().find(|action| action.id() == id)?;
        self.binding_of(action, device)
    }

    fn binding_of<'b>(&'b self, action: &'b A, device: Device) -> Option<&'b str> {
        match self.overrides.of(device).get(action.id()) {
            Some(given) => given.as_deref(),
            None => action.default_binding(device),
        }
    }

    /// The id of the action of exactly `context` that `input` on `device` gives, if any. For
    /// the keyboard, `input` is a binding read for the Mac if `mac`, and two bindings that name
    /// the same chord match; for a controller it is a button's name. If a file already has a
    /// collision, a saved binding takes precedence over a default when choosing what to displace.
    #[must_use]
    pub fn owner(&self, context: &str, device: Device, input: &str, mac: bool) -> Option<&str> {
        let wanted = Bound::new(device, input, mac)?;
        self.binding_owner(context, wanted, mac)
    }

    /// Every key for an action, including default aliases if the player has not rebound it.
    pub fn keys(&self, id: &str) -> impl Iterator<Item = &str> {
        self.actions
            .iter()
            .find(|action| action.id() == id)
            .into_iter()
            .flat_map(move |action| self.keys_of(action))
    }

    fn keys_of<'b>(&'b self, action: &'b A) -> impl Iterator<Item = &'b str> {
        let (key, aliases) = match self.overrides.keyboard.get(action.id()) {
            Some(given) => (given.as_deref(), None),
            None => (
                action.default_binding(Device::Keyboard),
                Some(action.key_aliases()),
            ),
        };
        key.into_iter().chain(aliases.into_iter().flatten())
    }

    /// The first action of exactly this context that answers the chord.
    #[must_use]
    pub fn key_owner(&self, context: &str, chord: Chord, mac: bool) -> Option<&str> {
        self.owner_of(context, &Bound::Key(chord), mac)
    }

    fn matching<'b>(
        &'b self,
        context: &str,
        wanted: Bound<'_>,
        mac: bool,
    ) -> impl Iterator<Item = &'b A> {
        self.actions.iter().filter(move |action| {
            action.context() == context
                && match wanted {
                    Bound::Key(chord) => self
                        .keys_of(action)
                        .any(|binding| Chord::parse(binding, mac) == Some(chord)),
                    Bound::Button(button) => {
                        self.binding_of(action, Device::Controller) == Some(button)
                    }
                }
        })
    }

    fn owner_of(&self, context: &str, wanted: &Bound<'_>, mac: bool) -> Option<&str> {
        self.matching(context, *wanted, mac)
            .next()
            .map(BindingAction::id)
    }

    fn binding_owner(&self, context: &str, wanted: Bound<'_>, mac: bool) -> Option<&str> {
        let mut matching = self.matching(context, wanted, mac);
        let first = matching.next();
        let overrides = self.overrides.of(wanted.device());
        first
            .into_iter()
            .chain(matching)
            .find(|action| overrides.contains_key(action.id()))
            .or(first)
            .map(BindingAction::id)
    }

    /// Binds `input` on `device` to the action `id`, read for the Mac if `mac` when it is a key,
    /// and takes it from the action of the same context that had it, whose id is returned. That
    /// action is left with nothing on `device`. Nothing changes, and `None` is returned, for an
    /// unknown id, a key binding `Chord::parse` cannot read, or an unknown button.
    pub fn bind(&mut self, id: &str, device: Device, input: &str, mac: bool) -> Option<String> {
        let wanted = Bound::new(device, input, mac)?;
        let action = self.actions.iter().find(|action| action.id() == id)?;
        let displaced = self
            .binding_owner(action.context(), wanted, mac)
            .filter(|owner| *owner != id)
            .map(str::to_owned);
        let overrides = self.overrides.to_mut().of_mut(device);
        if let Some(owner) = &displaced {
            overrides.insert(owner.clone(), None);
        }
        overrides.insert(id.to_owned(), Some(input.to_owned()));
        displaced
    }

    /// Puts every action back on its default key and button.
    pub fn reset(&mut self) {
        self.overrides = Cow::Owned(Overrides::default());
    }

    /// Restores the defaults for one device on the actions in the given context.
    pub fn reset_context(&mut self, context: &str, device: Device) {
        let overrides = self.overrides.to_mut().of_mut(device);
        for action in self
            .actions
            .iter()
            .filter(|action| action.context() == context)
        {
            overrides.remove(action.id());
        }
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
        for key in default_keys(action) {
            for mac in [true, false] {
                let Some(chord) = Chord::parse(key, mac) else {
                    return Err(format!(
                        "input.json: {}: cannot read key {key:?}",
                        action.id
                    ));
                };
                let clash = input.actions[..index].iter().find(|other| {
                    other.context == action.context
                        && default_keys(other).any(|key| Chord::parse(key, mac) == Some(chord))
                });
                if let Some(other) = clash {
                    let (id, other) = (&action.id, &other.id);
                    return Err(format!("input.json: {id}: key {key:?} is also {other:?}'s"));
                }
            }
        }
    }
    Ok(())
}

fn default_keys(action: &InputAction) -> impl Iterator<Item = &str> {
    action
        .key
        .iter()
        .chain(&action.key_aliases)
        .map(String::as_str)
}

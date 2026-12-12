//! Elements of the flat layer (docs/vellum-3d.md, "Elements"): nodes with a role, a name, a
//! style, text, what a press on them means, and children. Screens are plain functions that
//! return elements; the client keeps the tree they return and lays it out (`layout`).

mod action;
mod keys;

pub use action::Action;
pub use kit_base::paint;
mod style;
mod transition;

use glam::Vec2;

pub use keys::{Chord, Part, describe};
pub use paint::{
    Border, DropLayer, DropLayers, Extent, Filter, Gradient, Length, MOST_DROP_SHADOWS, Shadow,
    Shape, Stop,
};
pub use style::{
    Align, BackgroundBox, Direction, Display, Justify, Overflow, Position, Style, TextAlign, Track,
};

pub use transition::{Presence, Property, Timing, Transition};

/// Where a flat subtree belongs relative to floats and projected objects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayerDepth {
    #[default]
    Normal,
    /// An anchored shade that covers the HUD but stays under the cards a prompt holds up.
    Dimming,
    AboveCards,
    Foreground,
}

use crate::input::{FaceId, FaceSize};
use crate::widgets::icons::LayeredIcon;
use crate::widgets::{FieldState, IconId};
use kit_frame::frame::{ElementId, Role, Show};

/// What supplies the projected box for a floating element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorTarget {
    /// A drawn object whose current corners may change during motion.
    Node(ElementId),
    /// A box registered by layout, including nodes with no draw records.
    Layout(ElementId),
}

/// Where an element stands when it is placed at a point of the window rather than in its
/// parent's layout. The second vector says which point of the element's box lies there: (0, 0)
/// is its top left corner and (1, 1) its bottom right corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    /// A point of the window, in logical points.
    Point(Vec2, Vec2),
    /// The centre of a scene object as the camera projects it.
    Object(AnchorTarget, Vec2),
    /// Centred above a scene object's box as the table draws it, with the element's bottom
    /// edge the given number of logical points above the box's highest point, as the web's
    /// `translate(-50%, calc(-100% - 5px))` stands a label over a card.
    Above(AnchorTarget, f32),
    /// Centred below a scene object's box as the table draws it, with the element's top edge
    /// the given number of logical points below the box's lowest point.
    Below(AnchorTarget, f32),
    /// A point of the window where a menu opens, in logical points, as `Menu.tsx` places one:
    /// its top left corner stands at the point, or its right or bottom edge does where the menu
    /// would otherwise pass the window's edge, and it is kept `flat.menu_edge` points inside the
    /// window (`layout::menu`).
    Menu(Vec2),
    /// Beside the menu its parent row is in, as a submenu stands: on the menu's right if it
    /// fits there and on its left if not, level with its row, and inside the window. It is shown
    /// only while its row is open, under the pointer or opened by the right arrow key.
    Submenu,
    /// Under the element it is a child of, as a dropdown's list opens under its button: its
    /// left edge at that element's left edge, or over the element where it would pass the
    /// window's bottom edge, and kept `flat.menu_edge` points inside the window
    /// (`layout::menu`). It takes presses and keys as a context menu does (`Anchor::Menu`), and
    /// a press outside it dismisses it.
    Dropdown,
    /// Beside the element a tooltip explains. With no placement, the tip waits for the
    /// pointer to rest and prefers the space above the target. A placement makes it open
    /// immediately on hover and identifies the target by role as well as by name.
    Tip(Option<TipPlacement>),
}

/// The target and preferred side of a tooltip that opens on hover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TipPlacement {
    pub target: Role,
    pub side: TipSide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TipSide {
    Above,
    Below,
}

/// What an element shows in its box besides its text and children.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shown {
    /// A card face, drawn flat.
    Face(FaceId, FaceSize),
    /// A flat face whose texture also gives its outline.
    CutoutFace(FaceId, FaceSize),
    /// A tapped card face, drawn flat with its long side horizontal.
    TappedFace(FaceId, FaceSize),
    /// An icon `size` logical points on a side, centred in the element's content box and
    /// tinted with its text color.
    Icon(IconId, u16),
    /// A stack of icons whose cells share the element's content box.
    Layers(LayeredIcon),
}

pub use kit_text::text::Span;

/// A node of the flat layer's tree.
#[derive(Clone, Debug, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one flag for each state a builder sets, as `StateBits` holds them resolved"
)]
pub struct Element {
    pub role: Role,
    /// What locators and the tree printout call it. A text or a button is named by its words
    /// unless it is given a name.
    pub name: String,
    pub style: Style,
    /// The words it shows, laid out inside its padding.
    pub text: Option<String>,
    /// Runs of `text` styled apart from the rest, laid out in one paragraph with it.
    pub spans: Vec<Span>,
    pub press: Option<Action>,
    /// Whether a press does anything now.
    pub enabled: bool,
    /// Whether it takes keys: a press on it gives it the focus (`layout::focus`).
    pub focus: bool,
    /// Whether Tab and Shift+Tab keep the focus inside it while it is shown, as a modal sheet
    /// or menu holds it: the last such element in tree order, the one drawn over the rest,
    /// bounds the focus order (`layout::focus`). A context menu holds it without this flag.
    pub holds_focus: bool,
    /// Whether Back invokes this button even when its accessible name is translated.
    pub dismisses: bool,
    /// Whether it is on or chosen, as a toggle that is on is. It is drawn so, and its resolved
    /// element has the `SELECTED` state.
    pub selected: bool,
    /// Whether it is the button a prompt or screen expects to be pressed (`widgets::primary`).
    /// Its resolved element has the `PRIMARY` state, so that the tree names it.
    pub primary: bool,
    /// Owning feature's Rust type, supplied by the inspection driver on mounted views.
    pub probe_owner: Option<&'static str>,
    /// Transition properties supplied by the screen timing during a probe.
    pub screen_timing_origin: u8,
    /// Whether this element uses the action-button widget's style defaults.
    pub action_button: bool,
    /// Whether it and everything in it wait for the table to settle: the flat layer neither
    /// draws them nor lets them take a press or the pointer until every script given so far has
    /// played out (the layer's `open`). The open prompt waits so, as the web interface's prompt
    /// opens when its view has played out, while the rest of the screen stays up.
    pub waits: bool,
    /// A top-level overlay that owns input while it is visible.
    pub modal: bool,
    /// The paint order of this subtree.
    pub layer_depth: LayerDepth,
    /// Where it stands if it is placed at a point of the window or on a scene object rather
    /// than in its parent's layout. It is laid out at its content's size (`layout::anchor`).
    pub anchor: Option<Anchor>,
    /// Flat artwork shown in this element's box.
    pub shows: Option<Shown>,
    /// A table object the scene tree places in this element's box.
    pub show: Option<Show>,
    /// For a text field, what it holds and where its caret is (`widgets::field`), from which
    /// the layer starts editing it when it takes the focus.
    pub field: Option<Box<FieldState>>,
    /// Return inserts a line break and vertical arrows move within this field.
    pub multiline: bool,
    pub children: Vec<Element>,
}

impl Element {
    /// An element of `role` with no name, the default style and nothing in it.
    #[must_use]
    pub fn new(role: Role) -> Self {
        Self {
            role,
            name: String::new(),
            style: Style::default(),
            text: None,
            spans: Vec::new(),
            press: None,
            enabled: true,
            focus: false,
            holds_focus: false,
            dismisses: false,
            selected: false,
            primary: false,
            probe_owner: None,
            screen_timing_origin: 0,
            action_button: false,
            waits: false,
            modal: false,
            layer_depth: LayerDepth::Normal,
            anchor: None,
            shows: None,
            show: None,
            field: None,
            multiline: false,
            children: Vec::new(),
        }
    }

    /// Whether `self` and `other` are the same apart from their children.
    #[must_use]
    pub fn same_node(&self, other: &Self) -> bool {
        self.role == other.role
            && self.name == other.name
            && self.probe_owner == other.probe_owner
            && self.screen_timing_origin == other.screen_timing_origin
            && self.action_button == other.action_button
            && self.style == other.style
            && self.text == other.text
            && self.spans == other.spans
            && self.press == other.press
            && self.enabled == other.enabled
            && self.focus == other.focus
            && self.holds_focus == other.holds_focus
            && self.dismisses == other.dismisses
            && self.selected == other.selected
            && self.primary == other.primary
            && self.waits == other.waits
            && self.modal == other.modal
            && self.layer_depth == other.layer_depth
            && self.anchor == other.anchor
            && self.shows == other.shows
            && self.show == other.show
            && self.field == other.field
    }

    #[must_use]
    pub fn name(mut self, name: &str) -> Self {
        name.clone_into(&mut self.name);
        self
    }

    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Makes Tab keep the focus inside it while it is shown (`Element::holds_focus`).
    #[must_use]
    pub fn holds_focus(mut self) -> Self {
        self.holds_focus = true;
        self
    }

    /// Makes it wait for the table to settle (`Element::waits`).
    #[must_use]
    pub fn waits(mut self) -> Self {
        self.waits = true;
        self
    }

    /// Gives this overlay's controls exclusive access to input.
    #[must_use]
    pub fn modal(mut self) -> Self {
        self.modal = true;
        self
    }

    #[must_use]
    pub fn on_press<T: Clone + PartialEq + std::fmt::Debug + 'static>(mut self, press: T) -> Self {
        self.press = Some(Action::new(press));
        self
    }

    #[must_use]
    pub fn child(mut self, child: Element) -> Self {
        self.children.push(child);
        self
    }

    #[must_use]
    pub fn children(mut self, children: impl IntoIterator<Item = Element>) -> Self {
        self.children.extend(children);
        self
    }
}

/// A region that lays out its children left to right.
#[must_use]
pub fn row() -> Element {
    Element::new(Role::Region)
}

/// A region that lays out its children top to bottom.
#[must_use]
pub fn column() -> Element {
    let mut element = Element::new(Role::Region);
    element.style.direction = Direction::Column;
    element
}

/// A region that only holds its children and draws nothing of its own, not even the panel a
/// screen's top element is drawn on.
#[must_use]
pub fn holder() -> Element {
    row().background([0; 4]).border(([0; 4], 0.0))
}

impl Element {
    /// Whether it draws nothing of its own: no words, no icon or face, and a clear panel, as a
    /// `holder` is.
    #[must_use]
    pub fn draws_nothing(&self) -> bool {
        self.text.is_none()
            && self.shows.is_none()
            && self.style.background.is_some_and(|tint| tint[3] == 0)
            && self.style.border.is_none_or(|border| {
                (border.color.iter().zip(border.width))
                    .all(|(edge, width)| edge[3] == 0 || width == 0.0)
            })
    }
}

/// Words, named by themselves.
#[must_use]
pub fn text(words: &str) -> Element {
    let mut element = Element::new(Role::Text);
    words.clone_into(&mut element.name);
    element.text = Some(words.to_owned());
    element
}

/// Which float of the flat layer an element is: a small element placed at a point of the
/// window rather than in a screen's layout (`Layer::float`). The ids every part of the client
/// uses are in `floats`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FloatId(pub u16);

impl FloatId {
    /// Whether the float is drawn under the screen instead of over it (`floats::UNDER_SCREEN`).
    #[must_use]
    pub fn under_screen(self) -> bool {
        floats::UNDER_SCREEN.contains(&self)
    }
}

/// The ids of the flat layer's floats. Where a float comes one for each player, the arrays are
/// indexed by side, the viewer's at 0 and the next player's at 1, for as many players as a
/// game seats.
pub mod floats {
    use super::FloatId;

    /// How many players a game seats at most, each with their own life, pool and pile floats.
    pub const SIDES: usize = 6;

    /// The banner in the middle of the window that says whose turn begins.
    pub const BANNER: FloatId = FloatId(0);
    /// The pill above a player that says they are looking at cards.
    pub const SCRY_PILL: [FloatId; SIDES] = [
        FloatId(1),
        FloatId(2),
        FloatId(74),
        FloatId(75),
        FloatId(76),
        FloatId(77),
    ];
    /// The coin shown when the game decides who plays first.
    pub const COIN: FloatId = FloatId(3);
    /// A player's life total.
    pub const LIFE: [FloatId; SIDES] = [
        FloatId(4),
        FloatId(5),
        FloatId(62),
        FloatId(63),
        FloatId(64),
        FloatId(65),
    ];
    /// The number that floats off a life total when it changes.
    pub const LIFE_CHANGE: [FloatId; SIDES] = [
        FloatId(6),
        FloatId(7),
        FloatId(66),
        FloatId(67),
        FloatId(68),
        FloatId(69),
    ];
    /// A resource counter.
    pub const POOL: [FloatId; SIDES] = [
        FloatId(8),
        FloatId(9),
        FloatId(70),
        FloatId(71),
        FloatId(72),
        FloatId(73),
    ];
    /// The pile counts, grouped as `PileShown::index` groups the piles: yours, the next
    /// player's, the shared piles, and then each further player's.
    pub const PILE_COUNT: [[FloatId; 3]; SIDES + 1] = [
        [FloatId(10), FloatId(11), FloatId(12)],
        [FloatId(13), FloatId(14), FloatId(15)],
        [FloatId(41), FloatId(42), FloatId(43)],
        [FloatId(50), FloatId(51), FloatId(52)],
        [FloatId(53), FloatId(54), FloatId(55)],
        [FloatId(56), FloatId(57), FloatId(58)],
        [FloatId(59), FloatId(60), FloatId(61)],
    ];
    /// The inspector: the card under the pointer at full size beside the table
    /// (`inspect::inspector`).
    pub const INSPECTOR: FloatId = FloatId(28);
    /// The gear at the window's top right that opens the settings sheet.
    pub const GEAR: FloatId = FloatId(29);
    /// The "Revealed Cards" pill over the Revealed Cards pile, with the cross that dismisses
    /// the pile (`inspect::revealed`).
    pub const REVEALED: FloatId = FloatId(30);
    /// The waiting trigger the pointer carries along an order prompt's row (`Client::carry_item`).
    pub const CARRIED_ITEM: FloatId = FloatId(31);
    /// The step banner between the opponent's orb and their permanents, such as "Combat" over
    /// "Blockers declared" (`hud::banner`).
    pub const STEP_BANNER: FloatId = FloatId(32);
    /// The ring under the opponent's orb while the AI opponent decides (`hud::banner`).
    pub const THINKING: FloatId = FloatId(33);
    /// The floats drawn under the screen, before it, rather than over it. The web interface
    /// stacks the step banner over the permanents but under the life orbs and the prompts, so
    /// the trigger cards of an order prompt cover the banner instead of the banner covering
    /// their title lines. Notice pills (`SCRY_PILL`) sit over the table in the same way so a
    /// fading choice or scry pill cannot cover a prompt's shade or buttons. The turn banner
    /// also goes beneath the screen so it cannot obscure a prompt that opens as it fades.
    pub const UNDER_SCREEN: [FloatId; 9] = [
        BANNER,
        STEP_BANNER,
        THINKING,
        SCRY_PILL[0],
        SCRY_PILL[1],
        SCRY_PILL[2],
        SCRY_PILL[3],
        SCRY_PILL[4],
        SCRY_PILL[5],
    ];
    /// The word under the opponent's permanent that refused a click by holding the viewer to
    /// sorcery speed (`Client::refusal_frame`).
    pub const REFUSAL: FloatId = FloatId(38);
    /// A failed reload of the developer tuning files.
    pub const DATA_ERROR: FloatId = FloatId(39);
    /// The failure notice at the top of the screen (`Client::show_failure`).
    pub const FAILURE: FloatId = FloatId(47);
    /// The update notice in the bottom right corner of the start screen and the lobby
    /// (`Client::place_update_notice`).
    pub const UPDATE: FloatId = FloatId(48);
    /// The turning spinner beside the update notice, a float of its own so that it can be drawn
    /// smaller than its artwork (`FloatLook::scale`).
    pub const UPDATE_SPINNER: FloatId = FloatId(49);
    /// One row of named counters for each player.
    pub const PLAYER_COUNTERS: [FloatId; SIDES] = [
        FloatId(44),
        FloatId(45),
        FloatId(78),
        FloatId(79),
        FloatId(80),
        FloatId(81),
    ];
    /// The number of spells and abilities in a deep stack.
    pub const STACK_COUNT: FloatId = FloatId(46);
    /// The optional frame rate readout at the window’s top left.
    pub const FRAME_RATES: FloatId = FloatId(40);
}

#[cfg(test)]
mod glyph_coverage;

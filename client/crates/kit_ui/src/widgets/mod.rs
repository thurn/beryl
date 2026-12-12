//! The widget set of the flat layer (docs/vellum-3d.md, "The flat layer"): one function per
//! file, each returning an element with the role and name the agent interface finds it by.
//! Screens build themselves from these, so a widget looks and behaves the same everywhere.

pub mod amethyst;
mod button;
pub mod card_chooser;
mod check;
mod dock;
mod field;
mod icon_button;
pub mod icon_shadows;
pub mod icons;
mod list;
mod menu;
/// Panels and actions that fill the window or its safe area.
pub mod screen;
mod slider;
/// The panel and controls shared by the start and lobby screens.
pub mod start_panel;
mod toggle;
mod tooltip;
mod wheel;

pub use button::{button, pass_on, primary};
pub use check::check_mark;
pub use dock::{captioned, captioned_dock, dock_action, dock_sized, fit_dock_to_stage};
pub use field::{FieldState, Fields, field};
pub use icon_button::icon_button;
pub use icons::IconId;
pub use list::list;
pub use menu::{MenuGroup, MenuPage, MenuRow, context_menu, dropdown, menu, sheet_menu};
pub use slider::{STEP, level_at, slider};
pub use toggle::toggle;
pub use tooltip::{hover_tip, tip_label, tooltip};
pub use wheel::choice_wheel;

mod catalog;
pub use catalog::Widget;

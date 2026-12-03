//! The one tree: nodes, relations, the solve order, paint order, hit testing, input routing, the `Feature` trait.

pub mod browser;
mod feature;
pub mod focus_search;
pub mod hit;
pub mod input;
pub mod rebinds;
pub mod scroll;
mod shortcut;
mod slot;
pub mod targets;
mod touch;
mod tree;

pub use feature::{Context, Effect, Feature, FeatureSlot, StateUpdate};
pub use shortcut::{Keys, Label, Pressed, Reach, Shortcut};
pub use slot::{SizeClass, Slot};
pub use tree::{
    Anchor, Band, Candidate, KeepClear, Node, NodeQuery, NodeRef, ShapeAnchor, Show, SlotRef,
    SolvePhase, SolveStep, Space, Tree,
};

pub mod grid;

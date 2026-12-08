//! A choice among modes, including the ways to use a card.

mod view;

pub(super) use view::{modal_faces, way_faces, ways_with_centered_controls};

prompt_feature!(Mode, view::view, super::yes_no::own, view::details);

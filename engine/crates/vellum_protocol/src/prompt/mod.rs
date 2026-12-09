//! Prompts as the session sends them: a [`PromptView`] is a prompt as its seat sees it, and a
//! [`ClickRequest`] is what the UI sends back (`vellum_session::prompt` holds a prompt's state
//! and words it). A [`PromptView`] prints as a few lines of text (`text.rs`), for the
//! hand-written expectations of tests.

mod text;
mod view;

pub use text::MsgText;

pub use crate::protocol::ObjectId;
/// What a prompt's pick is for, which [`PromptView::purpose`] names, and its [`Shape`].
pub use vellum_card::{Purpose, Shape};
pub use view::{
    ButtonId, ButtonKind, Click, ClickReply, ClickRequest, CostSymbol, Lies, ManaSelection, Marked,
    ModeOption, ModeSelection, Pair, PartName, Phyrexian, Pile, PlaceName, PromptButton,
    PromptView, ShapeBody, Share, TapPreview, WayCaption, WayDisplay, Words, shape_name,
};

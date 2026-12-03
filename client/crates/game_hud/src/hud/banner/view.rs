use super::words;
use crate::art::spinner;
use game_table::words::Words;
use kit_base::tokens::{color, gradient, shadow, size, type_style};
use kit_frame::frame::Role;
use kit_ui::element::{Align, Element, Justify, Shown, column, holder, text};

/// The banner with the detail at `detail`: the gold title in capitals over the detail, on a
/// smoky shade that fades out toward its edges (`.step-banner`'s radial gradient).
pub(super) fn banner(detail: usize, words_of: &Words) -> Element {
    let (title, detail) = words(detail);
    let (title, detail) = (words_of.format(&title), words_of.format(&detail));
    let mut element = column()
        .name("step banner")
        .width(size::BANNER_WIDTH)
        .height(size::BANNER_HEIGHT)
        .align_items(Align::Center)
        .justify_content(Justify::Center)
        .gap(kit_base::tokens::space::M)
        .background_image(vec![gradient::BANNER])
        // It takes no pointer, so the permanents under it stay at hand, as the web's
        // `.step-banner` has `pointer-events: none`.
        .passes(true)
        .child(
            text(&words_of.upper(&title))
                .name("Combat")
                .style(type_style::BANNER_TITLE)
                .color(color::BANNER_TITLE)
                .drop_shadow(shadow::BANNER_TITLE.to_vec()),
        )
        .child(
            text(&detail)
                .style(type_style::BANNER_DETAIL)
                .color(color::BANNER_DETAIL),
        );
    element.role = Role::Region;
    element
}

/// The thinking indicator beneath the opponent's orb. The Baseline arcs turn with
/// the float's `icon_progress`. A `holder` keeps the usual float panel's metal rim
/// from showing as a faint rounded square around the indicator.
pub(super) fn thinking_ring() -> Element {
    let mut element = holder()
        .name("Opponent thinking")
        .width(spinner::SIZE)
        .height(spinner::SIZE)
        .passes(true);
    element.shows = Some(Shown::Layers(spinner::artwork()));
    element
}

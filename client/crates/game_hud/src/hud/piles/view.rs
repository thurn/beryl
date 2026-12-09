use game_art::badges::compact_unsigned;
use game_table::table::{PILE_SLOTS, PileShown, pile_name};
use game_table::words::Words;
use kit_ui::element::Element;
use kit_ui::widgets::tip_label;
use vellum_messages::Msg;

/// A stack badge shows just its count. A hover label names its pile as well.
pub(super) fn count_text(index: usize, count: u64, words: &Words) -> Element {
    let shown = compact_unsigned(count);
    if index == PILE_SLOTS {
        return tip_label(shown)
            .name(&format!("Stack count {count}"))
            .passes(true);
    }
    let (side, zone) = PileShown::of_index(index);
    // The tip names the zone alone, as a shared pile is named.
    let zone_name = pile_name(words, None, zone);
    let mut element =
        tip_label(words.format(&Msg::hud_remaining_pile_tip(zone_name, shown))).passes(true);
    element.name = format!("{} {count}", pile_name(words, side, zone));
    element
}

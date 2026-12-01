use beryl_protocol::protocol::ZoneName;
use game_table::table::{PILE_SLOTS, PileShown, pile_name};
use kit_ui::element::Element;
use kit_ui::widgets::tip_label;

/// A stack badge shows just its count. A hover label names its pile as well.
pub(super) fn count_text(index: usize, count: usize) -> Element {
    if index == PILE_SLOTS {
        return tip_label(count.to_string())
            .name(&format!("Stack count {count}"))
            .passes(true);
    }
    let (side, zone) = PileShown::of_index(index);
    let words = match zone {
        ZoneName::Library => "Library",
        ZoneName::Graveyard => "Graveyard",
        _ => "Exile",
    };
    let mut element = tip_label(format!("{words} \u{b7} {count}")).passes(true);
    element.name = format!("{} {count}", pile_name(side, zone));
    element
}

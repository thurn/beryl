use std::fmt::Write as _;

use super::{LifeLook, Message};
use game_art::badges::{compact_signed, compact_unsigned};
use game_table::words::Words;
use kit_base::tokens::{color, size, type_style};
use kit_frame::frame::Role;
use kit_ui::element::{Align, Element, Justify, Span, TextAlign, holder, text};
use vellum_messages::Msg;
use vellum_protocol::protocol::{ManaPool, Side};

/// A player's life total, if any: a player element that shows the number, named for whose it
/// is and the number, as "You 20", so that the tree's line for it says both. As a `target`, a
/// press on it clicks the open prompt on the player, as the web interface's `PlayerTarget`
/// (`ui/src/stage/PromptBar.tsx`) does.
///
/// On the desktop it is the web's `.life-orb-total`, large and bold in the cream of
/// `color::LIFE`; the phone's smaller orb keeps the prompt's title size. A float's top element
/// is drawn on a panel unless it says otherwise, and the total stands on its orb with none.
pub(super) fn life_total(
    side: Side,
    life: i64,
    (target, passes, look): (bool, bool, LifeLook),
) -> Element {
    let mut element = Element::new(Role::Player)
        .name(&format!("{} {life}", whose(side)))
        .style(look.style.style())
        .text_align(TextAlign::Center)
        .max_width(look.max_width())
        .color(color::LIFE)
        .background([0; 4])
        .border(([0; 4], 0.0));
    // Large life totals shrink to stay inside the orb's dark core so they do not run over the
    // bezel or adjacent player counter badges.
    element.style.fit = true;
    element.style.fit_least = look.fit_least();
    // A total the prompt can pick is a touch target as large as an icon button, the phone's
    // least, centred on the orb as the total is, so the orb around it still takes no press.
    // Any other total on the game screen lets the pointer through, as the orb does, to a card
    // of the phone's hand that stands behind it.
    if target {
        element = element
            .on_press(Message::Target(side))
            .min_width(size::ICON_BUTTON)
            .min_height(size::ICON_BUTTON);
    } else {
        element = element.passes(passes);
    }
    element.text = Some(compact_signed(life));
    element
}

/// One compact symbol and its count for each color of unspent mana. Both seats show each
/// count, including one (Arena, `2VW6ZzmS8U4 1:39.75`, `tovCPHl-gOM 44:02.8` and
/// `IACoyoys7w8 37:32.6`).
pub(super) fn pool_text(pool: ManaPool, max_width: f32) -> Element {
    holder()
        .name(&mana(pool))
        .gap(size::POOL_GAP)
        .max_width(max_width)
        .wrap(true)
        .justify_content(Justify::End)
        .align_items(Align::Center)
        .passes(true)
        .children(entries(pool).map(|(count, symbol)| {
            let words = format!("{{{symbol}}}{}", compact_unsigned(count));
            let mut entry = text(&words)
                .style(type_style::FLOATING_MANA)
                .color(color::LIFE)
                .shrink(0.0);
            #[expect(clippy::cast_possible_truncation, reason = "a short text")]
            entry.spans.push(Span {
                range: 3..words.len() as u32,
                style: type_style::POOL_COUNT,
                color: None,
            });
            entry
        }))
}

/// Each kind of mana in `pool`, with how much of it there is, in the order W, U, B, R, G and
/// then colorless, leaving out the kinds there is none of.
fn entries(pool: ManaPool) -> impl Iterator<Item = (u64, char)> {
    [
        (pool.white, 'W'),
        (pool.blue, 'U'),
        (pool.black, 'B'),
        (pool.red, 'R'),
        (pool.green, 'G'),
        (pool.colorless, 'C'),
    ]
    .into_iter()
    .filter(|&(count, _)| count > 0)
}

/// By how much `side`'s life total changed, with its sign, as "-1". Its name in the tree also
/// says whose total it is, as "Opponent -1", so that both players' changes, which stand side
/// by side in the tree, are told apart when both lose the same amount at once.
pub(super) fn life_change(side: Side, by: i64, words: &Words) -> Element {
    let mut element = text(&format!("{} {by:+}", whose(side)))
        .style(type_style::TITLE)
        // A float is a top-level element, which gets a panel unless its fill and border are
        // clear, as the life total's are. Without this the pop-up counts as painted over the
        // phase toggles it overlaps when the number is wide.
        .background([0; 4])
        .border(([0; 4], 0.0))
        .passes(true);
    element.text = Some(change_text(by, words));
    element
}

/// `by` with its sign, as the number that floats up from a life total reads. The text is
/// formatted when the view is built, never per frame.
pub(super) fn change_text(by: i64, words: &Words) -> String {
    let magnitude = by.unsigned_abs();
    if magnitude >= 10_000 {
        let compact = compact_unsigned(magnitude);
        return if by < 0 {
            format!("-{compact}")
        } else {
            format!("+{compact}")
        };
    }
    let how_much = i64::try_from(magnitude).unwrap_or(i64::MAX);
    words.format(&if by < 0 {
        Msg::hud_counts_loss(how_much)
    } else {
        Msg::hud_counts_gain(how_much)
    })
}

/// Whose life total the element named `name` by [`life_total`] is: the inverse of its naming,
/// kept beside it so that a press on a total never depends on its words elsewhere.
pub fn life_side(name: &str) -> Option<Side> {
    let (owner, life) = name.rsplit_once(' ')?;
    life.parse::<i64>().ok()?;
    (0..6).map(Side::new).find(|&side| whose(side) == owner)
}

/// Whose total an element shows, in its name: each opponent past the first is numbered by the
/// side they sit at, so that each total has a name of its own.
fn whose(side: Side) -> &'static str {
    match side.index() {
        0 => "You",
        1 => "Opponent",
        2 => "Opponent 2",
        3 => "Opponent 3",
        4 => "Opponent 4",
        _ => "Opponent 5",
    }
}

/// Unspent mana as text, the pool's name in the tree, as "{U}2 {G}1".
fn mana(pool: ManaPool) -> String {
    let mut out = String::new();
    for (count, symbol) in entries(pool) {
        if !out.is_empty() {
            out.push(' ');
        }
        let _ = write!(out, "{{{symbol}}}{count}");
    }
    out
}

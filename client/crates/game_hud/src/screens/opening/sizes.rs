//! How large the opening's pieces are and where the opening stands, on the desktop's single
//! row and the phone's rows.

use glam::Vec2;
use kit_base::data::Card;
use kit_base::data::profiles::{ScreenMetrics, SingleRow, SlotName, WrappedHand};
use kit_base::geometry::Rect;
use kit_base::tokens::size;
use kit_space::arrange::Grid;
use kit_text::text::TypeStyle;
use kit_ui::element::Align;

use super::{COIN, NOTE, Presentation, TITLE};
use game_table::profiles::Profile;
use game_table::table::ScreenProjection;

/// How far one step away from the middle of the hand turns and lowers a card.
#[derive(Clone, Copy)]
pub(super) struct Fan {
    pub(super) turn: f32,
    pub(super) drop: f32,
}

/// The span of the tilted cards before scaling. Each card rotates about its bottom centre.
#[expect(
    clippy::cast_precision_loss,
    reason = "an opening hand holds only a few cards"
)]
fn fan_width(metrics: SingleRow, shape: Card, count: usize) -> f32 {
    let count = count.max(1);
    let middle = (count - 1) as f32 / 2.0;
    let height = metrics.card * shape.height / shape.width;
    let turn = metrics.fan_turn.to_radians();
    let right = (0..count)
        .map(|index| {
            let offset = index as f32 - middle;
            let (sin, cos) = (offset * turn).sin_cos();
            offset * (metrics.card + metrics.card_gap)
                + cos.abs() * metrics.card / 2.0
                + (sin * height).max(0.0)
        })
        .fold(0.0, f32::max);
    2.0 * right
}

/// About how many lines `words` take wrapped at `width` in type `size` points high, taking a
/// letter of the body face as half its size wide, so that the phone's hand leaves the room
/// before the text is shaped.
#[expect(
    clippy::cast_precision_loss,
    reason = "a line under the title holds only a few dozen letters"
)]
fn note_lines(words: &str, size: f32, width: f32) -> f32 {
    let letter = size / 2.0;
    (words.chars().count() as f32 * letter / width.max(letter))
        .ceil()
        .max(1.0)
}

/// How large the opening's pieces are and where it stands, on one layout.
pub(super) struct Sizes {
    /// Window points per stage point when the desktop opening is projected.
    pub(super) header_scale: Option<f32>,
    pub(super) fan: Option<Fan>,
    /// How far the group's top stands below the window's top.
    pub(super) top: f32,
    pub(super) coin_height: f32,
    pub(super) coin_gap: f32,
    pub(super) coin_label_gap: f32,
    /// Where the words of the coin stand in its row.
    pub(super) coin_align: Align,
    pub(super) coin: TypeStyle,
    pub(super) title: TypeStyle,
    pub(super) title_gap: f32,
    /// The line under the title about the opponent's declaration ([`super::note`]), and the width it
    /// wraps at.
    pub(super) note: TypeStyle,
    pub(super) note_width: f32,
    /// The width of each card of the hand, and of each card on its way to the bottom.
    pub(super) card: f32,
    pub(super) slot: f32,
    pub(super) card_gap: f32,
    pub(super) slot_gap: f32,
    pub(super) slots_gap: f32,
    /// A limit on the number of hand cards in one row, and the height available for them.
    pub(super) hand_columns: Option<usize>,
    pub(super) hand_height: Option<f32>,
}

impl Sizes {
    pub(super) fn for_profile(shown: &Presentation, profile: Profile) -> Self {
        let opening = profile.data().hud.opening;
        let room = profile
            .slot(SlotName::Opening)
            .expect("validated opening slot")
            .rect;
        if let Some(wrapped) = opening.wrapped_hand {
            let screen = profile.data().screen.expect("validated wrapped opening");
            Self::wrapped(
                shown,
                (wrapped, profile.card()),
                room,
                profile.window().size.width,
                screen,
            )
        } else {
            let window = profile.window();
            let inset = window.safe_area;
            // The chooser is centred in the window, so the larger inset sets the limit
            // on both sides of the fan.
            let safe_width = (window.size.width - 2.0 * inset.left.max(inset.right)).max(0.0);
            Self::single_row(
                room.y,
                opening.single_row.expect("validated single-row opening"),
                profile.screen_projection(),
                (shown.rows, profile.card()),
                safe_width,
            )
        }
    }

    /// Sizes the desktop fan to fit the safe width, including the tilted corners.
    fn single_row(
        top: f32,
        metrics: SingleRow,
        projection: ScreenProjection,
        (count, shape): (usize, Card),
        safe_width: f32,
    ) -> Self {
        let scale = projection.scale;
        // Use the whole hand's count so moving a card to a bottom slot keeps the card size.
        let fan_width = fan_width(metrics, shape, count);
        let hand_scale = scale.min(safe_width / (fan_width + 2.0 * metrics.card_gap));
        let text_style = |style: TypeStyle| TypeStyle {
            size: style.size * scale,
            letter_spacing: style.letter_spacing * scale,
            ..style
        };
        Self {
            header_scale: Some(scale),
            fan: Some(Fan {
                turn: metrics.fan_turn.to_radians(),
                drop: metrics.fan_drop * hand_scale,
            }),
            top: projection.origin.y + top * scale,
            coin_height: metrics.coin_height * scale,
            coin_gap: metrics.coin_gap * scale,
            coin_label_gap: size::OPENING_COIN_LABEL_GAP * scale,
            coin_align: Align::Center,
            coin: text_style(COIN),
            title: text_style(TITLE),
            title_gap: metrics.title_gap * scale,
            note: text_style(NOTE),
            note_width: safe_width,
            card: metrics.card * hand_scale,
            slot: metrics.slot * hand_scale,
            card_gap: metrics.card_gap * hand_scale,
            slot_gap: metrics.slot_gap * hand_scale,
            slots_gap: metrics.slots_gap * scale,
            hand_columns: None,
            hand_height: None,
        }
    }

    /// The phone's in `window` (`.phone-opening`, `phoneCardWidth` in
    /// `ui/src/screens/Opening.tsx`): the hand in rows of four cards, as large as fit between
    /// the coin and the dock with `rows` rows of the hand, `slots` slots for cards going to the
    /// bottom and `actions` buttons in the dock.
    fn wrapped(
        shown: &Presentation,
        (wrapped, card): (WrappedHand, Card),
        room: Rect,
        width: f32,
        screen: ScreenMetrics,
    ) -> Self {
        let Presentation {
            rows,
            slots,
            actions,
            ..
        } = *shown;
        // Reserve space while cards move from the hand into the bottom slots.
        let rows = rows.div_ceil(wrapped.per_row.get());
        let narrow = width < wrapped.narrow_below;
        let coin = if narrow {
            wrapped.coin_narrow
        } else {
            wrapped.coin
        };
        let per_row = wrapped.per_row.get() as f32;
        // The note's line, when there is one, stands between the title and its gap.
        let note_style = TypeStyle {
            size: wrapped.coin_line,
            ..NOTE
        };
        let note_line = shown.note.map_or(0.0, |words| {
            note_lines(words, note_style.size, room.width)
                * note_style.size
                * note_style.line_height
        });
        let header = coin / 2.0
            + wrapped.coin_line
            + wrapped.coin_gap
            + wrapped.title
            + note_line
            + wrapped.title_gap;
        let footer = wrapped.dock_bottom
            + if actions > 0 {
                actions as f32 * screen.action_height + (actions - 1) as f32 * screen.action_gap
            } else {
                wrapped.no_actions
            };
        let most = if narrow {
            wrapped.card_most_narrow
        } else {
            wrapped.card_most
        };
        let reserved_gap = if slots > 0 { wrapped.slots_gap } else { 0.0 };
        let card_rows = rows as f32 + if slots > 0 { wrapped.slot_scale } else { 0.0 };
        let aspect = card.height / card.width;
        let height = room.height - header - footer - reserved_gap;
        let row_gaps = rows.saturating_sub(1) as f32 * wrapped.gap;
        let card = Grid::fitting_width(
            Vec2::new(room.width, height - row_gaps),
            Vec2::new(per_row, card_rows),
            Vec2::new(wrapped.gap, 0.0),
            aspect,
        )
        .min(most)
        .max(0.0)
        .floor();
        let slot = if slots > 0 {
            let room = room.width - wrapped.slot_edge;
            (wrapped.slot_scale * card)
                .min((room - (slots - 1) as f32 * wrapped.gap) / slots as f32)
        } else {
            card
        };
        Self {
            header_scale: None,
            fan: None,
            top: room.y - coin / 2.0,
            coin_height: coin + wrapped.coin_line,
            coin_gap: wrapped.coin_gap,
            coin_label_gap: 0.0,
            coin_align: Align::End,
            coin: TypeStyle {
                size: wrapped.coin_line,
                ..COIN
            },
            title: TypeStyle {
                size: wrapped.title,
                ..TITLE
            },
            title_gap: wrapped.title_gap,
            note: note_style,
            note_width: room.width,
            card,
            slot,
            card_gap: wrapped.gap,
            slot_gap: wrapped.gap,
            slots_gap: wrapped.slots_gap,
            hand_columns: Some(wrapped.per_row.get()),
            hand_height: Some((height - if slots > 0 { slot * aspect } else { 0.0 }).max(0.0)),
        }
    }
}

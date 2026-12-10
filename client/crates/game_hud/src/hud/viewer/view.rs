//! The viewer that shows cards from a pile, such as a graveyard, or the Revealed Cards pile.
//!
//! A pile's cards are its scene objects (`Show`): each box of the viewer's grid shows
//! one, and the table moves the card from its pile into the box and back (`table::shown`), so
//! that it is the same card on the table and in the viewer. The faces of the Revealed Cards
//! pile are second elements, not scene objects, so its viewer draws them flat (`Shown::Face`).
//! A crowded battlefield row that stands as one pile lists its permanents the same way, and a
//! press on one in the grid does what a press on it on the table does.

use super::Message;
use crate::inspect::Viewed;
use game_table::faces::FaceList;
use game_table::profiles::Profile;
use game_table::words::Words;
use glam::Vec2;
use kit_base::data::profiles::SlotName;
use kit_base::geometry::Rect;
use vellum_messages::Msg;
use vellum_protocol::PlayerView;
use vellum_protocol::protocol::{ObjectId, Side, ZoneName};
use vellum_protocol::script::SeenCards;

use super::revealed::RevealedFace;
use crate::hud::piles::pile_cards;
use game_table::table::{row_slots, tucked_cards};
use kit_base::data::Card;
use kit_base::tokens::{color, size, space, type_style};
use kit_frame::frame::{ElementId, Role};
use kit_scene::Show;
use kit_scene::browser::{scroll_grid, viewer_columns, viewer_dialog};
use kit_space::arrange::Grid;
use kit_ui::element::{Anchor, Element, Shown, TextAlign, column, text};
use kit_ui::input::{FaceSize, Size};
use kit_ui::widgets::screen::row_viewer;
use kit_ui::widgets::{icon_button, icons, primary};
use vellum_protocol::protocol::RowName;

/// The viewer the game screen shows, if one is open (`HudIn::viewing`): the cards of a pile,
/// the top one first, or the faces of the Revealed Cards pile, in a grid that scrolls past two
/// rows. Its close button and Escape close it (`Dismiss::Viewer`).
#[must_use]
pub(super) fn dialog(
    (window, centre, card): (Size, Vec2, Card),
    view: Option<&PlayerView>,
    viewing: Option<Viewed>,
    revealed: &[RevealedFace],
    words: &Words,
) -> Option<Element> {
    let (title, boxes) = match viewing? {
        Viewed::Pile(side, zone) => {
            let view = view?;
            let mut slots = pile_cards(view, side, zone);
            slots.reverse();
            let boxes: Vec<Element> = slots
                .iter()
                .map(|&slot| object_box(view, slot, card))
                .collect();
            (pile_title(side, zone), boxes)
        }
        Viewed::Attached(host) => {
            let view = view?;
            let name = view
                .objects
                .iter()
                .find(|object| object.slot == host)?
                .name
                .as_deref()?;
            let boxes = std::iter::once(host)
                .chain(tucked_cards(view, host).map(|object| object.slot))
                .map(|slot| object_box(view, slot, card))
                .collect();
            (Msg::literal(name), boxes)
        }
        // Done closes the viewer and restores the pile (IHPV6yRaFlk 20:25.5).
        Viewed::Revealed => {
            return Some(row_viewer(
                window,
                &words.format(&Msg::hud_viewer_revealed()),
                revealed.iter().map(|face| face_box(face, card)),
                primary(&words.format(&Msg::prompt_done())).on_press(Message::Close),
            ));
        }
        Viewed::Row { side, row } => {
            let view = view?;
            let boxes: Vec<Element> = row_slots(view, side, row)
                .into_iter()
                .map(|slot| object_box(view, slot, card))
                .collect();
            (row_title(side, row), boxes)
        }
    };
    let count = boxes.len();
    let close = icon_button(icons::CLOSE, "close").on_press(Message::Close);
    let available = window.width - 2.0 * space::L;
    let columns =
        Grid::fitting_columns(available, size::VIEWER_CARD, size::VIEWER_GAP).min(viewer_columns());
    Some(viewer_dialog(
        (window, centre),
        (
            &words.format(&title),
            &words.format(&count_text(count, viewing?)),
        ),
        count.min(columns),
        size::VIEWER_MIN_WIDTH.min(window.width),
        Some(close),
        scroll_grid(boxes, columns),
        vec![],
    ))
}

/// What the viewer of `side`'s pile of `zone` (or the shared pile when `side` is `None`) is
/// called. Shared piles use MTG Arena's titles ("Library", "Graveyard", "Exile").
pub fn pile_title(side: Option<Side>, zone: ZoneName) -> Msg {
    let owner = Msg::hud_notices_opponent();
    match (side, zone) {
        (Some(Side::YOU) | None, ZoneName::Library) => Msg::hud_library(),
        (Some(Side::OPPONENT), ZoneName::Library) => Msg::hud_viewer_opponent_library(owner),
        (Some(Side::YOU), ZoneName::Graveyard) => Msg::hud_viewer_your_graveyard(),
        (Some(Side::YOU), _) => Msg::hud_viewer_your_exile(),
        (Some(Side::OPPONENT), ZoneName::Graveyard) => Msg::hud_viewer_opponent_graveyard(owner),
        (Some(Side::OPPONENT), _) => Msg::hud_viewer_opponent_exile(owner),
        (Some(_), _) => unreachable!("two seats"),
        (None, ZoneName::Graveyard) => Msg::hud_graveyard(),
        (None, _) => Msg::hud_viewer_exile(),
    }
}

/// What the viewer of `side`'s collapsed battlefield row `row` is called. Arena has no such
/// viewer, so the titles name the row as plainly as the piles' titles name a pile.
fn row_title(side: Side, row: RowName) -> Msg {
    let owner = Msg::hud_notices_opponent();
    match (side, row) {
        (Side::YOU, RowName::Creatures) => Msg::hud_viewer_creatures(),
        (Side::YOU, RowName::Lands) => Msg::hud_viewer_lands(),
        (Side::YOU, RowName::Others) => Msg::hud_viewer_permanents(),
        (Side::OPPONENT, RowName::Creatures) => Msg::hud_viewer_opponent_creatures(owner),
        (Side::OPPONENT, RowName::Lands) => Msg::hud_viewer_opponent_lands(owner),
        (Side::OPPONENT, RowName::Others) => Msg::hud_viewer_opponent_permanents(owner),
        _ => unreachable!("two seats"),
    }
}

/// How many cards the viewer lists, as the web's `viewerCount` says it.
fn count_text(count: usize, viewed: Viewed) -> Msg {
    if matches!(viewed, Viewed::Attached(_)) {
        return Msg::literal("");
    }
    let library = matches!(viewed, Viewed::Pile(_, ZoneName::Library));
    count_words(count, library)
}

/// `count` cards, "Card" in a library's viewer and "card" elsewhere.
pub fn count_words(count: usize, library: bool) -> Msg {
    let count = i64::try_from(count).unwrap_or(i64::MAX);
    if library {
        Msg::hud_viewer_library_cards(count)
    } else {
        Msg::hud_viewer_cards(count)
    }
}

/// A box of the grid, the shape of `card`, named `name`.
fn card_box(name: &str, card: Card) -> Element {
    Element::new(Role::Region)
        .name(name)
        .width(size::VIEWER_CARD)
        .height(size::VIEWER_CARD * card.height / card.width)
}

/// The box that shows the scene object in `slot`, named for its card and slot, as a locator
/// names a card ("Island #8").
pub fn object_box(view: &PlayerView, slot: ObjectId, card: Card) -> Element {
    let object = view.objects.iter().find(|object| object.slot == slot);
    let name = object
        .and_then(|object| object.name.as_deref())
        .unwrap_or("card");
    let mut element = card_box(&format!("{name} #{}", slot.0), card);
    element.show = Some(Show::object(ElementId(u32::from(slot.0))));
    element
}

/// The box that shows a revealed face flat.
fn face_box(face: &RevealedFace, card: Card) -> Element {
    let mut element = card_box(&format!("{} #{}", face.name, face.slot.0), card);
    element.shows = face.face.map(|id| Shown::Face(id, FaceSize::Board));
    element
}

/// The private browser uses the revealed-card viewer's grid over the dimmed table.
#[must_use]
pub fn seen_cards(
    profile: Profile<'_>,
    faces: &FaceList,
    look: &SeenCards,
    words: &Words,
) -> Option<Element> {
    let window = profile.window();
    let slot = profile.slot(SlotName::Viewer)?.rect;
    let area = profile.fitted_stage().map_or_else(
        || Rect {
            x: slot.x + window.safe_area.left,
            y: slot.y + window.safe_area.top,
            width: slot.width - window.safe_area.left - window.safe_area.right,
            height: slot.height - window.safe_area.top - window.safe_area.bottom,
        },
        |(stage, _)| stage,
    );
    let card = profile.card();
    let aspect = card.width / card.height;
    let height = area.height * 0.36; // scene-literals: 0.36 is the card height at 2VW6ZzmS8U4 8:43.67.
    let title_y = 0.086; // scene-literals: 0.086 is the heading center at 2VW6ZzmS8U4 8:43.67.
    let cards_y = 0.456; // scene-literals: 0.456 is the card center at 2VW6ZzmS8U4 8:43.67.
    let done_y = 0.814; // scene-literals: 0.814 is the Done button center at 2VW6ZzmS8U4 8:43.67.
    let max_grid_height = area.height * (done_y - title_y) / 2.0 + space::L;
    let width = (height * aspect).min(area.width - 2.0 * space::L);
    let boxes: Vec<_> = look
        .cards
        .iter()
        .map(|seen| {
            let mut element = card_box(&format!("{} #{}", seen.name, seen.slot.0), card)
                .width(width)
                .height(width / aspect);
            element.shows = faces
                .find(&seen.name)
                .map(|face| Shown::Face(face, FaceSize::Board));
            element
        })
        .collect();
    let columns = Grid::fitting_columns(area.width - 2.0 * space::L, width, size::VIEWER_GAP)
        .min(viewer_columns());
    let at = |mut element: Element, y: f32| {
        element.anchor = Some(Anchor::Point(
            Vec2::new(area.x + area.width * 0.5, area.y + area.height * y),
            Vec2::splat(0.5),
        ));
        element
    };
    let title = text(&words.format(&look.title))
        .style(type_style::TITLE)
        .text_align(TextAlign::Center);
    let done = primary(&words.format(&look.done))
        .min_height(profile.data().checks.target_points)
        .on_press(Message::AcknowledgeSeenCards);
    let mut overlay = column()
        .name("overlay")
        .width(window.size.width)
        .height(window.size.height)
        .background(color::TRAY_SHADE)
        .holds_focus()
        .modal()
        .child(at(title, title_y))
        .child(at(
            scroll_grid(boxes, columns).max_height(max_grid_height),
            cards_y,
        ))
        .child(at(done, done_y));
    overlay.anchor = Some(Anchor::Point(Vec2::ZERO, Vec2::ZERO));
    Some(overlay)
}

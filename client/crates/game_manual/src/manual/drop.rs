//! Dropping cards on the manual table (docs/manual-multiplayer.md, "Drag"): while a card is
//! held, the place it would land is outlined, and letting it go there sends the actions the
//! web's `dropAction` (`ui/src/table/dropActions.ts`) makes. Where a card lands is found as the
//! web's `destinationAt` (`ui/src/table/dropZones.ts`) finds it: a pile under the pointer, then
//! a card on the battlefield (its row, beside it), in a hand or on the stack, and otherwise the
//! area of the table the pointer is over (`desktopDropAreas`): each side's hand, its creatures'
//! row, and the back row's lands and other permanents. Several cards dropped on the top of a
//! library open the order tray instead (`super::order`).

use glam::Vec2;
use vellum_messages::Msg;
use vellum_protocol::PlayerView;
use vellum_protocol::protocol::table_action::{self as table, Position, Row, Selection, Zone};
use vellum_protocol::protocol::{
    ObjectId, ObjectView, RowName, Side, TableAction, TableObjectRef, ZoneName,
};
use vellum_protocol::script::Subject;

use super::commands::{move_cards, seat};
use game_table::table::{DropZone, Place};
use game_table::words::Words;
use kit_base::data::flat::DropTarget;
use kit_base::tokens::{color, ratio, type_style};
use kit_frame::frame::{Frame, Resolved, Role, StateBits};
use kit_ui::element::{Align, Anchor, Element, Justify, column, text};
use kit_ui::input::Rect;

/// A dropped card: its slot in the view, the reference the table knows it by, and the zone it
/// was in when it was taken.
type Found = (ObjectId, TableObjectRef, Zone);

/// What a dropped card lands in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Pile(ZoneName),
    Hand,
    Stack,
    Row(RowName),
}

/// Which end of a library a card dropped on it goes to: the upper half of the library's box is
/// its top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Top,
    Bottom,
}

/// Where a held card would land: what, whose, the box outlined on the screen, the end of a
/// library, and the permanent it was dropped on, if any.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Destination {
    pub area: Area,
    pub side: Side,
    pub rect: Rect,
    pub end: Option<End>,
    pub on: Option<ObjectId>,
}

impl Destination {
    /// Whether a spell dropped here can use its Auto Tap preview.
    #[must_use]
    pub fn casts(&self) -> bool {
        self.area == Area::Stack || (matches!(self.area, Area::Row(_)) && self.side == Side::YOU)
    }
}

/// The name of the outline of the place a held card would land.
pub const TARGET: &str = "drop-target";

/// Turns a drawn object or a registered empty-space region into a manual destination.
#[must_use]
pub fn destination(
    hit: Option<&Resolved>,
    frame: &Frame,
    at: Vec2,
    view: &PlayerView,
) -> Option<Destination> {
    hit.and_then(|element| on_element(element, at, view))
        .or_else(|| {
            let region = frame.drop_region_at(at)?;
            let (side, area) = match DropZone::from_id(region.id)? {
                DropZone::Hand(side) => (side, Area::Hand),
                DropZone::Row(side, row) => (side, Area::Row(row)),
            };
            Some(Destination {
                area,
                side,
                rect: region.bounds,
                end: None,
                on: None,
            })
        })
}

fn on_element(element: &Resolved, at: Vec2, view: &PlayerView) -> Option<Destination> {
    let Some(Place::Card { zone, side, row }) = Place::in_frame(element.place) else {
        return None;
    };
    if !matches!(element.role, Role::Card | Role::Pile) || element.state.has(StateBits::HELD) {
        return None;
    }
    let slot = u16::try_from(element.id.0).ok().map(ObjectId);
    let area = match zone {
        ZoneName::Library | ZoneName::Graveyard | ZoneName::Exile => Area::Pile(zone),
        _ if element.role == Role::Pile => return None,
        ZoneName::Battlefield => Area::Row(row.unwrap_or(RowName::Creatures)),
        ZoneName::Hand => Area::Hand,
        ZoneName::Stack => Area::Stack,
        _ => return None,
    };
    let on = match area {
        Area::Row(_) => slot,
        _ => None,
    };
    let side = match area {
        Area::Stack => Side::YOU,
        _ => on
            .and_then(|slot| object(view, slot))
            .map_or(side, |object| object.controller),
    };
    Some(located(
        Destination {
            area,
            side,
            rect: bounds(&element.corners),
            end: None,
            on,
        },
        at,
    ))
}

/// A library's destination with the end of it that `at` is over.
fn located(found: Destination, at: Vec2) -> Destination {
    if found.area != Area::Pile(ZoneName::Library) {
        return found;
    }
    let end = if at.y < found.rect.y + found.rect.height / 2.0 {
        End::Top
    } else {
        End::Bottom
    };
    Destination {
        end: Some(end),
        ..found
    }
}

/// The box on the screen round `corners`.
fn bounds(corners: &[Vec2; 4]) -> Rect {
    let low = corners
        .iter()
        .fold(Vec2::INFINITY, |low, &corner| low.min(corner));
    let high = (corners.iter()).fold(Vec2::NEG_INFINITY, |high, &corner| high.max(corner));
    Rect {
        x: low.x,
        y: low.y,
        width: high.x - low.x,
        height: high.y - low.y,
    }
}

/// Whether `cards` may land at `to` at `view` (`available` in dropActions.ts): at a table of one
/// only the stack is open on the opponent's side, and a hidden zone, a library or a hand, takes
/// only cards its owner or a lent zone lets in (`canMoveInto` in `ui/src/table/zoneAccess.ts`).
#[must_use]
pub fn available(view: &PlayerView, to: &Destination, cards: &[ObjectId]) -> bool {
    let Some(table) = &view.table else {
        return false;
    };
    if to.side == Side::OPPONENT && table.seats != 2 {
        return to.area == Area::Stack;
    }
    let zone = match to.area {
        Area::Pile(ZoneName::Library) => ZoneName::Library,
        Area::Hand => ZoneName::Hand,
        _ => return true,
    };
    let lent = (table.acting.iter()).any(|grant| grant.side == to.side && grant.zone == zone);
    to.side == Side::YOU
        || lent
        || cards.iter().all(|&slot| {
            object(view, slot).is_some_and(|card| {
                card.owner == to.side || (card.zone == zone && card.zone_side == Some(to.side))
            })
        })
}

/// The actions that put `cards` where they land at `to`, let go at `at`, at `view`, whose
/// battlefield `frame` shows (`dropAction` in dropActions.ts). On the battlefield, cards from
/// elsewhere enter it; a permanent attached to something else comes off; one the other side
/// controls changes control; one from another row is pinned to this one; and one already in this
/// row moves to where it was let go among the row's other cards. Elsewhere each run of cards
/// from one zone moves as one action, to the top of a pile or library, the bottom of a hand, or
/// the end of the library it was let go over, in the order the cards were taken, the first on
/// top.
#[must_use]
pub fn actions(
    view: &PlayerView,
    frame: &Frame,
    cards: &[ObjectId],
    to: &Destination,
    at: Vec2,
) -> Vec<TableAction> {
    let Some(table) = &view.table else {
        return Vec::new();
    };
    let found: Vec<Found> = (cards.iter())
        .filter_map(|&slot| {
            let action = (table.object_actions.iter())
                .find(|action| action.subject == Subject::Object { slot })?;
            Some((slot, action.reference.clone(), action.zone))
        })
        .collect();
    let seat = seat(view, to.side);
    let zone = match to.area {
        Area::Stack => Zone::Stack,
        Area::Hand => Zone::Hand(seat),
        Area::Pile(ZoneName::Library) => Zone::Library(seat),
        Area::Pile(ZoneName::Exile) => Zone::Exile(seat),
        Area::Pile(_) => Zone::Graveyard(seat),
        Area::Row(row) => return battlefield(view, frame, &found, to, (row, at)),
    };
    let end = to.end.unwrap_or(if to.area == Area::Hand {
        End::Bottom
    } else {
        End::Top
    });
    let mut groups = runs(&found);
    // Each move puts its run at the same end of the pile, so for the top the last run moves
    // first and the first run ends on top.
    if end == End::Top {
        groups.reverse();
    }
    let position = match end {
        End::Top => Position::Top,
        End::Bottom => Position::Bottom,
    };
    groups
        .into_iter()
        .map(|(from, objects)| move_cards(objects, from, table::Destination::Zone(zone), position))
        .collect()
}

/// The one action a drop sends for its `actions`: the only one, or a batch of several, as the
/// web's `dropAction` sends a drop (`batch` in dropActions.ts), so that the table applies or
/// refuses the whole drop at once and its log shows one line that one undo takes back.
#[must_use]
pub fn batch(mut actions: Vec<TableAction>) -> Option<TableAction> {
    if actions.len() > 1 {
        Some(TableAction::Batch { actions })
    } else {
        actions.pop()
    }
}

/// The actions that put `found` cards on the battlefield in `row`, let go at `at`
/// (`placement` in dropActions.ts, without attaching a card to the permanent it was dropped on,
/// which the table's Attach command does).
fn battlefield(
    view: &PlayerView,
    frame: &Frame,
    found: &[Found],
    to: &Destination,
    (row, at): (RowName, Vec2),
) -> Vec<TableAction> {
    let entering: Vec<_> = found
        .iter()
        .filter(|(.., zone)| *zone != Zone::Battlefield)
        .collect();
    let arrivals: Vec<TableAction> = runs_of(&entering)
        .into_iter()
        .map(|(from, objects)| {
            let to = table::Destination::Zone(Zone::Battlefield);
            move_cards(objects, from, to, Position::Top)
        })
        .collect();
    let permanents: Vec<(ObjectId, &TableObjectRef, &ObjectView)> = (found.iter())
        .filter(|(.., zone)| *zone == Zone::Battlefield)
        .filter_map(|(slot, reference, _)| Some((*slot, reference, object(view, *slot)?)))
        .collect();
    // The permanents that `pick` chooses, as a selection on the battlefield, or `None` when it
    // chooses none, so that no action is sent for them.
    let moving = |pick: &dyn Fn(ObjectId, &ObjectView) -> bool| {
        let objects: Vec<TableObjectRef> = (permanents.iter())
            .filter(|(slot, _, object)| pick(*slot, object))
            .map(|(_, reference, _)| (*reference).clone())
            .collect();
        (!objects.is_empty()).then_some(Selection {
            objects,
            zone: Zone::Battlefield,
        })
    };
    let mut actions = Vec::new();
    let unattached =
        moving(&|_, object| object.attached_to.is_some_and(|host| Some(host) != to.on));
    actions.extend(unattached.map(|selection| TableAction::Unattach { selection }));
    let given = moving(&|_, object| object.controller != to.side);
    let seat = seat(view, to.side);
    actions.extend(given.map(|selection| TableAction::Give {
        selection,
        to: seat,
    }));
    let local = |object: &ObjectView| object.controller == to.side && object.attached_to.is_none();
    let row_of = |slot: ObjectId| row_in(frame, slot);
    let pinned = moving(&|slot, object| local(object) && row_of(slot) != Some(row));
    let row_name = match row {
        RowName::Creatures => Row::Creatures,
        RowName::Lands => Row::Lands,
        RowName::Others => Row::Others,
    };
    actions.extend(pinned.map(|selection| TableAction::Pin {
        selection,
        row: row_name,
    }));
    let reordered: Vec<ObjectId> = (permanents.iter())
        .filter(|(slot, _, object)| local(object) && row_of(*slot) == Some(row))
        .map(|(slot, ..)| *slot)
        .collect();
    if let Some(nth) = place_in_row(view, frame, (&reordered, row, to.side), at) {
        let moved = moving(&|slot, _| reordered.contains(&slot));
        actions.extend(moved.map(|selection| TableAction::Reorder {
            selection,
            position: Position::Nth(nth),
        }));
    }
    // A reorder counts places in the battlefield as it stands, so the cards from elsewhere
    // arrive after it.
    actions.extend(arrivals);
    actions
}

/// Where among `side`'s other cards in `row` the `moved` cards go, let go at `at`: before the
/// first card whose middle lies right of the pointer, or after the last, counted as places in
/// the view's battlefield with the moved cards left out. `None` when none moves or the row has
/// no other card.
fn place_in_row(
    view: &PlayerView,
    frame: &Frame,
    (moved, row, side): (&[ObjectId], RowName, Side),
    at: Vec2,
) -> Option<usize> {
    if moved.is_empty() {
        return None;
    }
    let order: Vec<ObjectId> = (view.battlefield.iter().copied())
        .filter(|slot| !moved.contains(slot))
        .collect();
    let mut neighbors: Vec<(usize, f32)> = (order.iter().enumerate())
        .filter_map(|(index, &slot)| {
            let object = object(view, slot)?;
            if object.attached_to.is_some() || object.controller != side {
                return None;
            }
            let element = card_element(frame, slot)?;
            let Some(Place::Card {
                row: Some(found), ..
            }) = Place::in_frame(element.place)
            else {
                return None;
            };
            let middle =
                element.corners.iter().map(|corner| corner.x).sum::<f32>() * ratio::QUARTER;
            (found == row).then_some((index, middle))
        })
        .collect();
    neighbors.sort_by(|a, b| a.1.total_cmp(&b.1));
    let before = neighbors.iter().find(|(_, x)| at.x < *x);
    match (before, neighbors.last()) {
        (Some((index, _)), _) => Some(*index),
        (None, Some((index, _))) => Some(index + 1),
        (None, None) => None,
    }
}

/// The row the card in `slot` lies in, as `frame` drew it.
fn row_in(frame: &Frame, slot: ObjectId) -> Option<RowName> {
    match Place::in_frame(card_element(frame, slot)?.place)? {
        Place::Card { row, .. } => row,
        Place::Layer | Place::Revealed | Place::SharedPile(_) => None,
    }
}

/// The card element of `slot` in `frame`.
fn card_element(frame: &Frame, slot: ObjectId) -> Option<&kit_frame::frame::Resolved> {
    (frame.resolved.iter())
        .find(|element| element.role == Role::Card && element.id.0 == u32::from(slot.0))
}

/// The cards in runs of one zone each, in order, each run's zone and references.
fn runs(found: &[Found]) -> Vec<(Zone, Vec<TableObjectRef>)> {
    runs_of(&found.iter().collect::<Vec<_>>())
}

fn runs_of(found: &[&Found]) -> Vec<(Zone, Vec<TableObjectRef>)> {
    let mut groups: Vec<(Zone, Vec<TableObjectRef>)> = Vec::new();
    for (_, reference, zone) in found {
        match groups.last_mut() {
            Some((last, objects)) if last == zone => objects.push(reference.clone()),
            _ => groups.push((*zone, vec![reference.clone()])),
        }
    }
    groups
}

/// The object in `slot` at `view`.
fn object(view: &PlayerView, slot: ObjectId) -> Option<&ObjectView> {
    view.objects.iter().find(|object| object.slot == slot)
}

/// The outline of where a held card would land, as the web's `.table-drop-target`: a bright
/// metal line round a faint glow, and over a library its two halves, Top and Bottom, the one
/// under the pointer lit. The pointer goes through it.
#[must_use]
pub fn target(to: &Destination, metrics: DropTarget, words: &Words) -> Element {
    let mut outline = column()
        .name(TARGET)
        .width(to.rect.width)
        .height(to.rect.height)
        .border((color::METAL_BRIGHT, metrics.rim))
        .radius(metrics.radius)
        .passes(true);
    outline.anchor = Some(Anchor::Point(Vec2::new(to.rect.x, to.rect.y), Vec2::ZERO));
    let Some(end) = to.end else {
        return outline;
    };
    let half = |label: &str, over: bool| {
        let (face, ink) = if over {
            (color::METAL_BRIGHT, color::DROP_HALF_INK)
        } else {
            (color::DROP_HALF, color::METAL_BRIGHT)
        };
        column()
            .name(label)
            .height(to.rect.height / 2.0)
            .align_items(Align::Center)
            .justify_content(Justify::Center)
            .background(face)
            .passes(true)
            .child(text(label).style(type_style::BODY).color(ink))
    };
    outline
        .child(half(&words.format(&Msg::table_drop_top()), end == End::Top))
        .child(half(
            &words.format(&Msg::table_drop_bottom()),
            end == End::Bottom,
        ))
}

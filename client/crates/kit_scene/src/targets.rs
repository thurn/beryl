//! The things keyboard focus can land on in one frame: the flat layer's controls (buttons,
//! prompt choices, sheet controls, list rows) and the objects on the table (cards, piles and
//! players), each object in the table group the owner of the scene maps its place to. The list
//! is a pure function of the frame, the modal scope and that mapping, so the host's focus keys
//! and the interface checks read the same list.

use glam::Vec2;
use kit_base::geometry::Rect;
use kit_frame::frame::{
    ElementId, Frame, Place, Resolved, Role, StateBits, picking::PickingSnapshot,
};
use kit_ui::layout::Layer;

use crate::hit::{Scratch, bounds, covered_at_least, is_within, uncovered_point, visible_bounds};

/// One thing focus can land on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// Its element id, which stays the same when the screen is laid out again.
    pub id: ElementId,
    /// Where it is: the flat layer, or the table zone of a scene object.
    pub place: Place,
    /// Its index in `Frame::resolved`, valid for this frame only.
    pub index: u32,
    /// The part of it shown on screen, in logical points: its box cut to its clip.
    pub rect: Rect,
    /// A point where a press reaches it, or its centre if the object can only be read.
    pub press: Vec2,
    pub group: Group,
    /// Whether the element takes pointer input in this frame.
    pub interactive: bool,
}

/// The groups of targets, in the order the group keys walk them: the table's groups first, in
/// the order of their numbers, then the controls at the screen's edge. The toolkit knows no
/// zones, so the owner of the scene maps each place on the table to a table group (for a card
/// game, the player's hand, their side of the table, the shared middle, the opponent's side,
/// the players and the piles, in that order).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    /// A group of table objects; lower numbers are walked first.
    Table(u8),
    /// The controls at the screen's edge, such as the main action button's column, a row of
    /// steps and a settings button.
    Edge,
    /// Everything inside an open modal sheet or menu, the only group while one is open.
    Sheet,
}

/// The part of the screen focus may move in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The whole screen.
    Screen,
    /// The subtree of one modal sheet or menu, named by its element id.
    Within(ElementId),
}

impl Scope {
    /// The scope the layer's focus order keeps to now (`Layer::focus_scope_root`), leaving out
    /// what waits for the table unless the layer is `open`.
    #[must_use]
    pub fn of(layer: &Layer, open: bool) -> Self {
        layer
            .focus_scope_root(open)
            .map_or(Self::Screen, Self::Within)
    }
}

/// What the owner of the scene says of one table object (`TableMap`): the table group it is
/// in, and the press target it shares with other objects, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableTarget {
    /// Its group: `Group::Table(group)`.
    pub group: u8,
    /// A key that is equal for objects a press treats as one, such as the cards of a crowded
    /// row drawn as one pile, which a press anywhere on opens, or a pile and its top card.
    /// Objects with the same key are one target. `None` for an object with a press of its own.
    pub shared: Option<u64>,
}

/// The owner of the scene's mapping from a table object to its group and shared press target.
/// It is asked of every element whose role is that of a table object (`Role::Card`,
/// `Role::Pile` or `Role::Player`), whether or not it can be pressed now: a card that cannot be
/// played can still be focused and read. `None` says the element is no table object, and it is
/// then judged as a flat control.
pub type TableMap<'a> = &'a dyn Fn(&Resolved) -> Option<TableTarget>;

/// A `TableMap` for a scene with no table, where every element is judged as a flat control.
#[must_use]
pub fn no_table(_: &Resolved) -> Option<TableTarget> {
    None
}

/// A table card at least this much covered by other elements is not a target: a press can
/// hardly find it, as a copy under a pile's top card, and the interface checks count it as
/// hidden for the same reason.
pub const MOSTLY_COVERED: f32 = 0.9;

/// The buffers a listing of targets measures in, kept between listings
/// (`focus_targets_into`).
#[derive(Default)]
pub struct Listing {
    scratch: Scratch,
    /// The shared press key of each target listed so far, by index.
    shared: Vec<Option<u64>>,
    /// Optional cache of the last frame's focus listing, enabled by [`Self::with_cache`].
    cache: Option<FocusCache>,
}

#[derive(Default)]
struct FocusCache {
    scope: Option<Scope>,
    snapshot: PickingSnapshot,
    table_targets: Vec<Option<TableTarget>>,
    next_table_targets: Vec<Option<TableTarget>>,
    targets: Vec<Target>,
    last_hit: bool,
}

impl Listing {
    /// A listing that reuses the previous frame's targets whenever the scope, table mapping,
    /// and every frame field that picking reads are unchanged.
    #[must_use]
    pub fn with_cache() -> Self {
        Self {
            cache: Some(FocusCache::default()),
            ..Self::default()
        }
    }

    /// Whether the most recent `focus_targets_into` call reused the cached listing because
    /// the scope, table mapping, and picking fields of the frame were unchanged.
    #[must_use]
    pub fn cache_hit(&self) -> bool {
        self.cache.as_ref().is_some_and(|cache| cache.last_hit)
    }

    /// The spatial overlap index built during the most recent non-cached `focus_targets_into`
    /// call (for the resting frame when `frame.lifted` was swapped).
    #[must_use]
    pub fn overlaps(&self) -> &crate::hit::Overlaps {
        &self.scratch.overlaps
    }

    /// The points tested for a press while listing since the last call (`Scratch::take_probes`).
    pub fn take_probes(&mut self) -> u64 {
        self.scratch.take_probes()
    }
}

/// Every target of `frame` inside `scope`, in tree order. A control that is disabled, or that
/// something covers wholly, is left out. Inside a sheet or menu that the frame does not draw,
/// there is nothing to focus. Outside a sheet or menu, the table objects `table` maps are
/// listed too (`TableMap`).
#[must_use]
pub fn focus_targets(frame: &Frame, scope: Scope, table: TableMap) -> Vec<Target> {
    let mut targets = Vec::new();
    focus_targets_into(frame, scope, table, &mut targets, &mut Listing::default());
    targets
}

/// `focus_targets`, written into `targets` in place of what it held, measured in the buffers
/// of `listing`, so that a caller that keeps both between listings allocates only while they
/// grow, or while the pointer holds a hand card up out of its place.
///
/// A hand card the pointer has up out of the fan is measured where it rests in the fan
/// (`Frame::lifted`), as the "reachable" check judges it: otherwise its rectangle would follow
/// the pointer, and the cards it covers while raised would seem covered.
pub fn focus_targets_into(
    frame: &Frame,
    scope: Scope,
    table: TableMap,
    targets: &mut Vec<Target>,
    listing: &mut Listing,
) {
    targets.clear();
    listing.shared.clear();
    if let Some(cache) = &mut listing.cache {
        cache.next_table_targets.clear();
        if scope == Scope::Screen {
            for element in &frame.resolved {
                if matches!(
                    element.role,
                    Role::Card | Role::Custom(_) | Role::Pile | Role::Player
                ) {
                    cache.next_table_targets.push(table(element));
                }
            }
        }
        if cache.scope == Some(scope)
            && cache.table_targets == cache.next_table_targets
            && frame.matches_picking(&cache.snapshot)
        {
            cache.last_hit = true;
            targets.extend_from_slice(&cache.targets);
            return;
        }
        cache.last_hit = false;
    }
    let root = match scope {
        Scope::Screen => None,
        Scope::Within(id) => {
            let Some(root) = (frame.resolved.iter())
                .position(|element| element.id == id && element.place == Place::Layer)
            else {
                return;
            };
            Some(root as u32)
        }
    };
    let original_frame = frame;
    let resting;
    let frame = if root.is_none() && !frame.lifted.is_empty() {
        let mut copy = frame.clone();
        copy.swap_lifted();
        resting = copy;
        &resting
    } else {
        frame
    };
    listing.scratch.overlaps.rebuild(frame);
    let group = if root.is_some() {
        Group::Sheet
    } else {
        Group::Edge
    };
    for (index, element) in frame.resolved.iter().enumerate() {
        let index = index as u32;
        let object = matches!(
            element.role,
            Role::Card | Role::Custom(_) | Role::Pile | Role::Player
        );
        if root.is_none()
            && object
            && let Some(mapped) = table(element)
        {
            add_table_object(frame, index, mapped, targets, listing);
            continue;
        }
        if element.place != Place::Layer
            || !element.interactive
            || element.state.has(StateBits::DISABLED)
            || root.is_some_and(|root| !is_within(frame, index, root))
        {
            continue;
        }
        let Some(press) = uncovered_point(frame, index, &mut listing.scratch) else {
            continue;
        };
        targets.push(Target {
            id: element.id,
            place: element.place,
            index,
            rect: visible_bounds(element).unwrap_or_else(|| bounds(element)),
            press,
            group,
            interactive: true,
        });
        listing.shared.push(None);
    }
    if let Some(cache) = &mut listing.cache {
        cache.scope = Some(scope);
        original_frame.capture_picking(&mut cache.snapshot);
        std::mem::swap(&mut cache.table_targets, &mut cache.next_table_targets);
        cache.targets.clear();
        cache.targets.extend_from_slice(targets);
    }
}

/// Adds a visible table object or grows the rectangle of an existing shared target. A member
/// wholly inside that rectangle cannot affect the target. Crowded piles can have hundreds of
/// such members, so only measure coverage when the result could change the listing.
fn add_table_object(
    frame: &Frame,
    index: u32,
    mapped: TableTarget,
    targets: &mut Vec<Target>,
    listing: &mut Listing,
) {
    let element = &frame.resolved[index as usize];
    if element.opacity <= 0.0 {
        return;
    }
    let Some(rect) = visible_bounds(element) else {
        return;
    };
    let merge = mapped.shared.and_then(|shared| {
        listing
            .shared
            .iter()
            .position(|&key| key == Some(shared))
            .map(|first| (first, union(targets[first].rect, rect)))
    });
    if merge.is_some_and(|(first, combined)| combined == targets[first].rect) {
        return;
    }
    if matches!(element.role, Role::Card | Role::Custom(_))
        && (frame.show_host(element.id).is_some()
            || covered_at_least(frame, index, MOSTLY_COVERED, &mut listing.scratch))
    {
        return;
    }
    if let Some((first, combined)) = merge {
        targets[first].rect = combined;
        return;
    }
    let press = uncovered_point(frame, index, &mut listing.scratch);
    if press.is_none() && element.interactive {
        return;
    }
    let press = press.unwrap_or_else(|| centre(rect));
    targets.push(Target {
        id: element.id,
        place: element.place,
        index,
        rect,
        press,
        group: Group::Table(mapped.group),
        interactive: element.interactive,
    });
    listing.shared.push(mapped.shared);
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect {
        x,
        y,
        width: (a.x + a.width).max(b.x + b.width) - x,
        height: (a.y + a.height).max(b.y + b.height) - y,
    }
}

fn centre(rect: Rect) -> Vec2 {
    Vec2::new(rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

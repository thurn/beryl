//! Battlefield row placement and the geometry shared by all placements in a window.

use vellum_protocol::PlayerView;
use vellum_protocol::protocol::{CardType, Combat, ObjectId, ObjectView, RowName, Side};

use std::borrow::Cow;

use super::{
    Group, PileRules, Placement, ROWS, Rest, Rules, Zones, host_slot, lay, members, row_index,
    side_index,
};
use crate::table::rows::{Beneath, Groups, NameIds, SameName, collapsed, face_up, grouped};
use crate::table::{
    Camera, FittedRow, Layout, MAX_SIDES, Place, RowArea, RowWindow, RowZoom, row_area,
};
use glam::{Quat, Vec3};
use kit_base::pose::Pose;
use kit_scene::hit::CELL;
use kit_space::arrange::row::{self as solver, Row};

/// The limits of a row for one layout and camera, independent of its cards and scroll offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RowFit {
    area: RowArea,
    y: f32,
    row: Row,
    /// The rightmost any row of the same side reaches, past which no card scrolled off this
    /// row's right end rests.
    limit: f32,
}

/// Each region's three rows' geometry, by side. The table rebuilds it when it fits its camera
/// to a new window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RowFits(Vec<[RowFit; 3]>);

impl RowFits {
    pub(crate) fn new(layout: &Layout, camera: &Camera) -> Self {
        Self(
            layout
                .regions
                .sides()
                .map(|side| {
                    let areas = ROWS.map(|row| row_area((layout, camera), side, row));
                    let limit = areas
                        .iter()
                        .map(|(area, _)| area.right)
                        .fold(f32::NEG_INFINITY, f32::max);
                    areas.map(|(area, y)| {
                        // The reachable check can miss one grid cell at either edge of the strip.
                        let row = Row::new(
                            [area.left, area.right],
                            area.centre,
                            y,
                            camera,
                            (camera.data.card.width, layout.strip + 2.0 * CELL),
                        );
                        RowFit {
                            area,
                            y,
                            row,
                            limit,
                        }
                    })
                })
                .collect(),
        )
    }

    pub(super) fn get(&self, side: Side, row: RowName) -> RowFit {
        self.0[side.index()][row_index(row)]
    }
}

/// How far each battlefield row's cards are shrunk from their fitted size, by
/// side, the viewer's first, each in the order of `ROWS`. A side with no region keeps every
/// row at full size. On the desktop layout fitted to a
/// window, a crowded row zooms the whole battlefield out, as the web interface's
/// `battlefieldZoom` (`ui/src/game/battlefield.ts`) does; on any other layout every row keeps
/// its full size.
///
/// It also keeps how far each row alone would need to shrink to fit its room, so that a step
/// that changes one row measures only that row again (`rezoom`). Two zooms are equal when their
/// rows are zoomed the same, whatever those fits.
#[derive(Clone, Copy, Debug)]
pub struct Zooms {
    rows: [[f32; 3]; MAX_SIDES],
    fits: [[f32; 3]; MAX_SIDES],
}

impl Default for Zooms {
    fn default() -> Self {
        Self {
            rows: [[1.0; 3]; MAX_SIDES],
            fits: [[1.0; 3]; MAX_SIDES],
        }
    }
}

impl PartialEq for Zooms {
    fn eq(&self, other: &Self) -> bool {
        self.rows == other.rows
    }
}

impl Zooms {
    /// How far the row `row` of `side` is zoomed out.
    pub(crate) fn get(&self, side: Side, row: RowName) -> f32 {
        self.rows[side_index(side)][row_index(row)]
    }

    /// The zoom of every row, from how far each row alone would need to shrink to fit its room.
    /// The battlefield zooms out as far as its most crowded row, on either side, needs to fit
    /// its room, down to `limits.minimum`. A row with a limit of its own pulls that shared zoom
    /// no lower than the limit's `shared_minimum`, and shrinks further alone to fit its room,
    /// down to the limit's `minimum`. Past it the row's cards overlap and scroll. The desktop
    /// gives every row its own limit and a shared minimum of 1 (`RowZoom::independent`), so
    /// each row shrinks only as far as it needs to. The lands' rows' fits are capped at
    /// `limits.lands_most`, so that those rows are drawn that small even when they have room.
    fn of_fits(fits: [[f32; 3]; MAX_SIDES], limits: RowZoom) -> Self {
        let back = Some(limits.back);
        let lands = Some(limits.lands.unwrap_or(limits.back));
        let capped = fits
            .map(|[creatures, lands, others]| [creatures, lands.min(limits.lands_most), others]);
        let rows = solver::linked_scales(capped, limits.minimum, [limits.creatures, lands, back]);
        Self { rows, fits }
    }
}

impl Placement {
    /// A placement of nothing yet, whose rows are zoomed out by `zooms`. A script's steps keep
    /// the zooms the steps so far leave the table in the placement they lay groups out in, so
    /// that a step that changes no row's length need not find them again.
    pub fn zoomed(zooms: Zooms) -> Self {
        Self {
            zooms,
            ..Self::default()
        }
    }

    /// Forgets where `slot` rests.
    pub fn clear(&mut self, slot: ObjectId) {
        if let Some(rest) = self.rests.get_mut(usize::from(slot.0)) {
            *rest = None;
        }
    }
}

/// The zoom of every row of `zones` (`Zooms::of_fits`).
pub(crate) fn zooms(zones: &Zones, piles: &PileRules, rules: Rules) -> Zooms {
    rezoom(&Zooms::default(), zones, piles, rules, |_, _| true)
}

/// The zoom of every row of `zones`, measuring again only the rows `changed` names and taking
/// the others' fits from `known`, the zooms of the same rows before. Measuring every row on
/// each step of a crowded board cost more than laying out the rows that step changed.
pub(crate) fn rezoom(
    known: &Zooms,
    zones: &Zones,
    piles: &PileRules,
    rules: Rules,
    changed: impl Fn(Side, RowName) -> bool,
) -> Zooms {
    let (layout, _, _, fits, ids, _) = rules;
    let Some(limits) = layout.row_zoom else {
        return Zooms::default();
    };
    let fit = |side: Side, row: RowName| {
        if !changed(side, row) {
            return known.fits[side_index(side)][row_index(row)];
        }
        let group = Group::Row { side, row };
        let cards = members(zones, group);
        let (cards, under, names) = prepared(&cards, row, ids);
        let (_, _, container) = row_rules((layout, fits.get(side, row)), (side, row), (1.0, 1.0));
        let beneath = Beneath::new(under, &cards);
        let groups = grouped((&cards, &beneath), (names, ids, piles.for_group(group)));
        container.fit(groups.solver_groups(&beneath, layout, side, &[]))
    };
    let mut fits = [[1.0; 3]; MAX_SIDES];
    for side in layout.regions.sides() {
        fits[side.index()] = ROWS.map(|row| fit(side, row));
    }
    Zooms::of_fits(fits, limits)
}

/// The cards of a row as the row solver takes them: the row's permanents, lands in the order they
/// stand (`lands_in_order`) with each linked to the one before it with its name, and apart from
/// them the cards that lie under one of them. A row with no cards under its permanents, as
/// nearly every row is, keeps `cards` uncopied.
pub fn prepared<'a, 'b>(
    cards: &'b [&'a ObjectView],
    row: RowName,
    ids: Option<&NameIds<'_>>,
) -> (
    Cow<'b, [&'a ObjectView]>,
    Vec<&'a ObjectView>,
    Option<SameName>,
) {
    let in_row = |slot: ObjectId| cards.iter().copied().find(|object| object.slot == slot);
    let lies_under = |object: &&ObjectView| host_slot(object, in_row).is_some();
    let (permanents, under) = if cards.iter().any(lies_under) {
        let (under, permanents): (Vec<_>, Vec<_>) = cards.iter().copied().partition(lies_under);
        (Cow::Owned(permanents), under)
    } else {
        (Cow::Borrowed(cards), Vec::new())
    };
    if row == RowName::Lands {
        let (sorted, names) = lands_in_order(&permanents, ids);
        return (Cow::Owned(sorted), under, Some(names));
    }
    (permanents, under, None)
}

/// The cards of `side`'s battlefield row `row` in `view`, in the order the row stands them
/// (`prepared`), and after them the cards that lie under one of them: the cards a collapsed
/// row's pile holds, as the viewer lists them.
#[must_use]
pub fn row_slots(view: &PlayerView, side: Side, row: RowName) -> Vec<ObjectId> {
    let zones = Zones::of_view(view, &[]);
    let cards = members(&zones, Group::Row { side, row });
    let (cards, under, _) = prepared(&cards, row, None);
    (cards.iter().chain(&under))
        .map(|object| object.slot)
        .collect()
}

/// The projected row, its scale, and the container measured in units of an unscaled card.
/// The cards are scaled about the row's left end. A pile's cards step apart by the layout's
/// `pile_step` times `spread`.
fn row_rules(
    (layout, fit): (&Layout, RowFit),
    (side, row): (Side, RowName),
    (zoom, spread): (f32, f32),
) -> (Option<FittedRow>, f32, Row) {
    let RowFit {
        row: container,
        limit,
        ..
    } = fit;
    let fitted = (layout.region(side).fitted).map(|fitted| fitted.rows[row_index(row)]);
    let (scale, gap, tapped_gap) = fitted.map_or((zoom, layout.gap, layout.gap), |fitted| {
        (fitted.scale * zoom, fitted.gap, fitted.tapped_gap)
    });
    let container = container
        .with_spacing((gap, tapped_gap), layout.pile_step * spread, limit)
        .at_scale(scale);
    (fitted, scale, container)
}

/// The fit chosen for a battlefield container during an inspection solve.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowDecision {
    pub items: usize,
    pub groups: usize,
    pub zoom: f32,
    pub least_zoom: Option<f32>,
    pub fit: solver::Decision,
    pub region: &'static str,
}

impl RowDecision {
    /// The decision for `side`'s row `row`, laid out as `inputs` at `zoom`, `fitted` to a
    /// region or not, where the solver chose `fit`.
    fn of(
        inputs: &[solver::Group],
        zoom: f32,
        (layout, fitted, side, row): (&Layout, bool, Side, RowName),
        fit: solver::Decision,
    ) -> Self {
        Self {
            items: (inputs.iter())
                .map(|group| group.copies + group.tucks.len())
                .sum(),
            groups: inputs.len(),
            zoom,
            least_zoom: layout.row_zoom.map(|limits| limits.least(row)),
            fit,
            region: region_key(fitted, side, row),
        }
    }
}

/// One of one side's three battlefield rows, `cards` in the order they entered. They keep that
/// order, except that mana sources stand untapped first, so how much mana is open reads at a
/// glance, lands before artifacts, and each name together, in the order the names first appear.
pub(super) fn battlefield_row(
    placement: &mut Placement,
    cards: &[&ObjectView],
    (side, row): (Side, RowName),
    (layout, fit, camera): (&Layout, RowFit, &Camera),
    offset: usize,
    (ids, stack_slots): (Option<&NameIds<'_>>, Option<&[ObjectId]>),
) {
    let RowFit { area, y, .. } = fit;
    let (cards, under, names) = prepared(cards, row, ids);
    let beneath = Beneath::new(under, &cards);
    let groups = grouped((&cards, &beneath), (names, ids, stack_slots));
    let known = placement.zooms.get(side, row);
    let (zoom, fits) = laid_zoom(known, (layout, fit, side, row), (&groups, &beneath));
    let crowded = !fits && layout.row_zoom.is_some_and(|limits| limits.collapse);
    let (groups, beneath, top, spread) = collapse_crowded(crowded, groups, beneath);
    let (fitted, scale, container) = row_rules((layout, fit), (side, row), (zoom, spread));
    // Every card of a collapsed row's pile lies turned as its top card does, so that none
    // sticks out past the top card's edges and covers the margin a press on it reaches.
    let (collapse, turned) = (top.is_some(), top.map(|top| top.tapped));
    let banded = (fitted, layout.bands.is_some(), side, row);
    let line = shrunk_line(y, zoom, banded, camera.data.card);
    let height = fitted.map_or(0.0, |fitted| fitted.height(line, camera.data.card));
    let on_line = (camera, area, row, Vec3::new(0.0, line, height));
    // A collapsed row's pile faces no attacker: its blockers are read in the viewer.
    let facing: &[&ObjectView] = if collapse { &[] } else { &cards };
    let faces = faces(facing, placement, on_line, layout.blocker_spacing, |x| {
        fit.row.unscaled(x, scale)
    });
    let inputs: Vec<_> = groups
        .solver_groups(&beneath, layout, side, &faces)
        .collect();
    let place = |zone| Place::Card {
        zone,
        side,
        row: Some(row),
    };
    let posed = |placed: &solver::Placed| {
        let (object, mut pose) = groups.pose(&beneath, placed, (y, camera.data.card, turned));
        if let Some(fitted) = fitted {
            let at = pose.position;
            pose.position = Vec3::new(
                area.left + (at.x - area.left) * scale,
                line + (at.y - y) * scale,
                at.z * scale,
            );
            pose.scale *= scale;
            // Each card leans back toward the camera in the row's plane, as far as makes it as
            // tall on screen as the web's upright card. A tapped card keeps its centre on the
            // row's line, where the web lines a row's cards up by their tops: one raised up the
            // table would lie farther from the camera than the untapped card beside it, and the
            // hit test, which takes the nearer card for the one in front, would let that card
            // cover it.
            // An attacker stands out of its row toward the other side, where the web's does. It
            // keeps the height of its place in the row: the row's plane rises from the near edge
            // of an untapped card, so the opponent's attacker, moved toward the viewer, would
            // otherwise sink with its near edge and its wedge under the table.
            // A collapsed row's pile keeps every card at its top card's height, so that the
            // cards stepped up the table beneath it never lie nearer the camera than the top.
            let rise_at = if collapse { line } else { pose.position.y };
            pose.position.z += fitted.height(rise_at, camera.data.card);
            if matches!(object.combat, Some(Combat::Attacking { .. })) {
                pose.position.y += fitted.advance[usize::from(object.tapped)];
            }
            pose.rotation = Quat::from_rotation_x(fitted.tilt) * pose.rotation;
            // A drawn card is sheared until its box on screen is the web's skewed card's. A card
            // scrolled out of view rests undrawn at the row's end, under the cards that join
            // it, so it keeps its pose: sheared, its pose would change with every card that
            // joins and give it a track for nothing.
            if placed.visible {
                pose = layout.region_fit.row_pose(
                    &fitted,
                    zoom,
                    camera,
                    pose,
                    turned.unwrap_or(object.tapped),
                );
            }
        } else if scale < 1.0 {
            pose = shrunk_pose(pose, (area.left, y, line), scale);
        }
        (object, pose)
    };
    let project = |placed: &solver::Placed| {
        let (object, pose) = posed(placed);
        let pressable = placed.copies > 0
            && face_up(object)
            && object.name.as_deref() != Some("")
            && !layout.too_small_to_press(place(object.zone));
        (camera.card_corners(pose.transform()), pressable)
    };
    let capture = placement.decisions.is_some();
    // A row's cards overlap on purpose only once it has shrunk them as far as it may. A row
    // that overlaps them while it could still shrink them leaves them unmarked, so that the
    // row-overlap check reports it.
    // `Zooms::of_fits` clamps a row's zoom to its least, so a row at its least holds it exactly.
    let shrunk = zoom <= layout.row_zoom.map_or(1.0, |limits| limits.least(row));
    let restore = |placed: solver::Placed| {
        let (object, pose) = posed(&placed);
        let face = matches!(placed.member, solver::Member::Copy(0));
        let group = face.then(|| groups.group_copies(placed.group));
        placement.set(
            object.slot,
            Rest {
                pose,
                place: place(object.zone),
                visible: placed.visible,
                copies: rest_copies(collapse, group.unwrap_or(placed.copies as u64)),
                overlapped: placed.overlapped && (shrunk || !face),
            },
        );
    };
    let mut decision = solver::Decision::default();
    let window = solver::arrange_inspected(
        container,
        &inputs,
        offset,
        (camera, layout.strip),
        project,
        restore,
        capture.then_some(&mut decision),
    );
    if let Some(rows) = placement.decisions.as_mut() {
        let row_rules = (layout, fitted.is_some(), side, row);
        rows.battlefield[side_index(side)][row_index(row)] =
            RowDecision::of(&inputs, zoom, row_rules, decision);
    }
    let rows = &mut placement.rows;
    rows.collapsed[side_index(side)][row_index(row)] = top.map(|top| top.slot);
    rows.battlefield[side_index(side)][row_index(row)] = window_of(&window);
}

/// Which groups of a row the solver's `window` shows.
fn window_of(window: &solver::Window) -> RowWindow {
    let scroll = window.scroll;
    RowWindow::new(
        scroll.first,
        scroll.shown,
        scroll.last,
        (window.before, window.after),
    )
}

/// The `Rest::copies` of a card the solver placed as `copies` copies. A collapsed row's pile
/// wears no count: its cards are not alike, and `client/AGENTS.md` ("Sizes on a phone") rules
/// out a count of the cards a crowded row hides.
fn rest_copies(collapse: bool, copies: u64) -> u64 {
    if collapse { copies.min(1) } else { copies }
}

/// The line of centres of a row whose line at full size is `y`, zoomed out by `zoom`. A
/// zoomed-out row keeps one edge where it stands at full size, as the web's does: a creatures'
/// row its edge toward the lane between the two creatures' rows, where combat and the stack's
/// arrows run, and a back row its edge toward its player. The far edge of the table is up the
/// screen, so the viewer's creatures and the opponent's back rows keep their far edges, and
/// move their line of centres that much further away. On a `banded` layout (the phone's) a back
/// row shrinks about its own line instead, since its edge toward its player borders that
/// player's strip, whose piles would cover its cards, and a creatures' row keeps its edge toward
/// its player, since the stack's items stand over the lane and leave each creature only a strip
/// at that edge (`phone::stack_height`).
fn shrunk_line(
    y: f32,
    zoom: f32,
    (fitted, banded, side, row): (Option<FittedRow>, bool, Side, RowName),
    card: kit_base::data::Card,
) -> f32 {
    if banded && row != RowName::Creatures {
        return y;
    }
    let (full, tilt) = fitted.map_or((1.0, 0.0), |fitted| (fitted.scale, fitted.tilt));
    let shrink = card.height / 2.0 * full * (1.0 - zoom) * tilt.cos();
    let lane_edge = row == RowName::Creatures && !banded;
    if (side == Side::YOU) == lane_edge {
        y + shrink
    } else {
        y - shrink
    }
}

/// The zoom a row lays its cards out at: `zoom`, the one measured for a script's steps at full
/// size (`rezoom`), or a smaller one if the row's `groups` do not fit at it, down to the row's
/// least. A row that does not fit then shrinks further rather than overlapping or scrolling
/// cards it could still show whole: the cards tucked under a permanent keep a strip of the
/// touch target uncovered, which is wider, in the row's unscaled units, the smaller the row is
/// drawn, so the fit is measured again at each zoom tried. Also says whether the groups fit at
/// that zoom; a layout without row zooms keeps every row whole and says they do.
fn laid_zoom(
    zoom: f32,
    (layout, fit, side, row): (&Layout, RowFit, Side, RowName),
    (groups, beneath): (&Groups<'_, '_>, &Beneath<'_>),
) -> (f32, bool) {
    let Some(limits) = layout.row_zoom else {
        return (zoom, true);
    };
    let least = limits.least(row);
    let room = |zoom: f32| {
        let (_, _, measure) = row_rules((layout, fit), (side, row), (zoom, 1.0));
        measure.fit(groups.solver_groups(beneath, layout, side, &[]))
    };
    let mut zoom = zoom;
    for _ in 0..8 {
        let room = room(zoom);
        if room >= 1.0 || zoom <= least {
            return (zoom, room >= 1.0);
        }
        // The shortfall twice over: the measure grows as the zoom falls, so the zoom that just
        // fits lies below the one the measure names.
        zoom = (zoom * room * room).max(least);
    }
    (zoom, room(zoom) >= 1.0)
}

/// A row's groups as it lays them out: on a layout that collapses crowded rows, a row whose
/// cards do not fit at its least zoom (`collapse`) stands as one pile, which a press opens in
/// the viewer, so that no card is left too small or too covered to press. Also gives the
/// pile's top card, and how far apart the row's piles step their cards, as a share of the
/// layout's `pile_step`: a collapsed row shows no more stacked edge than a pile of three, so
/// that its pile stays clear of the rows beside it.
fn collapse_crowded<'a, 'b>(
    collapse: bool,
    groups: Groups<'a, 'b>,
    beneath: Beneath<'a>,
) -> (Groups<'a, 'b>, Beneath<'a>, Option<&'a ObjectView>, f32) {
    if !collapse {
        return (groups, beneath, None, 1.0);
    }
    let (groups, beneath) = collapsed(&groups, beneath);
    let pile = groups.piles().next().unwrap_or_default();
    let top = pile.first().copied();
    #[expect(clippy::cast_precision_loss, reason = "a row holds far fewer cards")]
    let spread = if pile.len() > 3 {
        2.0 / (pile.len() - 1) as f32
    } else {
        1.0
    };
    (groups, beneath, top, spread)
}

/// `pose`, laid out on a row's line at full size, in a row shrunk by `scale` to fit its room: its
/// cards and the spaces between them scaled about the row's left end, and about `line`, the
/// line the row shrinks toward from `y`, its line at full size.
fn shrunk_pose(mut pose: Pose, (left, y, line): (f32, f32, f32), scale: f32) -> Pose {
    let at = pose.position;
    pose.position = Vec3::new(
        left + (at.x - left) * scale,
        line + (at.y - y) * scale,
        at.z * scale,
    );
    pose.scale *= scale;
    pose
}

fn region_key(fitted: bool, side: Side, row: RowName) -> &'static str {
    match (fitted, side, row) {
        (false, _, RowName::Creatures) => "table.creatures",
        (false, _, RowName::Lands) => "table.lands",
        (false, _, RowName::Others) => "table.others",
        (true, _, RowName::Creatures) => "table.anchored.web.room",
        (true, Side::YOU, RowName::Lands | RowName::Others) => "table.anchored.web.you",
        (true, _, RowName::Lands | RowName::Others) => "table.anchored.web.opponent",
    }
}

/// Where each blocker of `cards` wants its middle to stand so that it faces its attacker
/// straight across the table, as the web interface's `row` (`ui/src/game/battlefield.ts`)
/// stands it, in the row's millimetres before it is scaled (`local` turns a table x into
/// them): under its attacker's middle on the screen, and an attacker's blockers side by side
/// about that, `spacing` card widths apart, in the creatures' row only. `line` is a point
/// on the row's line at the height its cards rest at. A blocker
/// whose attacker has no resting place yet faces nothing; `place_zones` lays such a row out
/// again once every row has been placed.
fn faces(
    cards: &[&ObjectView],
    placement: &Placement,
    (camera, area, row, line): (&Camera, RowArea, RowName, Vec3),
    spacing: f32,
    local: impl Fn(f32) -> f32,
) -> Vec<(ObjectId, f32)> {
    let attacker = |object: &ObjectView| match object.combat {
        Some(Combat::Blocking { attacker }) => attacker,
        _ => None,
    };
    if row != RowName::Creatures || !cards.iter().any(|card| attacker(card).is_some()) {
        return Vec::new();
    }
    // The row's line is level with the camera's sideways axis, so a point's x on the screen
    // moves with its x on the table in proportion along it.
    let at = |x: f32| camera.to_screen(Vec3::new(x, line.y, line.z)).x;
    let (left, right) = (at(area.left), at(area.right));
    let across = right - left;
    let mut faces = Vec::new();
    for card in cards {
        let Some(blocked) = attacker(card) else {
            continue;
        };
        let Some(rest) = placement.get(blocked) else {
            continue;
        };
        if across.abs() < f32::EPSILON || faces.iter().any(|(slot, _)| *slot == card.slot) {
            continue;
        }
        let screen = camera.to_screen(rest.pose.position).x;
        let x = local(area.left + (screen - left) / across * (area.right - area.left));
        let together: Vec<ObjectId> = cards
            .iter()
            .filter(|other| attacker(other) == Some(blocked))
            .map(|other| other.slot)
            .collect();
        let middle = (together.len() - 1) as f32 / 2.0;
        for (index, slot) in together.into_iter().enumerate() {
            faces.push((
                slot,
                x + (index as f32 - middle) * camera.data.card.width * spacing,
            ));
        }
    }
    faces
}

/// The battlefield rows of `zones` that hold a creature blocking an attacker. Each is laid out
/// again once every other row has its resting places, so that its blockers face where their
/// attackers rest (`faces`) whichever side's rows were laid out first.
pub fn blocking_rows<'z>(zones: &'z Zones<'_>) -> impl Iterator<Item = Group> + 'z {
    (0..MAX_SIDES)
        .map(|index| Side::new(u8::try_from(index).expect("at most `MAX_SIDES` sides")))
        .map(|side| Group::Row {
            side,
            row: RowName::Creatures,
        })
        .filter(|&group| blockers(zones).any(|(blocker, _)| zones.group_of(blocker) == Some(group)))
}

/// Lays out again each row of `zones` that holds a blocker (`blocking_rows`), once every row
/// has been placed, and returns how many objects it laid out.
pub(super) fn lay_blockers_again(
    (zones, piles, rules): (&Zones<'_>, &PileRules, Rules<'_>),
    placement: &mut Placement,
) -> usize {
    let mut laid = 0;
    for group in blocking_rows(zones) {
        let objects = members(zones, group);
        laid += objects.len();
        lay(
            group,
            &objects,
            (zones, piles, rules, None, None),
            placement,
        );
    }
    laid
}

/// The attackers that creatures of `zones` block.
pub fn blocked<'z>(zones: &'z Zones<'_>) -> impl Iterator<Item = ObjectId> + 'z {
    blockers(zones).map(|(_, attacker)| attacker)
}

/// Each permanent of `zones` that blocks an attacker, with that attacker. It reads the
/// battlefield's list of slots, so that it takes no list of its own to say there is none.
fn blockers<'z>(zones: &'z Zones<'_>) -> impl Iterator<Item = (&'z ObjectView, ObjectId)> + 'z {
    zones.battlefield.iter().filter_map(|&slot| {
        let object = zones.get(slot)?;
        match object.combat {
            Some(Combat::Blocking {
                attacker: Some(attacker),
            }) => Some((object, attacker)),
            _ => None,
        }
    })
}

/// A lands row's cards in the order they stand: untapped first, then lands before the mana
/// artifacts, as the web interface's `sideGroups` has it, and each name together, in the order
/// the names first appear in `cards`. Otherwise the order of `cards` is kept. Also links each
/// card, in that order, to the one before it with its name.
fn lands_in_order<'a>(
    cards: &[&'a ObjectView],
    ids: Option<&NameIds<'_>>,
) -> (Vec<&'a ObjectView>, SameName) {
    let names = SameName::of(cards, ids);
    let land = |object: &ObjectView| object.types.contains(&CardType::Land);
    let groups = [(false, true), (false, false), (true, true), (true, false)];
    if !names.repeats() {
        let mut order = Vec::with_capacity(cards.len());
        for (tapped, lands) in groups {
            order.extend(
                (cards.iter().copied()).filter(|card| card.tapped == tapped && land(card) == lands),
            );
        }
        return (order, names);
    }
    // The index of the first card with each card's name, and the next card after each with the
    // same name.
    let mut first = Vec::with_capacity(cards.len());
    let mut after: Vec<Option<usize>> = vec![None; cards.len()];
    for index in 0..cards.len() {
        first.push(names.first(index, &first));
        if let Some(previous) = names.before(index) {
            after[previous] = Some(index);
        }
    }
    // Each name's cards, untapped and then tapped, lands first, from its first card. `latest`
    // holds where the card last put in order with each name went, by the index of that name's
    // first card.
    let mut order = Vec::with_capacity(cards.len());
    let mut previous = Vec::with_capacity(cards.len());
    let mut latest: Vec<Option<usize>> = vec![None; cards.len()];
    for (tapped, lands) in groups {
        for (index, &first) in first.iter().enumerate() {
            if first != index {
                continue;
            }
            let mut next = Some(index);
            while let Some(card) = next {
                if cards[card].tapped == tapped && land(cards[card]) == lands {
                    previous.push(latest[index]);
                    latest[index] = Some(order.len());
                    order.push(cards[card]);
                }
                next = after[card];
            }
        }
    }
    (order, SameName::from_previous(previous))
}

/// The battlefield row for a permanent. A pin takes precedence over card types and mana
/// abilities, as in the web interface's `battlefieldRow`. Artifacts with mana abilities
/// go in the lands row.
#[must_use]
pub fn row_of(object: &ObjectView) -> RowName {
    let is = |kind| object.types.contains(&kind);
    object.pinned.unwrap_or(if is(CardType::Creature) {
        RowName::Creatures
    } else if is(CardType::Land) || (is(CardType::Artifact) && object.mana_ability) {
        RowName::Lands
    } else {
        RowName::Others
    })
}

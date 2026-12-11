//! The phone layout of the table (docs/vellum-3d.md, "Space and camera" and "Sizes"): a window
//! whose shorter side is under 500 points shows the table as the web interface's phone layout
//! does (`phoneLayout` in `ui/src/mobile/layout.ts`), as one column of bands from the
//! opponent's strip at the top to the viewer's hand at the bottom.
//!
//! - The strips and the hand keep the web's sizes in logical points: the opponent's strip, 48
//!   points under the top safe inset, the viewer's strip, 60 points, and the hand band, two
//!   thirds of a hand card and the bottom safe inset. What lies between them is the
//!   battlefield.
//! - The camera keeps the desktop's field of view and looks down more steeply, 10 degrees from
//!   straight down against the desktop's 27, so that the far rows are not foreshortened below
//!   the touch target: at 375 by 647 a tapped card in the opponent's back row is 54 points
//!   tall, where a 44-point square needs 52 with the hit test's grid. Its distance is fitted so
//!   that the required rectangle of the table lies inside the battlefield (`battlefield`), and
//!   its target is chosen so that at 393 by 759, with the test safe area, the rectangle fills
//!   it to within 4 points on every edge.
//! - Each side has three battlefield rows across the whole column: the creatures nearest the
//!   middle, the other permanents behind them, and the lands behind those, nearest their
//!   player. Lands are drawn at most 40 points wide (`banded::Rows::land_width`) and are read by
//!   pressing them, so their row is thin. Each row shrinks its cards as far as it needs to fit
//!   its room, as the desktop's do (`row_zoom`), and only past `banded::Rows::least_scale` do
//!   its cards overlap and scroll.
//! - The middle band, between the two creatures' rows, is 50 millimetres of table: 44 points at
//!   375 by 647, as tall as the web's middle while the stack is empty. The stack's items stand
//!   about its middle. In portrait the front card sits near the right edge. Its width
//!   and the space for the cards behind it are fitted against the visible battlefield.
//!   When the cards could not fit beside the battlefield, a shorter stack leaves each
//!   creature a strip wide enough to press (`stack_height`). The rows and camera stay
//!   in place when a spell is cast. A stack too long for the band scrolls horizontally
//!   (`kit_space::arrange::Cascade`).
//! - A hand too large for one row takes further rows above it, which stand in the viewer's
//!   strip. Where the profile asks for it (`banded::Hand::clear_piles`), each starts right of
//!   the viewer's piles and the Mana button (`back_left`) and holds the newest cards. Otherwise,
//!   as on the phone, the rows are centred and hold as nearly the same number of cards as they
//!   can.
//! - Hands, piles, the stack and the players' anchors are placed relative to the camera, at
//!   the web's places in points, converted for each window when the layout is made
//!   (`layout`), never on the frame path.

use game_art::art::orb;
use glam::{Vec2, Vec3};
use vellum_protocol::protocol::Side;

use super::row;
use crate::table::{
    Across, Camera, CameraData, CentredStack, HandData, Layout, PlayerAnchor, RegionFit, RowZoom,
    Seated, Second, StackPlacement, TraySpace, Window, two_players,
};
use kit_base::data::Card;
use kit_base::data::profiles::{
    Banded, BandedRows as Rows, Bands, ProfileData, Row, SlotName, TrayTuning,
};
use kit_base::geometry::Band;
use kit_scene::hit::CELL;
use kit_ui::input::Rect;

/// A card's width over its height, the web interface's `RATIO`.
fn ratio(card: Card) -> f32 {
    card.width / card.height
}

/// The table's bands, top to bottom, which the game screen lays its controls in, with the
/// creatures' bands split from the back rows' halfway between the creatures' row and the other
/// permanents' row (`back_y`). The
/// strips and the hand band are the web interface's. The battlefield's bands are where the
/// camera shows each row, split halfway between neighbouring rows, so they follow the table at
/// any window size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TableBands {
    /// The opponent's piles, life total and hand.
    pub opponent_strip: Band,
    /// The opponent's lands and other permanents.
    pub opponent_back: Band,
    pub opponent_creatures: Band,
    /// Between the creatures' rows: the stack, and the phase while the stack is empty.
    pub middle: Band,
    pub your_creatures: Band,
    /// The viewer's lands and other permanents.
    pub your_back: Band,
    /// The viewer's piles and life total.
    pub your_strip: Band,
    /// The viewer's hand, which runs under the bottom safe inset and off the window's bottom.
    pub hand: Band,
    /// The left and right edges of the column every band spans, inside the side gutters.
    pub left: f32,
    pub right: f32,
}

pub(super) fn strip_with(window: Window, side: Side, (sizes, card): (Bands, Card)) -> Band {
    // Every opponent's strip is the one at the window's top.
    if side == Side::YOU {
        let bottom = window.size.height - hand_height(window, sizes, card);
        Band::between(bottom - sizes.you_strip, bottom)
    } else {
        let top = window.safe_area.top;
        Band::between(top, top + sizes.opponent_strip)
    }
}

pub(super) fn column(window: Window, sizes: Bands) -> (f32, f32) {
    let inset = window.safe_area;
    (
        inset.left + sizes.side,
        window.size.width - inset.right - sizes.side,
    )
}

/// A hand card's width in the column.
fn hand_width(width: f32, sizes: Bands) -> f32 {
    (width * sizes.hand_share).min(sizes.hand_width)
}

/// The hand band's height includes the bottom safe inset.
fn hand_height(window: Window, sizes: Bands, card: Card) -> f32 {
    let (left, right) = column(window, sizes);
    (hand_width(right - left, sizes) / ratio(card) * sizes.hand_shown).round()
        + window.safe_area.bottom
}

pub(crate) fn battlefield_with(window: Window, sizes: Bands, card: Card) -> Rect {
    let (left, right) = column(window, sizes);
    let top = window.safe_area.top + sizes.opponent_strip;
    let bottom = window.size.height - hand_height(window, sizes, card) - sizes.you_strip;
    Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    }
}

pub(crate) fn bands_with(
    camera: &Camera,
    sizes: Bands,
    creatures_y: f32,
    back_y: f32,
) -> TableBands {
    let window = camera.window;
    let field = camera.area;
    let on_screen = |y: f32| camera.to_screen(Vec3::new(0.0, y, 0.0)).y;
    let (creatures, back) = (-creatures_y, -back_y);
    let half = camera.data.card.height / 2.0;
    // Between the back row and the creatures' row, halfway between the near edge of the one and
    // the far edge of the other.
    let between = f32::midpoint(back - half, creatures + half);
    let lines = [
        field.y,
        on_screen(between),
        on_screen(creatures - half),
        on_screen(half - creatures),
        on_screen(-between),
        field.y + field.height,
    ];
    let hand = hand_height(window, sizes, camera.data.card);
    let (left, right) = column(window, sizes);
    TableBands {
        opponent_strip: Band::between(window.safe_area.top, lines[0]),
        opponent_back: Band::between(lines[0], lines[1]),
        opponent_creatures: Band::between(lines[1], lines[2]),
        middle: Band::between(lines[2], lines[3]),
        your_creatures: Band::between(lines[3], lines[4]),
        your_back: Band::between(lines[4], lines[5]),
        your_strip: Band::between(lines[5], window.size.height - hand),
        hand: Band::between(window.size.height - hand, window.size.height),
        left,
        right,
    }
}

/// How tall a stack item stands on the phone, in logical points, with its middle at `middle`:
/// the profile's `width` (`banded::Stack::width`), unless that would leave a tapped creature in
/// either side's row less than a press can reach. Each creature must keep a strip the phone's
/// touch target tall and a cell of the hit test's grid more at each edge, between the item and
/// its far edge, so that the rows can stay where they are while a spell is on the stack. An item
/// is never narrower than that target and cell either.
fn stack_height(camera: &Camera, middle: f32, (width, row_y, target): (f32, f32, f32)) -> f32 {
    let uncovered = target + 2.0 * CELL;
    // A tapped card lies across its row, so its height on the table is a card's width.
    let half = camera.data.card.width / 2.0;
    let reach = [row_y, -row_y]
        .map(|row| {
            let far = [row - half, row + half]
                .map(|y| (camera.to_screen(Vec3::new(0.0, y, 0.0)).y - middle).abs())
                .into_iter()
                .fold(0.0, f32::max);
            far - uncovered
        })
        .into_iter()
        .fold(f32::INFINITY, f32::min);
    // An item is itself pressed, so it is never narrower than a card a press can reach, even
    // where it then covers part of a creature, as on the shortest phones.
    let least = uncovered / ratio(camera.data.card);
    (width / ratio(camera.data.card))
        .min(2.0 * reach)
        .max(least)
}

/// Where each pile lies and how large its cards are, by side, the viewer's first: in each
/// player's strip from its left, the library first, as the web's `pileSpot` puts them, the
/// opponent's clear of the top safe inset.
fn piles(camera: &Camera, bands: &TableBands, data: Banded) -> ([[Vec2; 3]; 2], [f32; 2]) {
    let window = camera.window;
    let inset = window.safe_area;
    let pile_y = [
        bands.your_strip.middle(),
        bands
            .opponent_strip
            .middle()
            .max(inset.top + data.piles.opponent.below_safe),
    ];
    let pile_x = [data.piles.you.x, data.piles.opponent.x];
    let pile_width = [data.piles.you.width, data.piles.opponent.width];
    let piles: [[Vec2; 3]; 2] = std::array::from_fn(|side| {
        let x = pile_x[side];
        [x.x, x.y, x.z].map(|x| window.size.ndc(inset.left + x, pile_y[side]))
    });
    let scale = std::array::from_fn(|side| {
        let base = camera.on_table(piles[side][0]).extend(0.0);
        pile_width[side] / (camera.data.card.width * camera.points_per_millimetre(base))
    });
    (piles, scale)
}

/// Where the shared library, graveyard and exile sit on a banded layout: one column at the left
/// edge, the library on the seam between the two players' creature rows, the graveyard above it
/// and the exile pile below it, `gap` points apart.
fn shared_piles(camera: &Camera, bands: &TableBands, data: Banded) -> ([Vec2; 3], f32) {
    let window = camera.window;
    let x = window.safe_area.left + data.shared_piles.left;
    let y = bands.middle.middle() + data.shared_piles.y_offset;
    let step = data.shared_piles.width / ratio(camera.data.card) + data.shared_piles.gap;
    let [library, graveyard, exile] = [y, y - step, y + step].map(|y| window.size.ndc(x, y));
    let base = camera.on_table(library).extend(0.0);
    let scale =
        data.shared_piles.width / (camera.data.card.width * camera.points_per_millimetre(base));
    ([library, graveyard, exile], scale)
}

/// The highest the top edge of the viewer's hand may reach on a phone, in logical points from the
/// window's top: low enough that each card of the viewer's back row, tapped, keeps a strip the
/// phone's touch target tall above it, and a cell of the hit test's grid more at each edge. A
/// hand of several rows that rose higher would cover the lands and other permanents, and then
/// the creatures, past what a press can reach; the cards that do not fit under this ceiling
/// scroll instead.
fn hand_ceiling(camera: &Camera, lands_y: f32, target: f32) -> f32 {
    // A tapped card lies across its row, so its far edge is half a card's width from the row's
    // middle, toward the opponent.
    let far = camera
        .to_screen(Vec3::new(0.0, lands_y + camera.data.card.width / 2.0, 0.0))
        .y;
    far + target + 2.0 * CELL
}

/// The viewer's hand: cards a quarter of the column wide, at most 100 points, 4 points apart
/// while they have room, their top edges 8 points under the hand band's top (`placeHand`), and
/// in rows no higher than `ceiling` points from the window's top (`hand_ceiling`). A hand too
/// large for one row stands its further rows in the viewer's strip, so where the profile asks
/// for it (`clear_piles`) those rows start `back_left` points from the window's left edge.
fn your_hand(
    window: Window,
    bands: &TableBands,
    (ceiling, back_left): (f32, Option<f32>),
    (data, sizes, card): (Banded, Bands, Card),
) -> HandData {
    let width = bands.right - bands.left;
    let wide = hand_width(width, sizes);
    HandData {
        depth: data.hand.depth,
        step_depth: data.hand.step_depth,
        height: wide / ratio(card) / window.size.height,
        edge: window.size.ndc(0.0, bands.hand.top + sizes.hand_top).y,
        fan_radius: data.hand.fan_radius,
        spacing: (wide + data.hand.gap) / wide,
        room: (width - wide) / wide,
        bias_degrees: data.hand.bias_degrees,
        across: window
            .size
            .ndc(f32::midpoint(bands.left, bands.right), 0.0)
            .x,
        clear_right: None,
        slide_below: None,
        ceiling: window.size.ndc(0.0, ceiling).y,
        back_left: back_left.filter(|_| data.hand.clear_piles),
    }
}

/// The leftmost a card of the viewer's hand above its front row may reach, in logical points
/// from the window's left edge: a hand gap right of both the viewer's third pile and the manual
/// table's Mana button, whose right edge is also left of where unspent mana ends in a game. A
/// table with shared piles leaves this part of the strip empty, so the same line serves it.
fn back_left(window: Window, data: Banded, pool_right: Option<f32>) -> f32 {
    let piles = window.safe_area.left + data.piles.you.x.z + data.piles.you.width / 2.0;
    let pool = pool_right.map_or(f32::NEG_INFINITY, |right| window.size.width / 2.0 - right);
    piles.max(pool) + data.hand.gap
}

/// The opponent's hand: card backs along the top of their strip, at its right, short of the menu
/// (`backSpot`). The web's backs peek 10 points over the strip's top, into the top safe inset,
/// where a card the viewer may see, such as one revealed from that hand, would stand under the
/// notch and the status bar, so here they stand 2 points under the strip's top
/// (`opponent_hand.rise` is -2), which keeps the raised corners of the fan's tilted cards
/// inside the safe area too.
fn opponent_hand(window: Window, bands: &TableBands, data: Banded, card: Card) -> HandData {
    let theirs = data.opponent_hand.width;
    let fan = theirs * (data.opponent_hand.room + 1.0);
    let right = window.size.width - window.safe_area.right - data.opponent_hand.right;
    let foot = bands.opponent_strip.top - data.opponent_hand.rise + theirs / ratio(card);
    HandData {
        depth: data.opponent_hand.depth,
        step_depth: data.opponent_hand.step_depth,
        height: theirs / ratio(card) / window.size.height,
        edge: window.size.ndc(0.0, foot).y,
        fan_radius: data.opponent_hand.fan_radius,
        spacing: data.opponent_hand.step / theirs,
        room: data.opponent_hand.room,
        bias_degrees: 0.0,
        across: window.size.ndc(right - fan / 2.0, 0.0).x,
        clear_right: None,
        slide_below: None,
        ceiling: f32::INFINITY,
        back_left: None,
    }
}

/// The space the cards a prompt holds up lie in on a phone `window`, in logical points (a stage
/// as tall as the window), as the web's `phoneTray` gives it: across the column, over the
/// opponent's rows, and the second of two piles over the viewer's own, clear of the row of
/// buttons the prompt stands over the viewer's strip (`prompts::bar`), so that the middle band
/// and the phase in it stay clear. Single-row picks in portrait use the centre of the safe area
/// between the phase icon and the prompt controls. Cards are at most as wide as a card of the
/// hand. They keep `least_step` apart so each card beneath keeps a touch target uncovered.
pub(super) fn tray_in(
    (window, profile): (Window, &ProfileData),
    bands: &TableBands,
    data: Banded,
    sizes: Bands,
    (tuning, card, grid_target): (TrayTuning, Card, f32),
) -> TraySpace {
    let shape = data.tray;
    // The phase button under the menu (`phase.icon`) stands at the column's right end, over
    // the opponent's rows, so the cards held up there keep left of it.
    let phase_slot = profile.slots.get(&SlotName::PhaseIcon);
    let phase = phase_slot.map_or(0.0, |spec| {
        spec.max_width.unwrap_or(0.0) + spec.inset[1] + shape.gap
    });
    let top = bands.opponent_back.top + shape.inset;
    let foot = bands.middle.bottom() + shape.inset;
    // The prompt's buttons stand on the dock's line while it holds cards up (`prompts::bar`):
    // the strip's middle, or over the top of the hand where it reaches higher. A hand with more
    // cards than one row holds stands its back row in the strip, right of the viewer's piles and
    // Mana button, its top `HAND_TOP` over the strip's top edge.
    let (button, gap) = (data.button_height, data.dock_gap);
    let hand_top = bands.your_strip.top - sizes.hand_top;
    let dock = bands.your_strip.middle().min(hand_top - gap - button / 2.0);
    let (buttons, dock_room) = if shape.beside_dock {
        (bands.your_strip.top - shape.gap, data.dock_room)
    } else {
        (dock - button / 2.0 - gap, 0.0)
    };
    let pick = (window.size.width <= window.size.height).then(|| {
        let top = phase_slot.map_or(top, |spec| {
            let bottom =
                bands.opponent_strip.bottom() + spec.inset[0] + spec.max_height.unwrap_or(0.0);
            top.max(bottom + shape.gap)
        });
        let safe = window.safe_area;
        let middle = f32::midpoint(safe.top, window.size.height - safe.bottom);
        let half = (middle - top).min(buttons - middle);
        let card_height = shape.most / ratio(card);
        // Keep equal room above and below the safe area's centre. On a short display, use
        // the full space between controls if that gives a card more room.
        let band = if 2.0 * half >= card_height {
            Band::between(middle - half, middle + half)
        } else {
            Band::between(top, buttons)
        };
        Rect {
            x: bands.left,
            y: band.top,
            width: (bands.right - bands.left).max(0.0),
            height: band.height.max(0.0),
        }
    });
    TraySpace {
        stage_height: window.size.height,
        y: top,
        height: bands.middle.top - shape.inset - top,
        across: Across::Column {
            left: bands.left + data.phase_room,
            width: bands.right - phase.max(dock_room) - bands.left - data.phase_room,
        },
        second: Some(Second {
            y: foot,
            height: buttons - foot,
        }),
        pick,
        most: shape.most,
        least: shape.least,
        gap: shape.gap,
        least_step: shape.least_step,
        grid_target,
        heading: shape.heading,
        tuning,
        card,
    }
}

/// How the battlefield's rows shrink on a phone (`banded::Rows`): each on its own as far as it
/// needs to fit its room, as on the desktop, the creatures and other permanents to cards no
/// narrower than `least_width` points, measured on the opponent's other permanents' row at
/// `far_y`, and the lands' rows to cards at most `width` points wide even on an empty board,
/// measured on the viewer's lands' row at `lands_y`, the nearer of the two to the camera.
fn row_zoom(camera: &Camera, (lands_y, far_y): (f32, f32), (rows, width): (Rows, f32)) -> RowZoom {
    let full = |y: f32| {
        let width = camera.data.card.width * camera.points_per_millimetre(Vec3::new(0.0, y, 0.0));
        width.max(f32::EPSILON)
    };
    // The opponent's other permanents lie farthest from the camera, where a card is smallest.
    let least = (rows.least_width / full(far_y)).min(1.0);
    // A land's height on screen is its width over the card's ratio.
    let land_least = rows.outer_least_height.map_or(rows.outer_least, |height| {
        (height * ratio(camera.data.card) / full(lands_y)).clamp(rows.outer_least, 1.0)
    });
    RowZoom::independent(least)
        .with_lands(land_least, width / full(lands_y))
        .collapsing(rows.collapse)
}

/// Where the lands' rows lie on a phone: the viewer's row, which the opponent's mirrors, and the
/// widest a land is drawn there, in logical points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LandRows {
    pub row: Row,
    pub width: f32,
}

/// Fits the phone's camera inside the battlefield `area` of `window`. The profile's required
/// rectangle holds the creatures and the other permanents, and the lands' rows lie beyond it, in
/// `banded::Rows::land_room` millimetres of table on each side. Where that room would leave a
/// card of the farthest row narrower than `least_width` points, as on the shortest phones, the
/// camera leaves the lands only as much room as keeps those cards that wide, down to none, and
/// the lands are drawn as small as that room holds (`LandRows`). A profile whose rows do not
/// shrink (`banded::Rows`), or whose lands take no room of their own (`land_room` 0, the
/// landscape layout, whose lands share the back row with the other permanents), places its
/// lands where its `lands` row says.
pub(crate) fn fit_camera(
    profile: &ProfileData,
    window: Window,
    area: Rect,
) -> (Camera, Option<LandRows>) {
    let table = &profile.table;
    let Some(rows) = table.banded.and_then(|banded| banded.rows) else {
        return (Camera::fit_inside(table.camera, window, area), None);
    };
    // Lands beside the other permanents take no room of their own beyond the required rectangle.
    if rows.outer_room == 0.0 {
        let camera = centred(table.camera, window, area);
        let width = rows.outer_width;
        return (
            camera,
            Some(LandRows {
                row: table.lands,
                width,
            }),
        );
    }
    // The opponent's other permanents lie farthest from the camera, where a card is smallest.
    let far = Vec3::new(0.0, table.others.y.abs(), 0.0);
    let fit = |room: f32| {
        let mut data = table.camera;
        let [low, high] = data.required;
        data.required = [low - Vec2::Y * room, high + Vec2::Y * room];
        let camera = Camera::fit_inside(data, window, area);
        let wide = camera.data.card.width * camera.points_per_millimetre(far);
        (camera, wide)
    };
    let (mut camera, wide) = fit(rows.outer_room);
    let mut room = rows.outer_room;
    if wide < rows.least_width {
        let (mut low, mut high) = (0.0, rows.outer_room);
        for _ in 0..12 {
            let middle = f32::midpoint(low, high);
            if fit(middle).1 >= rows.least_width {
                low = middle;
            } else {
                high = middle;
            }
        }
        room = low;
        camera = fit(room).0;
    }
    let edge = table.camera.required[1].y;
    let y = edge + room / 2.0;
    let card = camera.data.card;
    let tall =
        (room - 2.0 * table.gap).max(0.0) * camera.points_per_millimetre(Vec3::new(0.0, -y, 0.0));
    let width = rows.outer_width.min(tall * card.width / card.height);
    // The viewer's lands lie on the negative side of the table's middle line.
    let row = Row {
        y: -y,
        ..table.lands
    };
    (camera, Some(LandRows { row, width }))
}

/// The camera fitted inside `area` with its required rectangle centred there, top to bottom.
/// `Camera::fit_inside` keeps the target at the window's middle, and the battlefield of a
/// landscape window lies above it, since the hand's band at the bottom is taller than the
/// opponent's strip at the top; the rectangle then fits only twice the room below the middle.
/// No one target suits both a phone and an iPad, so the target moves up the table by as far as
/// the fitted rectangle's middle lies off the area's, and the camera is fitted again, until the
/// two agree to within a point.
fn centred(mut data: CameraData, window: Window, area: Rect) -> Camera {
    let mut camera = Camera::fit_inside(data, window, area);
    for _ in 0..6 {
        let corners = camera.required_corners();
        let (top, bottom) = corners.iter().fold(
            (f32::INFINITY, f32::NEG_INFINITY),
            |(top, bottom), corner| (top.min(corner.y), bottom.max(corner.y)),
        );
        let off = f32::midpoint(top, bottom) - (area.y + area.height / 2.0);
        if off.abs() < 1.0 {
            break;
        }
        let scale = camera.points_per_millimetre(data.target);
        // The viewer's side of the table, lower on the screen, has the lower y, so moving the
        // target that way raises the rectangle.
        data.target.y -= off / scale;
        camera = Camera::fit_inside(data, window, area);
    }
    camera
}

/// The life total at `y` points from the window's top and its mana pool's offset.
fn life_anchor(window: Window, y: f32, pool_offset: Vec2) -> PlayerAnchor {
    let x = window.size.width / 2.0;
    PlayerAnchor {
        life: window.size.ndc(x, y),
        pool: window.size.ndc(x + pool_offset.x, y + pool_offset.y),
    }
}

/// The stack's items between the creatures' rows: centred in the profile's column at the right
/// of the battlefield, clear of the room it keeps for the phase icon, or across the middle band.
fn centred_stack(
    camera: &Camera,
    bands: &TableBands,
    (data, creatures_y, target): (Banded, f32, f32),
) -> CentredStack {
    let middle = bands.middle.middle();
    let right = bands.right - data.stack.side_right;
    let left = if data.stack.side_width > 0.0 {
        (right - data.stack.side_width).max(bands.left)
    } else {
        bands.left
    };
    CentredStack {
        middle,
        height: stack_height(camera, middle, (data.stack.width, creatures_y, target)),
        preferred_width: (camera.window.size.width <= camera.window.size.height)
            .then_some(data.stack.width),
        step: data.stack.step,
        left,
        right,
        count_room: data.stack.count_room,
        depth: data.stack.depth,
        step_depth: data.stack.step_depth,
        ends: data.stack.ends,
        shared_ends: data.stack.shared_ends,
        reserved: data.stack.reserved,
    }
}

/// Fits the table inside the bands, with its stack between the creatures' rows.
pub(super) fn layout(profile: &ProfileData, window: Window, data: Banded) -> Layout {
    let table = &profile.table;
    let sizes = table.bands.expect("validated banded table");
    let area = battlefield_with(window, sizes, table.camera.card);
    let (camera, land_rows) = fit_camera(profile, window, area);
    let lands = land_rows.map_or(table.lands, |lands| lands.row);
    let bands = bands_with(&camera, sizes, table.creatures.y, table.others.y);
    let (piles, pile_scale) = piles(&camera, &bands, data);
    let (shared_piles, shared_pile_scale) = shared_piles(&camera, &bands, data);
    let target = profile.checks.target_points;
    let stack = centred_stack(&camera, &bands, (data, table.creatures.y, target));
    let hand_top = hand_ceiling(&camera, lands.y, target);
    // The viewer's orb stands by the back rows, where they can reserve room for it. Its
    // lower edge stays above the highest a resting hand can reach at this window size.
    let back = camera.to_screen(Vec3::new(0.0, table.others.y, 0.0)).y;
    let orb_half_height = orb::ART[3] * profile.play.life.orb_scale / 2.0;
    let your_life = back.min(hand_top - orb_half_height - data.dock_gap);
    let anchor = |y: f32| life_anchor(window, y, data.pool_offset);
    let opponent_life = bands
        .opponent_strip
        .middle()
        .max(window.safe_area.top + data.opponent_life_below_safe);
    let pool_right = profile.manual.as_ref().map(|manual| manual.pool_right);
    let back_left = Some(back_left(window, data, pool_right));
    let hands = [
        your_hand(
            window,
            &bands,
            (hand_top, back_left),
            (data, sizes, table.camera.card),
        ),
        opponent_hand(window, &bands, data, table.camera.card),
    ];
    let lives = [your_life, opponent_life];
    let seated = std::array::from_fn(|side| Seated {
        piles: piles[side],
        pile_scale: pile_scale[side],
        anchor: anchor(lives[side]),
        hand: hands[side],
    });
    Layout {
        shape: crate::table::TableShape::PerPlayerPiles,
        camera: camera.data,
        camera_area: Some(area),
        strip: table.strip,
        creatures: row(table.creatures, true),
        lands: row(lands, false),
        others: row(table.others, false),
        gap: table.gap,
        blocker_spacing: table.blocker_spacing,
        life_clearance: data.dock_gap,
        cloth: table.cloth,
        pile: table.pile,
        pile_step: table.pile_step,
        // A phone row has little room, so alike creatures pile from the second copy, as Arena
        // piles them.
        creatures_piled_from: 2,
        beneath_step: table.beneath_step,
        attachment_peek: table.attachment_peek,
        regions: two_players(camera.data.required, seated),
        shared_piles,
        shared_pile_scale,
        tray: tray_in(
            (window, profile),
            &bands,
            data,
            sizes,
            (table.tray_tuning, table.camera.card, target),
        ),
        stack: StackPlacement::Centred(stack),
        revealed: Some((
            piles[1][2],
            data.piles.opponent.width / table.camera.card.width * table.camera.card.height
                / window.size.height,
        )),
        style: profile.table_style,
        play: profile.play,
        target,
        bands: Some(bands),
        region_fit: RegionFit::default(),
        row_zoom: data.rows.map(|rows| {
            let width = land_rows.map_or(rows.outer_width, |lands| lands.width);
            row_zoom(&camera, (lands.y, -table.others.y), (rows, width))
        }),
        fitted_piles: None,
        tabletop_shade: None,
        pager: None,
        dock_room: data.dock_room,
        phase_room: data.phase_room,
        pile_room: if data.rows_clear_piles {
            // From the battlefield's left edge to a gap right of the third pile.
            data.piles.you.x.z + data.piles.you.width / 2.0 + data.hand.gap - sizes.side
        } else {
            0.0
        },
    }
}

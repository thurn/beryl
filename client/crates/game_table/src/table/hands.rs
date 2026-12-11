//! The cards in each player's hand and the region the camera gives their fan.

use glam::{Quat, Vec2};
use kit_base::data::presentation::Jolt;
use kit_base::pose::Pose;
use kit_frame::frame::picking::Area;
use kit_space::arrange::{
    CentredFan, Container, Fan, Item, Limits, Policy, Region, Solved, arrange,
};
use vellum_protocol::protocol::{ObjectView, Side, ZoneName};

use super::place::{Placement, Rest, turn};
use super::{Camera, HandData, Layout, Place, RowWindow, TableShape};

pub(super) fn hand(
    placement: &mut Placement,
    objects: &[&ObjectView],
    (side, scroll): (Side, usize),
    layout: &Layout,
    camera: &Camera,
    cache: Option<&mut HandFits>,
) {
    let count = objects.len();
    let place = Place::Card {
        zone: ZoneName::Hand,
        side,
        row: None,
    };
    let yours = side == Side::YOU;
    // A hand in a turned region hangs from the window's top edge, as the two-player table's
    // opponent's does, and one in an upright region stands at the bottom edge.
    let turned = layout.region(side).turned();
    let mut data = layout.region(side).hand;
    let scroll = if yours { scroll } else { 0 };
    if layout.shape == TableShape::SharedPiles {
        data.back_left = None;
    }
    let strip = layout.strip;
    let arrange = || {
        let mut centred = data;
        centred.back_left = None;
        let solved = fan_rests(count, (yours, turned), centred, strip, camera, scroll);
        if data.back_left.is_some() && covers_pile(&solved, layout, camera) {
            return fan_rests(count, (yours, turned), data, strip, camera, scroll);
        }
        solved
    };
    let fresh;
    let solved = if let Some(cache) = cache.filter(|_| count <= HandFits::MAX_CACHED && scroll == 0)
    {
        if cache.0.len() <= side.index() {
            cache.0.resize_with(side.index() + 1, Vec::new);
        }
        let fans = &mut cache.0[side.index()];
        if fans.len() <= count {
            fans.resize_with(count + 1, || None);
        }
        fans[count].get_or_insert_with(arrange)
    } else {
        fresh = arrange();
        &fresh
    };

    if let Some(decisions) = placement.decisions.as_mut() {
        decisions.hand[side.index()] = Some(super::place::ContainerDecision {
            items: count,
            overflow: solved.overflow,
            press_points: if yours { strip } else { 0.0 },
        });
    }
    if yours {
        let (before, after) = (solved.before, solved.after);
        placement.rows.hand = RowWindow::new(
            before,
            count - before - after,
            before + after,
            (before, after),
        );
    }
    let place_card =
        |placement: &mut Placement, object: &ObjectView, laid: &kit_space::arrange::Placed| {
            placement.set(
                object.slot,
                Rest {
                    pose: Pose {
                        turn: turn(object),
                        ..laid.pose
                    },
                    place,
                    visible: laid.in_view,
                    copies: 1,
                    overlapped: false,
                },
            );
        };
    if yours {
        for (object, laid) in objects.iter().zip(&solved.items) {
            place_card(placement, object, laid);
        }
    } else {
        // Mirror the opponent's hand across the table so newly drawn cards enter the leftmost
        // slot, matching MTG Arena's across-the-table perspective.
        for (object, laid) in objects.iter().zip(solved.items.iter().rev()) {
            place_card(placement, object, laid);
        }
    }
}

/// The phone's piles need a press point even when the back row rises into their strip.
fn covers_pile(fan: &Solved, layout: &Layout, camera: &Camera) -> bool {
    let piles = [ZoneName::Library, ZoneName::Graveyard, ZoneName::Exile];
    let mut centres = piles
        .into_iter()
        .zip(layout.region(Side::YOU).piles)
        .filter(|(zone, _)| layout.pile_visible(*zone))
        .map(|(_, anchor)| camera.to_screen(camera.on_table(anchor).extend(0.0)));
    centres.any(|centre| {
        fan.items.iter().filter(|card| card.in_view).any(|card| {
            let corners = camera.card_corners(card.pose.transform());
            Area::Quad(corners, None).contains(centre)
        })
    })
}

/// Fan layouts by side and card count in a single script, whose camera and hand regions stay
/// fixed.
#[derive(Default)]
pub struct HandFits(Vec<Vec<Option<Solved>>>);

impl HandFits {
    const MAX_CACHED: usize = 32;
}

fn fan_rests(
    count: usize,
    (yours, turned): (bool, bool),
    data: HandData,
    strip: f32,
    camera: &Camera,
    scroll: usize,
) -> Solved {
    let data = fit_between_edges(data, count, camera);
    let anchor = camera.screen_pose(
        Vec2::new(data.across, data.edge),
        data.depth,
        Quat::IDENTITY,
        0.5,
    );
    let units = anchor.scale * camera.data.card.height;
    let window = camera.window.size;
    // Keep the fan's region inside the window's horizontal safe area when `fit_between_edges`
    // shifts the anchor away from the window's centre.
    let width = if data.clear_right.is_some() {
        let centre = window.width * f32::midpoint(data.across, 1.0);
        let left = camera.window.safe_area.left;
        let right = window.width - camera.window.safe_area.right;
        let max_half = (centre - left).min(right - centre).max(0.0);
        2.0 * (2.0 * max_half) / window.height
    } else {
        2.0 * window.width / window.height
    };
    let region = Region {
        centre: anchor.position,
        rotation: anchor.rotation,
        size: units * Vec2::new(width, data.ceiling.min(1.0) - data.edge),
    };
    let container = Container {
        region,
        policy: Policy::Fan(Fan::Centred(CentredFan {
            height: data.height,
            radius: data.fan_radius,
            step: data.spacing,
            span: data.room,
            bias: data.bias_degrees.to_radians(),
            inverted: turned,
            depth_step: data.step_depth,
            slide_below: data.slide_below,
            // The anchor stands at `data.across`, and the fan's units are halves of the
            // window's height.
            back_left: data.back_left.map(|left| {
                (left - f32::midpoint(data.across, 1.0) * window.width) * 2.0 / window.height
            }),
        })),
        limits: Limits {
            press_points: if yours { strip } else { 0.0 },
            overlap: true,
            scroll: yours,
            ..Limits::default()
        },
    };
    // While the opening deals the hand below the screen, its rests still guide the deal.
    let pressable = yours && data.edge >= -1.0;
    let items: Vec<_> = (0..count)
        .map(|index| Item {
            key: index as u64,
            size: Vec2::new(camera.data.card.width, camera.data.card.height),
            pressable,
            group: None,
            under: None,
        })
        .collect();
    arrange(&container, &items, camera, scroll)
}

fn fit_between_edges(mut hand: HandData, count: usize, camera: &Camera) -> HandData {
    let Some(right) = hand.clear_right else {
        return hand;
    };
    let window = camera.window;
    let left = window.safe_area.left;
    let card = camera.data.card;
    let height = window.size.height * hand.height;
    let width = height * card.width / card.height;
    if width <= 0.0 {
        return hand;
    }
    // The fan turns outer cards inward around their top edges. Only the fan's bias can
    // turn a lower corner farther out, by at most the height times the sine of that bias.
    let overhang = width * 0.5 + height * hand.bias_degrees.to_radians().sin().abs();
    let available = (right - left - 2.0 * overhang) / width;
    hand.room = hand.room.min(available.max(0.0));
    if available >= 0.0 {
        // Move the fan left only as far as this hand needs. Squeeze its spacing only
        // once the span would use all the space between the safe edge and the buttons.
        #[allow(clippy::cast_precision_loss)] // Card counts fit in the precision of f32.
        let span = hand.room.min(hand.spacing * count.saturating_sub(1) as f32);
        let half = 0.5 * width * span + overhang;
        let preferred = window.size.width * f32::midpoint(hand.across, 1.0);
        let centre = preferred.min(right - half).max(left + half);
        hand.across = window.size.ndc(centre, 0.0).x;
    }
    hand
}

/// Jolts `look`, the card in `slot` at `place`, by `jostle` when it rests in a hand, as MTG
/// Arena's hand holders (`BaseHandCardHolder`) jolt theirs when a creature's blow lands: each
/// card moves away from the middle of its hand by a random amount, drops toward the window's
/// edge, more toward the middle of the fan, and tilts away from the middle, by the sizes in
/// `jolt` (matched to Arena recording 2VW6ZzmS8U4 at about 33:48.8). A card on its way
/// somewhere, or held by the pointer, is not jolted, and the viewer's card drops no further
/// than leaves its press strip and press target inside the window's safe area. The middle of each fan is where
/// `fan_rests` anchors it in `layout` for `camera`. Allocates nothing.
pub(super) fn jostle(
    look: &mut kit_fx::effects::card::Look,
    (slot, place): (usize, Place),
    (jostle, jolt): (Option<kit_fx::effects::shake::Jostle>, &Jolt),
    (layout, camera): (&Layout, &Camera),
) {
    use kit_frame::frame::StateBits;
    let (
        Some(jostle),
        Place::Card {
            zone: ZoneName::Hand,
            side,
            ..
        },
    ) = (jostle, place)
    else {
        return;
    };
    if jostle.strength <= 0.0 || look.state & (StateBits::MOVING | StateBits::HELD) != 0 {
        return;
    }
    let data = layout.region(side).hand;
    let middle = camera
        .screen_pose(
            Vec2::new(data.across, data.edge),
            data.depth,
            Quat::IDENTITY,
            0.5,
        )
        .position;
    let pose = &mut look.pose;
    let card = camera.data.card;
    let (width, height) = (card.width * pose.scale, card.height * pose.scale);
    let [right, _, _] = camera.axes();
    let across = (pose.position - middle).dot(right);
    // A card at the very middle goes whichever way its own random number says.
    let outward = if across.abs() > width * jolt.middle {
        across.signum()
    } else if jostle.random(slot, 0) < 0.5 {
        -1.0
    } else {
        1.0
    };
    let centred = (1.0 - across.abs() / (width * jolt.reach)).max(0.0);
    let between = |[least, most]: [f32; 2], k| least + (most - least) * jostle.random(slot, k);
    let lateral = between(jolt.lateral, 1) * width * outward;
    let drop = (jolt.drop + jolt.drop_middle * centred) * height;
    let roll = between(jolt.roll_degrees, 2).to_radians() * -outward;
    let s = jostle.strength;
    // A card's own up points away from its edge of the window in either hand, as the
    // opponent's fan is turned half way round.
    let up = pose.rotation * glam::Vec3::Y;
    pose.position += right * lateral * s;
    pose.rotation *= Quat::from_rotation_z(roll * s);
    let mut drop = drop * s;
    // The viewer's card keeps its press strip, and a square of the press target's size, inside
    // the window's safe area, which on the phone leaves it little room to drop.
    if side == Side::YOU {
        let top = (camera.card_box(pose).0.iter()).fold(f32::INFINITY, |top, c| top.min(c.y));
        let window = camera.window;
        let bottom = window.size.height - window.safe_area.bottom;
        let room = (bottom - top - layout.strip.max(layout.target)).max(0.0);
        let per_mm = camera.points_per_millimetre(pose.position);
        if per_mm > 0.0 {
            drop = drop.min(room / per_mm);
        }
    }
    pose.position -= up * drop;
}

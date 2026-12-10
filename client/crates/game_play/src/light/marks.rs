//! Draws the marks that `Lit` holds (docs/vellum-3d.md, "Objects and placement": marks are
//! separate quads). Each mark is the `marks` entry of the same name in
//! `data/ui-conventions.json`, drawn as the web interface draws it (`ui/src/stage/stage.css`,
//! `.stage-mark-*`):
//!
//! - eligible, selected and the two target marks are an outline round the card or ability, in
//!   the mark's color, that moves and turns with it: the stylesheet's four box shadows (a solid
//!   ring, two halos and a line inside the edge), each a `BoxShadow` record (`Outline`);
//! - suggested is a thin line in the ember color a little outside the card;
//! - paying draws no outline: the permanent turns as it would tap, and a tap symbol lies on its
//!   middle;
//! - the HUD paints a player's eligibility, selection and targeting marks on the orb face.
//!
//! Which mark a thing wears is never decided here: the session's scripts and the prompt that is
//! open begin and end them.

use std::f32::consts::FRAC_PI_2;

use glam::{Affine3A, Quat, Vec2, Vec3};
use vellum_protocol::protocol::{ObjectId, Side};
use vellum_protocol::script::{Mark, Subject};

use super::{Lit, MarkSpan, Open, Span};
use crate::play::{Focused, LightTarget, Scene};
use game_table::table::labels::{OVERLAPPED, TAPPED};
use game_table::table::{Look, PILE_IDS};
use kit_base::data::light::Light;
use kit_base::palette::Palette;
use kit_base::pose::{Curve, Pose};
use kit_frame::frame::text::faded;
use kit_frame::frame::vfx::{HighlightStyle, HighlightTint, shadow_opacity};
use kit_frame::frame::{
    AnchorBox, Band, Draw, ElementId, FrameBuilder, MARK_IDS, NameRef, NodeRef, Place, Resolved,
    Ring, Role, ShapeAnchor, StateBits, box_shadow_reach, outline_corners, rows, sprites,
};
use kit_fx::effects::Reach;
use kit_fx::effects::vfx::{HighlightVfx, unit_hash, write_highlight};
use kit_ui::element::Shadow;
use kit_ui::layout::shape_radius;

/// The reserved mark element id for keyboard focus, above the indices of open `Lit` spans.
pub const FOCUS_MARK_ID: ElementId = ElementId(MARK_IDS + (1 << 20));

/// Samples the mark's fade.
fn shown(open: &Open, now: u64) -> f32 {
    kit_space::motion::visibility(open.begins, open.ends, Curve::EASE_OUT, now)
}

/// The mark stands from the start of its entrance to the end of its exit.
fn stands(open: &Open, now: u64) -> bool {
    now >= open.begins.from && open.ends.is_none_or(|ends| now < ends.to)
}

/// Changes how the card `on` is drawn at `now` for the marks on it in `lit`: `focused` while a
/// `dwell` step leaves it to be read (`Span::Focus`), the state bits of the marks it wears, and
/// for `paying` a quarter turn toward tapped as the mark comes up (`ui/src/stage/tracks.ts`,
/// `paying`), drawn a little above the cards it now reaches across and marked `OVERLAPPED` while
/// turned in place.
/// A permanent the script has already tapped under the mark lies turned as it rests, and does
/// not turn again.
pub fn look(light: &Light, lit: &Lit, on: Subject, now: u64, look: &mut Look) {
    for open in lit.open() {
        let mark = match open.span {
            Span::Focus(focused) if focused == on && stands(open, now) => {
                look.state |= StateBits::FOCUSED;
                continue;
            }
            Span::Mark(MarkSpan { mark, on: marked }) if marked == on && stands(open, now) => mark,
            _ => continue,
        };
        match mark {
            Mark::Eligible => look.state |= StateBits::ELIGIBLE,
            Mark::Selected => look.state |= StateBits::SELECTED,
            Mark::Blocked => look.state |= StateBits::BLOCKED,
            Mark::FriendlyTarget | Mark::HostileTarget => look.state |= StateBits::TARGET,
            Mark::Suggested => {}
            Mark::Paying => {
                let turned = shown(open, now);
                if look.state & TAPPED == 0 {
                    look.pose.rotation *= Quat::from_rotation_z(-FRAC_PI_2 * turned);
                    if turned > 0.0 {
                        look.state |= OVERLAPPED;
                    }
                }
                look.pose.position.z += light.paying_lift * turned;
            }
        }
    }
}

/// The resting pass for a mark. Marks on cards lying close to the table are tested against
/// the cards above them. The rest share the pass used for hand cards and stack items.
#[must_use]
pub fn band(light: &Light, on: Subject, pose: &Pose) -> Band {
    if matches!(on, Subject::Object { .. }) && pose.position.z < light.on_table_below {
        Band::TableMarks
    } else {
        Band::RaisedMarks
    }
}

/// The color of the outline or symbol in `palette`. Blocked cards have no outline.
const fn tint(mark: Mark, palette: &Palette) -> [u8; 4] {
    match mark {
        Mark::Eligible => palette.mark_eligible,
        Mark::Selected => palette.mark_selected,
        Mark::Blocked => [0; 4],
        Mark::Suggested => palette.mark_suggested,
        Mark::Paying => palette.mark_paying,
        Mark::FriendlyTarget => palette.mark_friendly_target,
        Mark::HostileTarget => palette.mark_hostile_target,
    }
}

/// Whether a selection gets a second outline so its shape distinguishes it from eligibility.
#[must_use]
pub fn doubled_outline(mark: Mark, colourblind: bool) -> bool {
    colourblind && mark == Mark::Selected
}

const fn orb_face_mark(mark: Mark) -> bool {
    matches!(
        mark,
        Mark::Eligible | Mark::Selected | Mark::FriendlyTarget | Mark::HostileTarget
    )
}

/// Life-orb marks in paint order, with the same time and tone as card marks, in the colours of
/// `palette`. The HUD draws them above the orb's art and beneath its number.
pub fn player_faces<'a>(
    lit: &'a Lit,
    now: u64,
    palette: &'static Palette,
) -> impl Iterator<Item = (usize, Side, Mark, [u8; 4])> + 'a {
    lit.open()
        .iter()
        .enumerate()
        .filter_map(move |(index, open)| {
            let Span::Mark(MarkSpan {
                mark,
                on: Subject::Player { player },
            }) = open.span
            else {
                return None;
            };
            let opacity = shown(open, now);
            (orb_face_mark(mark) && opacity > 0.0)
                .then(|| (index, player, mark, faded(tint(mark, palette), opacity)))
        })
}

/// The centre of a mark lifted above its card's face along the face normal. Cards in a
/// battlefield row are separated in Z by `card.layer * scale`, which is
/// `card.layer * scale * normal.z` along the tilted normal, so table marks clamp their lift to
/// half that spacing and never poke through a card stacked in front of them.
fn lifted_position(pose: &Pose, band: Band, light: &Light, layer: f32) -> Vec3 {
    let normal = pose.rotation * Vec3::Z;
    let height = if band == Band::TableMarks && normal.z.abs() > 0.1 {
        light.lift.min(0.5 * layer * pose.scale * normal.z.abs())
    } else {
        light.lift
    };
    pose.position + normal * height
}
/// Writes the records of the marks in `lit` as they are at `now`: for each, quads lying just
/// over the face of the thing it is on, so that they move and turn with it. Two marks on one
/// card or ability are both drawn over the same box, as the web's are. A mark on an object
/// shares its paint band,
/// so it follows the object in flight, in a screen preview, or under the pointer.
pub fn write(
    lit: &Lit,
    focused: Option<Focused>,
    (now, hover): (u64, Option<(usize, u64)>),
    scene: &Scene<'_>,
    builder: &mut FrameBuilder<'_>,
) {
    let light = &scene.table().data().light;
    let open = lit.open();
    for (index, mark_open) in open.iter().enumerate() {
        let Span::Mark(MarkSpan { mark, on }) = mark_open.span else {
            continue;
        };
        // A card beneath a collapsed row's pile is hidden, so the pile's top card wears its
        // mark, once for each kind of mark the pile's cards wear.
        let on = pile_top(scene, on);
        let drawn = open[..index].iter().any(|earlier| {
            matches!(earlier.span, Span::Mark(MarkSpan { mark: other, on: marked })
                if other == mark && pile_top(scene, marked) == on && shown(earlier, now) > 0.0)
        });
        if drawn {
            continue;
        }
        if matches!(on, Subject::Player { .. }) && orb_face_mark(mark) {
            continue;
        }
        let shown = shown(mark_open, now);
        if shown <= 0.0 || mark == Mark::Blocked {
            continue;
        }
        let Some(target) = scene.light_target(on, builder) else {
            continue;
        };
        let reach = target.reach;
        let pose = reach.pose;
        let tint = faded(tint(mark, builder.palette()), shown);
        let band = target.band.records(band(light, on, &pose));
        let position = lifted_position(&pose, band, light, scene.table().camera().data.card.layer);
        let camera = scene.table().camera();
        let node = MarkNode {
            index,
            mark,
            target,
            shown,
            camera,
        };
        let clip = target
            .element
            .and_then(|(_, element)| element.clip)
            .and_then(|rect| {
                builder.scissor(kit_base::geometry::zoom_rect(
                    rect,
                    (Vec2::ZERO, camera.window.scale),
                ))
            })
            .unwrap_or(0);
        if mark == Mark::Paying {
            write_paying(light, &pose, (band, clip), position, tint, &node, builder);
            continue;
        }
        if let Some(outline) = Outline::of(mark, builder.colourblind(), light.outline_grow)
            && matches!(on, Subject::Object { .. } | Subject::Ability { .. })
        {
            let timing = (
                now,
                now.saturating_sub(mark_open.begins.from),
                subject_seed(on),
            );
            outline.write((band, clip), position, tint, timing, &node, builder);
            continue;
        }
        // Each outline begun earlier on the same thing, and still open, lies inside this one.
        let inside = open[..index]
            .iter()
            .filter(|earlier| {
                matches!(earlier.span, Span::Mark(MarkSpan { mark: other, on: marked })
                    if marked == on && !matches!(other, Mark::Blocked | Mark::Paying))
            })
            .count();
        #[expect(clippy::cast_precision_loss, reason = "a handful of marks")]
        let grow = light.outline_grow * pose.scale * (1 + inside) as f32;
        let size = sprites::outline_size(reach.half + Vec2::splat(grow));
        let transform = pose.sheared(Affine3A::from_scale_rotation_translation(
            size.extend(1.0),
            pose.rotation,
            position,
        ));
        let outline = Draw::glow(transform, tint, sprites::OUTLINE, 0.0);
        let element = node.register(outline.model, sprites::OUTLINE_LINE, builder);
        builder.ring(Ring {
            element,
            name: mark.name(),
            model: outline.model,
            line: sprites::OUTLINE_LINE,
            outer: sprites::OUTLINE_OUTER,
            tint,
            animated_tint: None,
            shadows: &[],
            frames: 0.0,
            radius: 0.0,
        });
        builder.draw(band, outline.with_clip(clip));
    }
    if let Some((slot, since)) = hover {
        write_hover(lit, (now, slot, since), scene, builder);
    }
    if let Some(focused) = focused {
        write_focus(focused, scene, builder);
    }
}

/// Resolves the geometry and paint band of the focused table target, or `None` for a player
/// (drawn on the life orb by `game_hud::hud::orb_marks::write`) or an undrawn target.
fn focus_target(
    focused: Focused,
    scene: &Scene<'_>,
    builder: &FrameBuilder<'_>,
) -> Option<(LightTarget, Band)> {
    let light = &scene.table().data().light;
    let camera = scene.table().camera();
    match focused {
        Focused::Subject(Subject::Player { .. }) => None,
        Focused::Subject(on) => {
            let on = pile_top(scene, on);
            let target = scene.light_target(on, builder)?;
            let band = target.band.records(band(light, on, &target.reach.pose));
            Some((target, band))
        }
        Focused::Pile(index) => {
            let offset = u32::try_from(index).ok()?;
            let id = ElementId(PILE_IDS + offset);
            let (elem_index, node) = builder.anchor_element(&NodeRef::Id(id))?;
            let pose = node.pose?;
            let target = LightTarget {
                id,
                bounds: AnchorBox::around(node.corners),
                reach: Reach::plain(pose, camera.data.card.half() * pose.scale),
                element: Some((elem_index, node)),
                band: builder.node_band(elem_index),
                moving: false,
            };
            let resting = if pose.position.z < light.on_table_below {
                Band::TableMarks
            } else {
                Band::RaisedMarks
            };
            Some((target, target.band.records(resting)))
        }
    }
}

/// Draws the keyboard focus outline ring on the focused table card, ability plate or pile.
/// Uses the existing hover highlight color and `LIT` outline shadows in both visual tiers;
/// player focus is drawn on the life orb by `game_hud::hud::orb_marks::write`.
fn write_focus(focused: Focused, scene: &Scene<'_>, builder: &mut FrameBuilder<'_>) {
    let Some((target, band)) = focus_target(focused, scene, builder) else {
        return;
    };
    let light = &scene.table().data().light;
    let camera = scene.table().camera();
    let pose = target.reach.pose;
    let position = lifted_position(&pose, band, light, camera.data.card.layer);
    let clip = target
        .element
        .and_then(|(_, element)| element.clip)
        .and_then(|rect| {
            builder.scissor(kit_base::geometry::zoom_rect(
                rect,
                (Vec2::ZERO, camera.window.scale),
            ))
        })
        .unwrap_or(0);
    let outline = Outline {
        grow: 0.0,
        radius: 0.05,
        shadows: &LIT,
        extra_grow: None,
    };
    let frame = builder.card().x;
    let scale = pose.scale.max(f32::EPSILON);
    let size = 2.0 * (target.reach.half / scale + Vec2::splat(outline.grow * frame));
    let radius = outline.radius * frame;
    let placed = |quad: Vec2| pose.frame((quad * scale).extend(1.0), position);
    let model = rows(placed(size));
    let line = [0.5, 0.5];
    let element = register_mark(
        FOCUS_MARK_ID,
        "focused",
        (target, 1.0, camera),
        (model, line),
        ShapeAnchor::Outline(target.id),
        builder,
    );
    let tint = builder.palette().mark_hover;
    let mut farthest = 0.0_f32;
    for inset in [false, true] {
        for layer in outline
            .shadows
            .iter()
            .rev()
            .filter(|layer| layer.inset == inset)
        {
            let [red, green, blue, _] = tint;
            let opacity = shadow_opacity(tint[3], layer.color[3]);
            let shadow = Shadow {
                blur: layer.blur * frame,
                spread: layer.spread * frame,
                color: [red, green, blue, opacity],
                ..*layer
            };
            let reach = box_shadow_reach(&shadow);
            farthest = farthest.max(reach);
            let spread = if inset { -shadow.spread } else { shadow.spread };
            let draw = Draw::box_shadow(
                placed(size + Vec2::splat(2.0 * reach)),
                shadow.color,
                size,
                radius,
                &shadow,
                shape_radius(size, radius, spread),
            )
            .with_clip(clip);
            builder.draw(band, draw);
        }
    }
    let outer = Vec2::splat(0.5) + Vec2::splat(farthest) / size.max(Vec2::splat(f32::EPSILON));
    builder.ring(Ring {
        element,
        name: "focused",
        model,
        line,
        outer: outer.to_array(),
        tint,
        animated_tint: None,
        shadows: outline.shadows,
        frames: size.x / frame,
        radius: outline.radius,
    });
}

/// Draws the cyan-blue hover highlight over the card in `slot` that the mouse pointer has
/// pointed at since `since`, when that card wears the eligible mark (Arena's highlight type
/// Hover, seen at `IEXcjBn3BXk` 17:59). It is the eligible shimmer and appear pop in the hover
/// palette, so it shows in the Enhanced tier only: Baseline keeps the eligible outline.
fn write_hover(
    lit: &Lit,
    (now, slot, since): (u64, usize, u64),
    scene: &Scene<'_>,
    builder: &mut FrameBuilder<'_>,
) {
    let Ok(id) = u16::try_from(slot) else {
        return;
    };
    let on = Subject::Object { slot: ObjectId(id) };
    let eligible = lit.open().iter().find(|open| {
        matches!(open.span, Span::Mark(MarkSpan { mark: Mark::Eligible, on: marked }) if marked == on)
            && stands(open, now)
    });
    let Some(eligible) = eligible else {
        return;
    };
    let shown = shown(eligible, now);
    let hover = builder.palette().mark_hover;
    let Some(target) = scene.light_target(on, builder) else {
        return;
    };
    let light = &scene.table().data().light;
    let pose = target.reach.pose;
    let band = target.band.records(band(light, on, &pose));
    let position = lifted_position(&pose, band, light, scene.table().camera().data.card.layer);
    let clip = target
        .element
        .and_then(|(_, element)| element.clip)
        .and_then(|rect| {
            builder.scissor(kit_base::geometry::zoom_rect(
                rect,
                (Vec2::ZERO, scene.table().camera().window.scale),
            ))
        })
        .unwrap_or(0);
    let scale = pose.scale.max(f32::EPSILON);
    let size = 2.0 * (target.reach.half / scale);
    write_highlight(
        builder,
        &HighlightVfx {
            style: HighlightStyle::Hover,
            band,
            pop_band: pop_band(band),
            clip,
            seed: subject_seed(on),
            now,
            age_ns: now.saturating_sub(since),
            base_size: size,
            tint: faded(hover, shown),
            reduced_motion: builder.reduced_motion(),
        },
        |quad: Vec2| pose.frame((quad * scale).extend(1.0), position),
    );
}

/// The group face wears a prompt mark for a card that shares its touch target.
fn pile_top(scene: &Scene<'_>, on: Subject) -> Subject {
    match on {
        Subject::Object { slot } => scene
            .mark_face(slot)
            .map_or(on, |slot| Subject::Object { slot }),
        Subject::Ability { .. } | Subject::Player { .. } => on,
    }
}

/// One layer of a mark's outline as `ui/src/stage/stage.css` writes it, centred on the box:
/// blurred by `blur` and grown by `spread`, both in frames (the stylesheet's `--frame`, a
/// card's width), in white at `opacity` out of 255, which the mark's color tints.
const fn layer(blur: f32, spread: f32, opacity: u8) -> Shadow {
    Shadow::new(0.0, 0.0, blur, [255, 255, 255, opacity]).spread(spread)
}

/// The `box-shadow` of `.stage-mark-eligible` and `.stage-mark-selected`: a solid ring, a halo
/// at 80%, a wider halo at 45% and a line inside the edge at 90%.
const LIT: [Shadow; 4] = [
    layer(0.0, 0.014, 255),
    layer(0.05, 0.03, 204),
    layer(0.14, 0.05, 115),
    layer(0.0, 0.012, 230).inset(),
];

/// The `box-shadow` of the two target marks, whose halo is wider and fuller than `LIT`'s: a
/// solid ring, a halo, a wider halo at 70% and a blurred line inside the edge.
const TARGET: [Shadow; 4] = [
    layer(0.0, 0.018, 255),
    layer(0.07, 0.045, 255),
    layer(0.2, 0.08, 179),
    layer(0.04, 0.014, 255).inset(),
];

/// `.stage-mark-suggested`'s solid border of 0.016 frames, as an inset shadow of that spread
/// inside its box.
const SUGGESTED: [Shadow; 1] = [layer(0.0, 0.016, 255).inset()];

/// Draws the tap symbol for `Mark::Paying`, keeping its orientation while the card turns under it.
fn write_paying(
    light: &Light,
    pose: &Pose,
    (band, clip): (Band, u8),
    position: Vec3,
    tint: [u8; 4],
    node: &MarkNode<'_>,
    builder: &mut FrameBuilder<'_>,
) {
    let size = light.tap_size * pose.scale;
    let was_tapped = node
        .target
        .element
        .is_some_and(|(_, elem)| elem.state.has(TAPPED));
    let rotation = if was_tapped {
        pose.rotation
    } else {
        pose.rotation * Quat::from_rotation_z(FRAC_PI_2 * node.shown)
    };
    let transform = pose.sheared(Affine3A::from_scale_rotation_translation(
        Vec3::new(size, size, 1.0),
        rotation,
        position,
    ));
    let draw = Draw::glow(transform, tint, sprites::TAP, 0.0).with_clip(clip);
    node.register(draw.model, [0.5, 0.5], builder);
    builder.draw(band, draw);
}

/// Deterministic per-subject phase seed so adjacent cards shimmer out of lockstep.
fn subject_seed(on: Subject) -> f32 {
    let slot = match on {
        Subject::Object { slot } => usize::from(slot.0),
        Subject::Ability { id } => (id as usize).wrapping_mul(31),
        Subject::Player { player } => usize::from(player == Side::OPPONENT) + 10_000,
    };
    unit_hash(slot, 0)
}

/// The marks that draw the Enhanced shimmer and appearance effect.
const fn highlight_style(mark: Mark) -> Option<HighlightStyle> {
    match mark {
        Mark::Eligible => Some(HighlightStyle::Eligible),
        Mark::Selected => Some(HighlightStyle::Selected),
        _ => None,
    }
}

/// Band for the one-shot highlight appear pop: table and hand marks route their pop to
/// `Band::Glows` for calibrated bloom while keeping depth testing; flat-layer marks stay in
/// their own layer band.
const fn pop_band(band: Band) -> Band {
    match band {
        Band::TableMarks | Band::RaisedMarks => Band::Glows,
        other => other,
    }
}

/// A mark's outline as the web interface's `.stage-mark` element draws it: a box over the card
/// or ability, `grow` frames larger on every side (the element's negative `inset`), with
/// corners of `radius` frames, and its CSS box shadows.
struct Outline {
    grow: f32,
    radius: f32,
    shadows: &'static [Shadow],
    extra_grow: Option<f32>,
}

impl Outline {
    /// The outline of `mark`, or none for `paying`, which draws a symbol and no outline.
    fn of(mark: Mark, colourblind: bool, outline_grow: f32) -> Option<Self> {
        let (grow, radius, shadows): (f32, f32, &'static [Shadow]) = match mark {
            Mark::Eligible | Mark::Selected => (0.0, 0.05, &LIT),
            Mark::FriendlyTarget | Mark::HostileTarget => (0.0, 0.05, &TARGET),
            Mark::Suggested => (0.04, 0.08, &SUGGESTED),
            Mark::Blocked | Mark::Paying => return None,
        };
        Some(Self {
            grow,
            radius,
            shadows,
            extra_grow: doubled_outline(mark, colourblind).then_some(2.0 * outline_grow),
        })
    }

    /// Writes one record per shadow in the card's own plane and units, with the same clip
    /// as the card. The outer shadows come first, then the inset ones, as CSS paints them.
    /// Marks with a `HighlightStyle` draw the procedural shimmer and appear pop in the Enhanced
    /// tier, and an animated tint on the Baseline outline.
    fn write(
        &self,
        (band, clip): (Band, u8),
        position: Vec3,
        tint: [u8; 4],
        (now, age_ns, seed): (u64, u64, f32),
        node: &MarkNode<'_>,
        builder: &mut FrameBuilder<'_>,
    ) {
        let frame = builder.card().x;
        let pose = node.target.reach.pose;
        let scale = pose.scale.max(f32::EPSILON);
        let size = 2.0 * (node.target.reach.half / scale + Vec2::splat(self.grow * frame));
        let radius = self.radius * frame;
        let placed = |quad: Vec2| pose.frame((quad * scale).extend(1.0), position);
        let model = rows(placed(size));
        let line = [0.5, 0.5];
        let element = node.register(model, line, builder);
        let style = highlight_style(node.mark);
        let enhanced = style.is_some_and(|style| {
            write_highlight(
                builder,
                &HighlightVfx {
                    style,
                    band,
                    pop_band: pop_band(band),
                    clip,
                    seed,
                    now,
                    age_ns,
                    base_size: size,
                    tint,
                    reduced_motion: builder.reduced_motion(),
                },
                placed,
            )
        });
        let animated_tint = (style.is_some() && !enhanced).then_some(HighlightTint {
            base: tint,
            began: now.saturating_sub(age_ns),
            seed,
        });
        let draw_tint = animated_tint.map_or(tint, |track| track.at(now));
        // Enhanced supplies the inner ring with its shimmer. In both tiers, the outer ring
        // uses the same four shadows on a larger box so the two solid rims stay distinct.
        for extra in [Some(0.0), self.extra_grow].into_iter().flatten() {
            let size = size + Vec2::splat(2.0 * extra);
            let radius = radius + extra;
            let mut farthest = 0.0_f32;
            for inset in [false, true] {
                for layer in self
                    .shadows
                    .iter()
                    .rev()
                    .filter(|layer| layer.inset == inset)
                {
                    let [red, green, blue, _] = draw_tint;
                    let opacity = shadow_opacity(draw_tint[3], layer.color[3]);
                    let shadow = Shadow {
                        blur: layer.blur * frame,
                        spread: layer.spread * frame,
                        color: [red, green, blue, opacity],
                        ..*layer
                    };
                    let reach = box_shadow_reach(&shadow);
                    farthest = farthest.max(reach);
                    if !enhanced || extra > 0.0 {
                        let spread = if inset { -shadow.spread } else { shadow.spread };
                        let draw = Draw::box_shadow(
                            placed(size + Vec2::splat(2.0 * reach)),
                            shadow.color,
                            size,
                            radius,
                            &shadow,
                            shape_radius(size, radius, spread),
                        )
                        .with_clip(clip);
                        if let Some(track) = animated_tint {
                            builder.draw_highlight_shadow(band, draw, track, layer.color[3]);
                        } else {
                            builder.draw_tier_only(band, draw);
                        }
                    }
                }
            }
            let outer =
                Vec2::splat(0.5) + Vec2::splat(farthest) / size.max(Vec2::splat(f32::EPSILON));
            builder.ring(Ring {
                element,
                name: node.mark.name(),
                model: rows(placed(size)),
                line,
                outer: outer.to_array(),
                tint: draw_tint,
                animated_tint,
                shadows: self.shadows,
                frames: size.x / frame,
                radius: self.radius + extra / frame,
            });
        }
    }
}

/// A mark and the target it follows in the current frame.
struct MarkNode<'a> {
    index: usize,
    mark: Mark,
    target: LightTarget,
    shown: f32,
    camera: &'a game_table::table::Camera,
}

impl MarkNode<'_> {
    fn register(&self, model: [f32; 12], line: [f32; 2], builder: &mut FrameBuilder<'_>) -> u32 {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "active marks fit the mark id range"
        )]
        let id = ElementId(MARK_IDS + self.index as u32);
        let target_id = self.target.id;
        let anchor = if self.mark == Mark::Paying {
            ShapeAnchor::Symbol(target_id)
        } else {
            ShapeAnchor::Outline(target_id)
        };
        register_mark(
            id,
            self.mark.name(),
            (self.target, self.shown, self.camera),
            (model, line),
            anchor,
            builder,
        )
    }
}

/// Registers a `Role::Mark` resolved node decorated onto its target.
fn register_mark(
    id: ElementId,
    name: &'static str,
    (target, shown, camera): (LightTarget, f32, &game_table::table::Camera),
    (model, line): ([f32; 12], [f32; 2]),
    anchor: ShapeAnchor,
    builder: &mut FrameBuilder<'_>,
) -> u32 {
    let pose = target.reach.pose;
    let (parent, place, clip, state) = target
        .element
        .map_or((u32::MAX, Place::Layer, None, 0), |(index, target)| {
            (index, target.place, target.clip, target.state.0)
        });
    let at = builder.resolved(
        name,
        Resolved {
            id,
            parent,
            role: Role::Mark,
            name: NameRef::default(),
            place,
            pose: Some(pose),
            corners: outline_corners(model, line, camera.view_projection, camera.window.size),
            depth: camera.depth(pose.position),
            opacity: shown,
            clip,
            interactive: false,
            state: StateBits(
                StateBits::PASSES
                    | state
                        & (StateBits::MOVING
                            | StateBits::HELD
                            | StateBits::SHOWN
                            | StateBits::RAISED
                            | StateBits::LAYOUT_MOTION),
            ),
            face: None,
            count: 1,
            annotations: Default::default(),
        },
    );
    builder.decorate(at, anchor);
    at
}

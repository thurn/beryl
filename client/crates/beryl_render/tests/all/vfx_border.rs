//! Every procedural effect (`Material::Vfx`) ends inside its quad, so no straight side of a quad
//! shows on the table. The player saw a faint rectangle round each creature that entered: the
//! landing dust's dark ground shadow was still at about half strength where `vfx_quad_edge`
//! began to fade it, and that fade follows the quad's straight sides.
//!
//! The tests of each effect in `vfx.rs` look only at the four corner pixels of its quad, over a
//! black table, at one moment. A dark shadow cannot be seen on black, and a rim along a side is
//! not at a corner, so they passed. The checks here are rendered, because only the pixels show
//! the fault. Each effect is drawn over a grey table, on which both a shadow's darkening and a
//! glow's light show, at many moments of its run and in every style, and the band along each
//! side of its quad must show the table unchanged. `sweep` matches every `Vfx` kind, so a new
//! kind does not compile until it says how this test draws it. The effects that already showed
//! their sides when the all-effects test was written are listed in `KNOWN`, which may only
//! shrink.

use glam::{Affine3A, Quat, Vec2, Vec3};
use kit_base::atlas::Tier;
use kit_base::tokens::size::{COMET_ORBIT_HEIGHT, COMET_ORBIT_WIDTH};
use kit_frame::frame::{Band, Draw, LineStyle, Vfx, vfx};

use super::enhanced::enhanced;
use super::render::{Picture, draw_in, overhead, rectangle};

/// A mid-grey table, so that both the shadow's darkening and the dust's glow show.
const TABLE: [u8; 3] = [90, 90, 90];
/// The quad's width in millimetres; the camera shows one millimetre per pixel.
const WIDTH: f32 = 100.0;
/// The landing dust quad's height over its width, as `data/client/effects/settle.json` draws it.
const SETTLE_ASPECT: f32 = 1.35;
/// How far a pixel outside the oval may be from the table's color, in levels of 255.
const TOLERANCE: u8 = 2;
/// The moments of a run each effect is drawn at.
const MOMENTS: u16 = 16;

/// Draws effect `kind` in `style` on a quad `size` millimetres large, centred over a grey table,
/// with `params` (`[time, opacity, seed, aspect]` for every kind).
fn shade(
    renderer: &mut beryl_render::Renderer,
    (kind, style): (Vfx, u8),
    size: Vec2,
    params: [f32; 4],
) -> Picture {
    let transform = Affine3A::from_scale_rotation_translation(
        size.extend(1.0),
        Quat::IDENTITY,
        Vec3::new(0.0, 0.0, 1.0),
    );
    let tint = [255, 198, 127, 255];
    let draw = match kind {
        Vfx::LineHead => Draw::vfx_line_head(transform, 1.0, line_style(style), params),
        _ => Draw::vfx_styled(transform, tint, kind, style, params),
    };
    let table = rectangle(Vec2::ZERO, Vec2::splat(400.0), 0.0, TABLE);
    let records = [(Band::Opaque, table), (Band::Glows, draw)];
    draw_in(Tier::Enhanced, renderer, overhead(), (200, 200), &records).0
}

/// The largest change to the table's color at the points of a quad `size` large that `skip`
/// does not leave out, in quad coordinates from -1 to 1 on each axis.
fn changed(picture: &Picture, size: Vec2, skip: impl Fn(f32, f32) -> bool) -> u8 {
    let mut worst = 0;
    for step_y in -50..=50 {
        for step_x in -50..=50 {
            let (u, v) = (step_x as f32 / 50.0, step_y as f32 / 50.0);
            if skip(u, v) {
                continue;
            }
            let pixel = picture.overhead(u * size.x * 0.495, v * size.y * 0.495);
            let change = pixel.iter().zip(TABLE).map(|(&a, b)| a.abs_diff(b));
            worst = worst.max(change.max().unwrap_or(0));
        }
    }
    worst
}

#[test]
fn entry_smoke_and_dust_end_inside_an_oval_in_their_quads() {
    let mut renderer = enhanced();
    let size = Vec2::new(WIDTH, WIDTH * SETTLE_ASPECT);
    // Every landing dust style (three sizes, on the ground and flying) and the mythic glow.
    let effects = (0..6).map(|style| (Vfx::Settle, style));
    for effect in effects.chain([(Vfx::MythicArrival, 0)]) {
        for step in 0..20 {
            let t = (step as f32 + 0.5) / 20.0;
            let picture = shade(&mut renderer, effect, size, [t, 1.0, 0.3, SETTLE_ASPECT]);
            // Leave out the oval inscribed in the quad, with a margin of 3% of its radius.
            let change = changed(&picture, size, |u, v| u.hypot(v) < 1.03);
            assert!(
                change <= TOLERANCE,
                "{effect:?} at {t:.3} changes the table by {change} levels \
                 outside the oval in its quad, so the quad's sides show"
            );
        }
    }
}

/// A side of an effect's quad, in the quad's own axes: x runs from `Left` to `Right` and y from
/// `Bottom` to `Top`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Left,
    Right,
    Bottom,
    Top,
}

impl Side {
    const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Bottom, Self::Top];

    /// Whether the point (u, v) of the quad, from -1 to 1 on each axis, lies in the band along
    /// this side: the outer 4% of the quad.
    fn holds(self, u: f32, v: f32) -> bool {
        match self {
            Self::Left => u <= -0.96,
            Self::Right => u >= 0.96,
            Self::Bottom => v <= -0.96,
            Self::Top => v >= 0.96,
        }
    }
}

/// How the all-effects test draws one kind of effect.
struct Sweep {
    /// How many styles (`Draw::uv[3]`) the kind has.
    styles: u8,
    /// The quad's size in millimetres, at most 190 on each side to fit the picture.
    size: Vec2,
    /// The aspect the kind's shader is told (`params[3]`), which for a padded combat shape is
    /// the shape's height over its width, not the quad's.
    aspect: f32,
    /// Whether the effect loops on a clock in seconds rather than running once over a progress
    /// from 0 to 1.
    looping: bool,
    /// The sides where the effect meets something else drawn on, so that light may reach them.
    open: &'static [Side],
}

impl Sweep {
    /// A one-shot effect on a quad `aspect` times as tall as it is wide.
    fn once(styles: u8, aspect: f32) -> Self {
        let size = Vec2::new(WIDTH, WIDTH * aspect);
        Self {
            styles,
            size,
            aspect,
            looping: false,
            open: &[],
        }
    }

    /// A looping effect on a quad `aspect` times as tall as it is wide.
    fn looped(styles: u8, aspect: f32) -> Self {
        Self {
            looping: true,
            ..Self::once(styles, aspect)
        }
    }

    /// A looping combat shape `height` tall on a base 100 wide, padded by `pad` as
    /// `kit_fx::effects::vfx::write_fighter` pads it.
    fn padded(height: f32, pad: [f32; 3]) -> Self {
        let (size, _) = vfx::padded_quad(WIDTH, height, pad);
        Self {
            styles: 1,
            size,
            aspect: height / WIDTH,
            looping: true,
            open: &[],
        }
    }

    /// This sweep, with light allowed to reach `open`.
    fn open(self, open: &'static [Side]) -> Self {
        Self { open, ..self }
    }
}

/// How the all-effects test draws `kind`, with the styles, quad shapes and clocks the client
/// draws it with, or `None` for a kind whose quad is meant to show an edge.
fn sweep(kind: Vfx) -> Option<Sweep> {
    let sweep = match kind {
        // The live chevron, at the shape a card-wide attack draws. Its V ends on the top edge of
        // the attacking card, at the bottom of its quad.
        Vfx::Chevron | Vfx::ChevronBlocked => {
            Sweep::padded(25.0, vfx::CHEVRON_PAD).open(&[Side::Bottom])
        }
        Vfx::ShieldDome => Sweep::padded(30.0, vfx::SHIELD_PAD),
        // A ribbon is drawn as segments that meet end to end, so its ends reach the quad's edge
        // where the next segment carries on from it. The burning rim of a dying card follows its
        // `dissolve` channel across the card's own quad, so it reaches the card's edges as the
        // card burns away.
        // The table's ambient shafts cover the whole window, so their quad's sides lie off
        // screen.
        Vfx::LineRibbon | Vfx::DeathEdge | Vfx::Ambient => return None,
        // The spearhead at the end of a line, 150 long, on the quad `kit_fx::effects::line_vfx`
        // pads round it. Its back joins the line's last ribbon segment.
        Vfx::LineHead => {
            let [length_pad, width_pad] = vfx::LINE_HEAD_PAD;
            let across = (1.0 + width_pad) / (vfx::LINE_HEAD_ASPECT * (1.0 + length_pad));
            Sweep {
                styles: 6,
                size: Vec2::new(150.0, 150.0 * across),
                aspect: vfx::LINE_HEAD_ASPECT,
                looping: true,
                open: &[Side::Left],
            }
        }
        Vfx::CounterAdd
        | Vfx::CounterAddNeg
        | Vfx::CounterRemove
        | Vfx::ShieldAdd
        | Vfx::ShieldRemove
        | Vfx::ChoiceFlash
        | Vfx::PtPlump
        | Vfx::LoyaltyUp
        | Vfx::LoyaltyDown
        | Vfx::StackEnter
        | Vfx::StackExit => Sweep::once(1, 1.4),
        Vfx::Settle => Sweep::once(6, SETTLE_ASPECT),
        Vfx::MythicArrival => Sweep::once(1, SETTLE_ASPECT),
        Vfx::HighlightShimmer => Sweep::looped(3, 1.32),
        Vfx::HighlightPop => Sweep::once(3, 1.29),
        Vfx::Probe
        | Vfx::ManaBirth
        | Vfx::ManaHit
        | Vfx::BoltBirth
        | Vfx::BoltHit
        | Vfx::Bounce
        | Vfx::TransformFlare
        | Vfx::ScryEnd
        | Vfx::LifeLoss
        | Vfx::MythicStackOutro
        | Vfx::Death
        | Vfx::Exile => Sweep::once(1, 1.0),
        Vfx::CombatHit | Vfx::LifeUp => Sweep::once(3, 1.0),
        Vfx::Defeat => Sweep::once(2, 1.0),
        // The comet is long along its way, with its front a fifth of the quad from its leading
        // edge, as `game_play::light::streaks` draws it. Its tail joins the bolt's streak.
        Vfx::Bolt => Sweep::once(1, 1.0 / 3.0).open(&[Side::Left]),
        Vfx::MythicStack => Sweep::looped(1, 1.6),
        // The scry glow, and one ambient mote: a round dot in a square quad.
        Vfx::Scry | Vfx::AmbientMote | Vfx::SummoningSickness => Sweep::looped(1, 1.0),
        // The life orb's glows, on the quads `data/client/hud.json` gives them; the turn glow's
        // style 1 adds the combat spikes.
        Vfx::TurnFrame => Sweep::looped(2, 0.5),
        Vfx::DecisionGlow => Sweep::looped(1, 280.0 / 300.0),
        Vfx::CometOrbit => Sweep::looped(1, COMET_ORBIT_HEIGHT / COMET_ORBIT_WIDTH),
        // The end-of-game banner's flare, on a clock in seconds since the banner appeared.
        Vfx::ResultBanner => Sweep::looped(1, 0.36),
        // A picked card's burst, round a card padded as `kit_fx::effects::vfx` pads it.
        Vfx::SelectBurst => {
            let pad = 2.0 * vfx::SELECT_BURST_PAD * 63.0;
            Sweep::once(3, (88.0 + pad) / (63.0 + pad))
        }
        Vfx::GraveyardWisps => {
            let pad = 2.0 * vfx::GRAVEYARD_WISPS_PAD * 63.0;
            Sweep::looped(1, (88.0 + pad) / (63.0 + pad))
        }
        Vfx::StackCopy => {
            let pad = 2.0 * vfx::STACK_COPY_PAD * 63.0;
            Sweep::looped(1, (88.0 + pad) / (63.0 + pad))
        }
        Vfx::ExileCastWisps => {
            let pad = 2.0 * vfx::EXILE_CAST_WISPS_PAD * 63.0;
            Sweep::looped(1, (88.0 + pad) / (63.0 + pad))
        }
    };
    Some(sweep)
}

/// Every kind of `Vfx`, in the order of its discriminant. A new kind fails to compile in
/// `sweep` until it is given a sweep there; add it here as well.
const KINDS: [Vfx; 50] = [
    Vfx::Chevron,
    Vfx::ChevronBlocked,
    Vfx::ShieldDome,
    Vfx::LineRibbon,
    Vfx::LineHead,
    Vfx::Probe,
    Vfx::CounterAdd,
    Vfx::CounterAddNeg,
    Vfx::CounterRemove,
    Vfx::ShieldAdd,
    Vfx::ShieldRemove,
    Vfx::Settle,
    Vfx::HighlightShimmer,
    Vfx::HighlightPop,
    Vfx::MythicArrival,
    Vfx::ManaBirth,
    Vfx::ManaHit,
    Vfx::StackEnter,
    Vfx::StackExit,
    Vfx::MythicStack,
    Vfx::MythicStackOutro,
    Vfx::PtPlump,
    Vfx::BoltBirth,
    Vfx::Bolt,
    Vfx::BoltHit,
    Vfx::Bounce,
    Vfx::LoyaltyUp,
    Vfx::LoyaltyDown,
    Vfx::CombatHit,
    Vfx::Scry,
    Vfx::ScryEnd,
    Vfx::LifeUp,
    Vfx::LifeLoss,
    Vfx::TurnFrame,
    Vfx::DecisionGlow,
    Vfx::Death,
    Vfx::DeathEdge,
    Vfx::ResultBanner,
    Vfx::SelectBurst,
    Vfx::Ambient,
    Vfx::AmbientMote,
    Vfx::Exile,
    Vfx::SummoningSickness,
    Vfx::GraveyardWisps,
    Vfx::CometOrbit,
    Vfx::TransformFlare,
    Vfx::ExileCastWisps,
    Vfx::ChoiceFlash,
    Vfx::StackCopy,
    Vfx::Defeat,
];

/// How far an effect on `KNOWN` may change the table beyond what it did when listed, in levels
/// of 255, so that a different GPU's rounding does not fail the test.
const MARGIN: u8 = 3;

/// The effects that showed the sides of their quads when this test was written, each with the
/// most it then changed the table along a side, in levels of 255. Each is a fault a player can
/// see on a grey table, such as the scry glow's rounded rectangle and the bounce burst's rays cut
/// off square. This list may only shrink: an effect that gets worse by more than `MARGIN` fails,
/// and so does one listed well above the tolerance that now passes, until it is taken off.
const KNOWN: &[(Vfx, u8)] = &[
    (Vfx::LineHead, 7),
    (Vfx::CounterAdd, 42),
    (Vfx::CounterAddNeg, 29),
    (Vfx::CounterRemove, 29),
    (Vfx::ShieldAdd, 35),
    (Vfx::MythicStack, 4),
    (Vfx::Bolt, 7),
    (Vfx::BoltHit, 3),
    (Vfx::Bounce, 57),
    (Vfx::LoyaltyDown, 50),
    (Vfx::CombatHit, 5),
    (Vfx::Scry, 35),
    (Vfx::ScryEnd, 59),
    (Vfx::Death, 34),
];

fn line_style(style: u8) -> LineStyle {
    match style {
        0 => LineStyle::Aim,
        1 => LineStyle::FriendlyTarget,
        2 => LineStyle::HostileTarget,
        3 => LineStyle::Attack,
        4 => LineStyle::Block,
        _ => LineStyle::Source,
    }
}

/// The Enhanced renderer with its bloom turned off, so that a picture shows only what the effect
/// draws. Bloom spreads a glow's light smoothly past whatever drew it, which shows no edge.
fn unbloomed() -> beryl_render::Renderer {
    let mut renderer = enhanced();
    let mut lighting = crate::lighting();
    lighting.enhanced.bloom.strength = 0.0;
    renderer.set_lighting(lighting);
    renderer
}

/// The most `kind` changes the table along each of the closed sides of its quad, in any style at
/// any of the sampled moments, with the style and time of the worst.
fn worst_on_sides(renderer: &mut beryl_render::Renderer, kind: Vfx, sweep: &Sweep) -> Worst {
    let mut worst = Worst::default();
    for style in 0..sweep.styles {
        for step in 0..MOMENTS {
            let fraction = (f32::from(step) + 0.5) / f32::from(MOMENTS);
            // A loop is drawn over its first six seconds, a one-shot over its whole run.
            let time = if sweep.looping {
                fraction * 6.0
            } else {
                fraction
            };
            let params = [time, 1.0, 0.3, sweep.aspect];
            let picture = shade(renderer, (kind, style), sweep.size, params);
            for side in Side::ALL {
                if sweep.open.contains(&side) {
                    continue;
                }
                let change = changed(&picture, sweep.size, |u, v| !side.holds(u, v));
                if change > worst.change {
                    worst = Worst {
                        change,
                        side: Some(side),
                        style,
                        time,
                    };
                }
            }
        }
    }
    worst
}

/// The worst change an effect makes to the table along a side of its quad, and where and when.
#[derive(Default)]
struct Worst {
    change: u8,
    side: Option<Side>,
    style: u8,
    time: f32,
}

#[test]
fn every_effect_leaves_the_sides_of_its_quad_untouched() {
    let mut renderer = unbloomed();
    let mut faults = Vec::new();
    for (code, &kind) in KINDS.iter().enumerate() {
        assert_eq!(kind as usize, code, "`KINDS` lists {kind:?} out of order");
        let Some(sweep) = sweep(kind) else {
            continue;
        };
        let worst = worst_on_sides(&mut renderer, kind, &sweep);
        let known = KNOWN.iter().find(|&&(listed, _)| listed == kind);
        let Worst {
            change,
            side,
            style,
            time,
        } = worst;
        let side = side.map_or_else(String::new, |side| format!(" along its {side:?} side"));
        let at = format!(
            "{kind:?} changes the table by {change} levels{side}, in style {style} at {time:.3}"
        );
        match known {
            None if change > TOLERANCE => faults.push(at),
            Some(&(_, listed)) if change > listed.saturating_add(MARGIN) => {
                faults.push(format!(
                    "{at}, more than the {listed} it is listed with in `KNOWN`"
                ));
            }
            Some(&(_, listed)) if change <= TOLERANCE && listed > TOLERANCE + MARGIN => {
                faults.push(format!(
                    "{kind:?} no longer shows the sides of its quad: take it off `KNOWN`"
                ));
            }
            _ => {}
        }
    }
    assert!(
        faults.is_empty(),
        "these effects show the sides of their quads:\n{}",
        faults.join("\n")
    );
}

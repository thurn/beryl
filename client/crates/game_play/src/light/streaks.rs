//! Draws the streaks of mana and damage that `Lit` holds, as the web stage's `cometOf`
//! (`ui/src/stage/streaks.ts`) shapes them: a bright head on a low arc from its source to its
//! target, with a tail that stretches out of the source, follows, and is drawn in as the head
//! lands. A streak is drawn while its step plays and at no other time.
//!
//! Both ends are read from the scene on each frame, so that a streak to a card in flight lands
//! on it where it is. A mana streak to or from a player uses their pool's anchor. A streak
//! whose source or target has no place on the table is not drawn.
//!
//! The values are `verbs.streak` in `data/client/verbs.json`, the web's `COMET` and
//! `STREAK.ribbon` with its stage pixels in millimetres: the arc rises `bow` of the way between
//! its ends and no more than `rise` of the taller end's height; each pair of streaks after the
//! first two that leave one place for one target together rises `fan` as high again; the tail
//! is `tail` of the way long; the head is `head` of its target's half-width across, from
//! `least` to `most` millimetres, `more` as wide again for each unit past the first up to
//! `units`; and its light is `ribbon` as wide as its head, drawn `halo` times as wide again
//! because the ribbon sprite fades to nothing at its sides where the web's ribbon has a halo
//! round its body.
//!
//! As the web's `streakLight` (`ui/src/stage/flare.ts`) does, a streak also lights what it
//! left, with a glow `orb` times its head's half-width across in its color with a hot middle,
//! which fades as the head goes, and has a hot point at its head `dot` times its head's
//! half-width across. Its body is the ribbon sprite, the same all along, so that the records
//! along it join into one band; the comet sprite drew a bead at each record.
//!
//! As Arena's mana trail does (`vfx_ManaTap_<Color>_Sustain`, recording `3sEoP_s4DQE` at 45:30.95), a streak
//! has a hot core down the middle of its ribbon, and sheds sparks behind its head that drift off
//! and fade. The burst where mana leaves and the flare where it lands are the `mana-birth` and
//! `mana-hit` effects.
//!
//! A bolt from a spell to the permanent it destroys (`Flow::Bolt`) is drawn the same way in the
//! colors of the spell, on Arena's color ramp (`data/client/effects/palette.json`). In the
//! Enhanced tier its head is also a procedural comet (`Vfx::Bolt`), long along its way with a
//! rounded hot front, flickering wisps and sparks behind it, as Arena's projectile is
//! (`VFX_Projectile_Generic_*`, recording `TbrYIs2juCw` at 20:07.75). The flashes where it
//! leaves and lands are the `bolt-birth` and `bolt-hit` effects.

use glam::{Affine3A, Vec2, Vec3, Vec3Swizzles};
use vellum_protocol::protocol::Mana;
use vellum_protocol::script::{Stream, Subject};

use super::{Flow, Lit, StreakRun};
use crate::play::{Reach, Scene};
use kit_base::atlas::Tier;
use kit_base::data::effect::SubjectColors;
use kit_base::data::verbs::Streak;
use kit_base::tokens::color;
use kit_frame::frame::{Band, Draw, FrameBuilder, Vfx, sprites};
use kit_fx::effects::light::quad;
use kit_fx::effects::vfx::unit_hash;

/// How many records draw one streak, evenly along the part of its arc from its tail to its
/// head.
pub const RECORDS: usize = 8;

/// Writes the records of the streaks of mana and damage in `lit` as they are at `now`.
pub fn write(lit: &Lit, now: u64, scene: &Scene<'_>, builder: &mut FrameBuilder<'_>) {
    let tuning = &scene.table().data().verbs.streak;
    let runs = lit.streaks();
    for (index, run) in runs.iter().enumerate() {
        if now < run.over.from || now >= run.over.to {
            continue;
        }
        let energy = run.flow == Flow::Stream(Stream::Energy);
        let (Some(from), Some(target)) = (
            source(run, scene, builder),
            endpoint(run.to, run.flow, scene, builder),
        ) else {
            continue;
        };
        let to = if matches!(run.to, Subject::Player { .. }) {
            Reach {
                half: Vec2::ZERO,
                ..target
            }
        } else {
            target
        };
        let nth = runs[..index]
            .iter()
            .filter(|other| beside(other, run, from, scene, builder))
            .count();
        #[expect(
            clippy::cast_precision_loss,
            reason = "a time inside a step that lasts under a second"
        )]
        let share = (now - run.over.from) as f32 / run.over.duration() as f32;
        let through = run.curve.ease(share);
        // A source rises out of its row toward the middle of the table, the way its controller
        // faces (`Scene::toward`, which is -1 up the screen): the viewer's away from the eye,
        // the opponent's toward it, wherever it lies. A pool faces neither way and rises away,
        // as the web's does (`from.toward || -1` in `cometOf`).
        let faces = match run.from {
            Some(Subject::Player { .. }) | None => 1.0,
            Some(source) => {
                let toward = scene.toward(source);
                if toward == 0.0 { 1.0 } else { -toward }
            }
        };
        let comet = Comet::new(from, to, through, run.amount, nth, faces, tuning);
        let eye = scene.table().camera().eye;
        let tint = match run.flow {
            Flow::Stream(stream) => tint(stream, scene),
            Flow::Bolt => {
                let colors = run
                    .from
                    .map_or(SubjectColors::NONE, |by| scene.subject_colors(by));
                scene.table().data().effects.palette().resolve(colors)
            }
        };
        // The glow where it left, in its color with a hot middle, which fades as its head
        // goes: the web's `flash` glint `orb` times the head's width at the curve's start,
        // at `1.1 * (1 - through)^0.7`.
        let birth = if energy { ENERGY_SOURCE_GLOW } else { 1.0 };
        let orb = 1.1 * birth * (1.0 - through).powf(0.7);
        let source = comet.a;
        // A bolt's source flashes in its own effect, `bolt-birth`. In the Enhanced tier the
        // bolt is its procedural head, which draws its own trail and core, and sparks.
        let bolt = run.flow == Flow::Bolt;
        let own_head = (bolt || energy) && builder.tier() == Tier::Enhanced;
        let orbs = if bolt { 0 } else { 2 };
        for (size, color) in [(tuning.orb, tint), (tuning.orb * 0.5, hot(tint))]
            .into_iter()
            .take(orbs)
        {
            let across = 2.0 * size * comet.wide;
            builder.draw(
                Band::Glows,
                Draw::glow(
                    quad(source, Vec3::X, eye, across, across),
                    fade(color, orb),
                    sprites::DISC,
                    0.0,
                ),
            );
        }
        if own_head {
            write_sparks(&comet, through, (run, tint), eye, builder);
            let half = if energy {
                // Size the effect from the stack item in both directions. Using the badge's
                // width makes the same energy streak almost disappear on its way to the badge.
                from.half.x.max(target.half.x) * ENERGY_HEAD_SHARE
            } else {
                target.half.x
            };
            write_bolt_head(
                &comet,
                through,
                (run, tint),
                (half, eye, BOLT_LIFT * half),
                builder,
            );
            continue;
        }
        write_comet(&comet, through, (run, tint, bolt), (eye, tuning), builder);
    }
}

/// Draws a streak as the web stage's comet: a ribbon of records from its tail to its head, a hot
/// core down its middle, the sparks it sheds and a hot point at its head. A bolt's ribbon, core
/// and point are records of the Baseline tier only (`bolt`), since the Enhanced tier draws its
/// head procedurally.
fn write_comet(
    comet: &Comet,
    through: f32,
    (run, tint, bolt): (&StreakRun, [u8; 4], bool),
    (eye, tuning): (Vec3, &Streak),
    builder: &mut FrameBuilder<'_>,
) {
    // How far apart the records lie along the lit part of the arc; each reaches half way
    // to its neighbours, so that they overlap.
    let length = comet.length();
    let lit = through - comet.back;
    #[expect(clippy::cast_precision_loss, reason = "8 records")]
    let spacing = length * lit / RECORDS as f32;
    for record in 1..=RECORDS {
        #[expect(clippy::cast_precision_loss, reason = "a record's number, under 9")]
        let share = record as f32 / RECORDS as f32;
        let t = comet.back + lit * share;
        let at = comet.at(t);
        let tangent = comet.tangent(t);
        let half = comet.wide * share * share * tuning.ribbon * tuning.halo;
        let long = (2.0 * spacing).max(2.0 * half);
        // The material lights a record from the tail at `head - tail` to the head at
        // `head`, in units of the record's own length, and fades it from the head back. So
        // that the records together fade evenly along the whole streak, each is given the
        // place of the streak's head and the streak's lit length measured in its own
        // length, from its middle at `t`.
        let own = (long / length.max(f32::EPSILON)).max(f32::EPSILON);
        put(
            builder,
            bolt,
            Draw::streak(
                quad(at, tangent, eye, long, 2.0 * half),
                tint,
                sprites::RIBBON,
                (through - t) / own + 0.5,
                lit / own,
            ),
        );
    }
    write_core(
        comet,
        (through, lit, spacing),
        (tint, bolt),
        (eye, tuning),
        builder,
    );
    write_sparks(comet, through, (run, tint), eye, builder);
    // The hot point at its head (the web's dot `5` times the head's width across).
    let across = tuning.dot * comet.wide;
    put(
        builder,
        bolt,
        Draw::glow(
            quad(comet.at(through), Vec3::X, eye, across, across),
            hot(tint),
            sprites::DISC,
            0.0,
        ),
    );
}

/// Draws a streak's hot core, a narrower band near white down the middle of its ribbon, as
/// Arena's trail has (`vfx_ManaTap_<Color>_Sustain`). Its records lie where the ribbon's do.
fn write_core(
    comet: &Comet,
    (through, lit, spacing): (f32, f32, f32),
    (tint, tier_only): ([u8; 4], bool),
    (eye, tuning): (Vec3, &Streak),
    builder: &mut FrameBuilder<'_>,
) {
    let length = comet.length();
    for record in 1..=RECORDS {
        #[expect(clippy::cast_precision_loss, reason = "a record's number, under 9")]
        let share = record as f32 / RECORDS as f32;
        let t = comet.back + lit * share;
        let half = comet.wide * share * share * tuning.ribbon * CORE;
        let long = (2.0 * spacing).max(2.0 * half);
        let own = (long / length.max(f32::EPSILON)).max(f32::EPSILON);
        put(
            builder,
            tier_only,
            Draw::streak(
                quad(comet.at(t), comet.tangent(t), eye, long, 2.0 * half),
                hot(tint),
                sprites::RIBBON,
                (through - t) / own + 0.5,
                lit / own,
            ),
        );
    }
}

/// Draws `draw` in `Band::Glows`, as a record of the active tier only where `tier_only`: the
/// Baseline ribbon of a bolt, which the Enhanced tier draws as its procedural head instead.
fn put(builder: &mut FrameBuilder<'_>, tier_only: bool, draw: Draw) {
    if tier_only {
        builder.draw_tier_only(Band::Glows, draw);
    } else {
        builder.draw(Band::Glows, draw);
    }
}

/// How wide the streak's hot core is, as a share of its ribbon's body.
const CORE: f32 = 0.35;

/// How many sparks a streak sheds along its way.
const SPARKS: u32 = 12;

/// How long a spark lasts, as a share of the streak's way.
const SPARK_LIFE: f32 = 0.4;

/// Draws the sparks a streak sheds behind its head, as Arena's trail does: each is left at its
/// own point along the arc as the head passes, drifts off to one side and slows, and shrinks
/// and fades. Half are the streak's color and half near white. Each spark's place, way and size
/// come from the step's number and its own, so the same streak sheds the same sparks.
fn write_sparks(
    comet: &Comet,
    through: f32,
    (run, tint): (&StreakRun, [u8; 4]),
    eye: Vec3,
    builder: &mut FrameBuilder<'_>,
) {
    for spark in 0..SPARKS {
        let hash = |salt: u32| unit_hash(run.step, spark * 4 + salt);
        #[expect(clippy::cast_precision_loss, reason = "a spark's number, under 13")]
        let left = (spark as f32 + hash(0)) / SPARKS as f32 * 0.9;
        let age = (through - left) / SPARK_LIFE;
        if !(0.0..1.0).contains(&age) {
            continue;
        }
        let angle = hash(1) * std::f32::consts::TAU;
        let way = Vec3::new(angle.cos(), angle.sin(), 0.4 * hash(2));
        let drift = comet.wide * (1.5 + 2.5 * hash(3)) * (1.0 - (1.0 - age) * (1.0 - age));
        let at = comet.at(left) + way * drift;
        let across = comet.wide * 1.4 * (1.0 - 0.6 * age);
        let color = if spark % 2 == 0 { tint } else { hot(tint) };
        builder.draw(
            Band::Glows,
            Draw::glow(
                quad(at, Vec3::X, eye, across, across),
                fade(color, (1.0 - age).powf(1.5)),
                sprites::DISC,
                0.0,
            ),
        );
    }
}

/// How long a bolt's Enhanced head is, as a share of the half-width of what it flies to, and how
/// wide: Arena's is about two thirds of a card long with its trail, and its glow about a quarter
/// of one across
/// (`TbrYIs2juCw` at 20:07.83).
const BOLT_LONG: f32 = 1.3;
const BOLT_WIDE: f32 = 0.55;

/// How far toward the eye a bolt's Enhanced head is drawn, as a share of the half-width of what
/// it flies to: enough that the table's depth cuts none of it.
const BOLT_LIFT: f32 = 0.8;

/// Energy's head is narrower than a removal bolt, and its source glint leaves the badge legible.
const ENERGY_HEAD_SHARE: f32 = 0.7;
const ENERGY_SOURCE_GLOW: f32 = 0.45;

/// Draws the Enhanced head (`Vfx::Bolt`) on a quad facing the camera, oriented along
/// the flight path with its front at the head. The bolt falls from the
/// stack, close to the eye, to the table, so a quad along its way in the table's space would be
/// seen end on, and one lying flat would point askew; and it is drawn `lift` toward the eye, so
/// that the table's depth does not cut the half of it below the head. Its size is a share of
/// the width of what it flies to, and its shader's clock is how far it has flown.
fn write_bolt_head(
    comet: &Comet,
    through: f32,
    (run, tint): (&StreakRun, [u8; 4]),
    (half, eye, lift): (f32, Vec3, f32),
    builder: &mut FrameBuilder<'_>,
) {
    let (long, wide) = (BOLT_LONG * half, BOLT_WIDE * half);
    let at = comet.at(through);
    let sight = (eye - at).normalize_or(Vec3::Z);
    let tangent = comet.tangent(through);
    let along = (tangent - sight * tangent.dot(sight)).normalize_or(Vec3::X);
    if long <= 0.0 {
        return;
    }
    let across = sight.cross(along);
    // The front of the comet lies a fifth of the quad back from its leading edge.
    let middle = at - along * (0.3 * long) + sight * lift;
    let transform = Affine3A::from_cols(
        (along * long).into(),
        (across * wide).into(),
        sight.into(),
        middle.into(),
    );
    builder.draw_tier_only(
        Band::Glows,
        Draw::vfx(
            transform,
            tint,
            Vfx::Bolt,
            [through, 1.0, unit_hash(run.step, 97), wide / long],
        ),
    );
}

/// `tint` most of the way to white, as the hot middle of the web's light (`core` in `TONES`,
/// `ui/src/stage/light.ts`) is.
fn hot([red, green, blue, alpha]: [u8; 4]) -> [u8; 4] {
    let toward = |channel: u8| channel + ((255 - channel) / 8) * 7;
    [toward(red), toward(green), toward(blue), alpha]
}

/// `tint` with its opacity scaled by `by`, from 0 to 1.
fn fade(tint: [u8; 4], by: f32) -> [u8; 4] {
    let [red, green, blue, alpha] = tint;
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "an opacity from 0 to 255"
    )]
    let alpha = (f32::from(alpha) * by.clamp(0.0, 1.0)).round() as u8;
    [red, green, blue, alpha]
}

/// Player HUD sources are points so that streaks from them share one origin.
fn source(run: &StreakRun, scene: &Scene<'_>, builder: &FrameBuilder<'_>) -> Option<Reach> {
    let subject = run.from?;
    let mut reach = endpoint(subject, run.flow, scene, builder)?;
    if matches!(subject, Subject::Player { .. }) {
        reach.half = Vec2::ZERO;
    }
    Some(reach)
}

/// Mana reaches the pool and energy reaches the counter row.
fn endpoint(
    subject: Subject,
    flow: Flow,
    scene: &Scene<'_>,
    builder: &FrameBuilder<'_>,
) -> Option<Reach> {
    match (subject, flow) {
        (Subject::Player { player }, Flow::Stream(Stream::Mana { .. })) => {
            Some(scene.pool_reach(player))
        }
        (Subject::Player { player }, Flow::Stream(Stream::Energy)) => {
            scene.effect_reach(game_table::effect::player_counters(player), 0)
        }
        (subject, _) => Some(scene.light_target(subject, builder)?.reach),
    }
}

/// Whether `other` left one place for `run`'s target together with `run`: at the same time,
/// for the same target, from within a card's half-width of `run`'s source, as the lands of a
/// pile lie.
fn beside(
    other: &StreakRun,
    run: &StreakRun,
    from: Reach,
    scene: &Scene<'_>,
    builder: &FrameBuilder<'_>,
) -> bool {
    other.over.from == run.over.from
        && other.to == run.to
        && source(other, scene, builder).is_some_and(|theirs| {
            theirs.pose.position.xy().distance(from.pose.position.xy()) <= from.half.x
        })
}

/// The tint of a streak of `stream`.
fn tint(stream: Stream, scene: &Scene<'_>) -> [u8; 4] {
    match stream {
        Stream::Damage => color::DAMAGE,
        Stream::Energy => scene
            .table()
            .data()
            .effects
            .palette()
            .resolve(SubjectColors::NONE),
        Stream::Mana { color: mana } => match mana {
            Mana::White => color::STREAK_WHITE,
            Mana::Blue => color::STREAK_BLUE,
            Mana::Black => color::STREAK_BLACK,
            Mana::Red => color::STREAK_RED,
            Mana::Green => color::STREAK_GREEN,
            Mana::Colorless => color::STREAK_COLORLESS,
        },
    }
}

/// The shape of one streak at one time: the arc from `a` to `b` by way of `c`, how far along
/// it its tail is, and half the width of its head, in millimetres.
struct Comet {
    a: Vec3,
    c: Vec3,
    b: Vec3,
    back: f32,
    wide: f32,
}

impl Comet {
    /// The comet from `from` to `to` with its head `through` of the way there, carrying
    /// `amount` units, the `nth` after the first to leave that place for that target together.
    /// It rises to the side of its way that `faces` says: away from the viewer for 1, toward
    /// them for -1.
    fn new(
        from: Reach,
        to: Reach,
        through: f32,
        amount: u32,
        nth: usize,
        faces: f32,
        tuning: &Streak,
    ) -> Self {
        let (a, b) = (from.pose.position, to.pose.position);
        let way = (b - a).xy();
        let far = way.length();
        // Those of a sheaf rise on either side of the way by turns, each pair higher.
        #[expect(clippy::cast_precision_loss, reason = "a few streaks at once")]
        let pair = (nth / 2) as f32;
        let sheaf = if nth % 2 == 1 { -1.0 } else { 1.0 } * (1.0 + tuning.fan * pair);
        let high = from.half.y.max(to.half.y);
        let rise = (tuning.bow * far).min(tuning.rise * 2.0 * high) * sheaf;
        // The side of the way `faces` says, as the web's `side` picks it: the way's left turned
        // by the sign of how far it goes across the screen, and for a way straight up or down
        // the screen, its left for a source that faces away and its right for one that faces
        // the viewer.
        let across = if way.x == 0.0 { 1.0 } else { way.x.signum() };
        let side = way.perp().normalize_or(Vec2::X) * across * faces;
        let c = (a + b) * 0.5 + (side * rise).extend(0.0);
        let units = f32::from(u16::try_from(amount.max(1)).unwrap_or(u16::MAX)).min(tuning.units);
        let wide = (tuning.head * to.half.x).clamp(tuning.least, tuning.most)
            * (1.0 + tuning.more * (units - 1.0));
        // The tail is drawn in as the head comes to land.
        let back = (through - tuning.tail * (1.0 - through.powi(3))).max(0.0);
        Self {
            a,
            c,
            b,
            back,
            wide,
        }
    }

    /// The point `t` of the way along the arc.
    fn at(&self, t: f32) -> Vec3 {
        let u = 1.0 - t;
        self.a * (u * u) + self.c * (2.0 * u * t) + self.b * (t * t)
    }

    /// The way the arc runs at `t`.
    fn tangent(&self, t: f32) -> Vec3 {
        let along = (self.c - self.a) * (2.0 * (1.0 - t)) + (self.b - self.c) * (2.0 * t);
        along.normalize_or(Vec3::X)
    }

    /// The arc's length, near enough: its chord and control polygon averaged.
    fn length(&self) -> f32 {
        let chord = self.a.distance(self.b);
        let polygon = self.a.distance(self.c) + self.c.distance(self.b);
        f32::midpoint(chord, polygon)
    }
}

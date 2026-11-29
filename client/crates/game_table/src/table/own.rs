//! The marks a permanent's own record calls for, drawn as quads over its card
//! (docs/beryl-3d.md, "Objects and placement": marks are separate quads). They say what the
//! record says, so they need no span and no step: each is drawn while the record the table
//! draws the card from says so, and changes as the step that carries a new record begins.
//!
//! - Summoning sickness: slate mist orbits over the art while the creature is on the battlefield.
//! - A token: a coin at the bottom left, where the web's `.card-counters` row puts its label.
//! - A permanent its owner does not control gets no mark. MTG Arena draws none: a Coveted Jewel
//!   the player has taken shows nothing when tapped and only the pale "playable" outline the
//!   player's lands also show when it may be used (`0VsYGs88NXA` at 29:20 and 30:32).
//! - A card the hand shows from its owner's graveyard wears rising violet wisps in Enhanced
//!   and two soft halos in Baseline. The mark follows the card from the pile to the fan.
//! - A mythic rare spell on the stack: in the Enhanced tier, a looping aura in the spell's colors
//!   round the card (`Vfx::MythicStack`), which bursts (`Vfx::MythicStackOutro`) as the spell
//!   leaves the stack, as MTG Arena's `VFX_Stack_Mythic_Tier2` does (`9-iWvWANENU` at 28:46,
//!   `0VsYGs88NXA` at 1:11:36). The Baseline tier draws two breathing halos in its colors.
//! - An attacker: a wedge along the edge facing the defender. It turns gold as the creature
//!   becomes blocked (Arena, `IEXcjBn3BXk` at 22:23). In the Enhanced tier, this is drawn as a
//!   procedural plasma chevron (crimson-orange unblocked, solar-gold when blocked) with looping
//!   ember sparks.
//! - A blocker: a gold crescent a little past the edge facing the attacker, opening toward the
//!   card. In the Enhanced tier, this is drawn as a procedural golden crescent of light and smoke.
//!
//! The wedge and the crescent fade in over `fade_ms` from the frame the record first says the
//! creature fights. The wedge starts a little large and settles over `pop_ms`, and the crescent
//! opens from `opens_from` of its size over `open_ms`, as in `fighterLight`. The web keeps
//! these times in its code rather than in `data/ui-conventions.json`, so they are under `own`
//! in `data/client/own.json` with the sizes and offsets, which are shares of a card.

use std::cell::Cell;
use std::f32::consts::{PI, TAU};

use beryl_protocol::protocol::{Combat, ObjectView, Side, ZoneName};
use glam::{Affine3A, Quat, Vec2, Vec3};

use super::Look;
use kit_base::atlas::Tier;
use kit_base::data::light::Own;
use kit_base::tokens::color;
use kit_frame::frame::vfx::{EXILE_CAST_WISPS_PAD, GRAVEYARD_WISPS_PAD, STACK_COPY_PAD};
use kit_frame::frame::{Band, Draw, FrameBuilder, PaintBand, Sprite, Vfx, sprites};
use kit_fx::effects::edge::{Edge, past_edge, with_opacity, write_away_halo, write_halo};
use kit_fx::effects::vfx::{
    FighterKind, FighterVfx, StateLoop, loop_time_s, unit_hash, write_fighter, write_state_loop,
};

/// How a creature fights, as its record says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Fighting {
    #[default]
    No,
    Attacks {
        blocked: bool,
    },
    Blocks,
}

impl Fighting {
    fn of(record: &ObjectView) -> Self {
        match record.combat {
            Some(Combat::Attacking { blocked, .. }) => Self::Attacks { blocked },
            Some(Combat::Blocking { .. }) => Self::Blocks,
            None => Self::No,
        }
    }

    fn same_role(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::No, Self::No)
                | (Self::Attacks { .. }, Self::Attacks { .. })
                | (Self::Blocks, Self::Blocks)
        )
    }
}

/// For each slot, how its creature fought in the last frame that drew it and since when, in
/// nanoseconds since the client started. Drawing reads the table without changing it, so the
/// times are kept in cells. They are bookkeeping, not what the table shows, so two tables are
/// equal whatever their times.
#[derive(Clone, Debug)]
pub(super) struct Fights(Vec<Cell<(Fighting, u64)>>);

impl Fights {
    /// Room for `slots` slots, so that no frame allocates.
    pub(super) fn with_capacity(slots: usize) -> Self {
        Self(vec![Cell::new((Fighting::No, 0)); slots])
    }

    /// Since when the creature in `slot` has fought as `fighting`, noting `now` if it did not
    /// in the frame before. Transitions between unblocked and blocked attacking keep the original
    /// attack start time so the chevron does not replay its pop animation. A slot past the room
    /// reserved is taken to have just begun.
    fn since(&self, slot: usize, fighting: Fighting, now: u64) -> u64 {
        let Some(cell) = self.0.get(slot) else {
            return now;
        };
        let (was, since) = cell.get();
        if was.same_role(fighting) {
            if was != fighting {
                cell.set((fighting, since));
            }
            return since;
        }
        cell.set((fighting, now));
        now
    }

    /// The slot holds no creature drawn in this frame.
    pub(super) fn forget(&self, slot: usize) {
        if let Some(cell) = self.0.get(slot) {
            cell.set((Fighting::No, 0));
        }
    }
}

impl PartialEq for Fights {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// What a mythic rare card wears for being on the stack, or for leaving it.
#[derive(Clone, Copy, Debug)]
pub(super) struct StackAura {
    /// The card is a mythic rare.
    pub(super) mythic: bool,
    /// The card is on the stack (`Table::toward_stack`).
    pub(super) on_stack: bool,
    /// How long ago, in nanoseconds, a step of the script now playing began to carry the card
    /// off the stack, if one has.
    pub(super) left_stack: Option<u64>,
    /// The spell's colors on Arena's color ramp (`"subject_colors"`).
    pub(super) tint: [u8; 4],
}

/// Writes what `record`, the card in `slot` drawn as `look`, wears for the zone it is in: a
/// permanent's marks (`write`), the mark of a card the hand shows from its graveyard, and the
/// aura of a mythic rare spell on the stack or the burst it leaves as it goes.
pub(super) fn write_any(
    (slot, record, show_sickness, mythic): (usize, &ObjectView, bool, StackAura),
    (look, own): (&Look, &Own),
    fights: &Fights,
    (now, band): (u64, PaintBand),
    builder: &mut FrameBuilder,
) {
    if record.zone == ZoneName::Battlefield {
        write(
            (slot, record, show_sickness),
            (look, own),
            fights,
            (now, band),
            builder,
        );
    } else {
        fights.forget(slot);
        if record.zone == ZoneName::Exile
            && record.castable_from_exile
            && record.name.is_some()
            && look.pose.turn <= 0.5
        {
            from_exile(slot, (look, own), (now, band), builder);
        }
        if super::place::in_hand_fan(record) {
            from_graveyard(slot, (look, own), (now, band), builder);
        }
    }
    if record.token && mythic.on_stack {
        stack_copy(slot, (look, own), (now, band), builder);
    }
    if mythic.mythic {
        mythic_stack(slot, mythic, (look, own), (now, band), builder);
    }
}

/// Rings a copied spell while it is on the stack, following its current pose.
fn stack_copy(
    slot: usize,
    (look, own): (&Look, &Own),
    (now, band): (u64, PaintBand),
    builder: &mut FrameBuilder,
) {
    let opacity = look.pose.opacity.clamp(0.0, 1.0);
    let pose = look.pose.upward();
    let glows = band.records(Band::Glows);
    let reduced_motion = builder.reduced_motion();
    if builder.tier() == Tier::Enhanced {
        let card = builder.card();
        let size = card + Vec2::splat(2.0 * STACK_COPY_PAD * card.x);
        let transform = pose
            * Affine3A::from_scale_rotation_translation(
                size.extend(1.0),
                Quat::IDENTITY,
                Vec3::Z * own.lift,
            );
        write_state_loop(
            builder,
            transform,
            &StateLoop {
                kind: Vfx::StackCopy,
                band: glows,
                seed: unit_hash(slot, 0),
                now,
                aspect: size.y / size.x,
                tint: [u8::MAX; 4],
                opacity,
                reduced_motion,
            },
        );
    }
}

/// Writes the aura round a mythic rare spell on the stack, or the burst it leaves for
/// `own.mythic_stack.outro_ms` once a step begins to carry it away. The burst is drawn on the
/// card as it goes and as clear as the card is, so a spell that fades into its graveyard sooner
/// takes its burst with it.
fn mythic_stack(
    slot: usize,
    mythic: StackAura,
    (look, own): (&Look, &Own),
    (now, band): (u64, PaintBand),
    builder: &mut FrameBuilder,
) {
    let opacity = look.pose.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    let tuning = &own.mythic_stack;
    let card = builder.card();
    let glows = band.records(Band::Glows);
    let seed = unit_hash(slot, 7);
    let place = |pad: f32| {
        let size = card + Vec2::splat(2.0 * pad * card.x);
        let transform = look.pose.upward()
            * Affine3A::from_scale_rotation_translation(
                size.extend(1.0),
                Quat::IDENTITY,
                Vec3::Z * own.lift,
            );
        (transform, size.y / size.x.max(f32::EPSILON))
    };
    if mythic.on_stack {
        if builder.tier() == Tier::Enhanced {
            let (transform, aspect) = place(tuning.pad);
            let fx = StateLoop {
                kind: Vfx::MythicStack,
                band: glows,
                seed,
                now,
                aspect,
                tint: mythic.tint,
                opacity,
                // The client has no reduced-motion setting yet, as for the eligible highlight.
                reduced_motion: false,
            };
            write_state_loop(builder, transform, &fx);
        } else {
            let inner = mix_white(mythic.tint, tuning.halo_core);
            let place = (look.pose.upward(), own.lift);
            write_halo(
                builder,
                &tuning.halo,
                [mythic.tint, inner],
                place,
                (now, glows, opacity),
            );
        }
        return;
    }
    let Some(ago) = mythic.left_stack else {
        return;
    };
    #[expect(
        clippy::cast_precision_loss,
        reason = "an age in nanoseconds; a second fits an f32's precision well enough"
    )]
    let progress = ago as f32 / (tuning.outro_ms * 1e6);
    if progress >= 1.0 || builder.tier() != Tier::Enhanced {
        return;
    }
    let (transform, aspect) = place(tuning.outro_pad);
    let draw = Draw::vfx(
        transform,
        mythic.tint,
        Vfx::MythicStackOutro,
        [progress, opacity, seed, aspect],
    );
    builder.draw(glows, draw);
}

/// `tint` moved a share `by` of the way to white, keeping its alpha.
fn mix_white(tint: [u8; 4], by: f32) -> [u8; 4] {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a mix of two bytes stays within a byte"
    )]
    let mix = |c: u8| (f32::from(c) + f32::from(u8::MAX - c) * by).round() as u8;
    [mix(tint[0]), mix(tint[1]), mix(tint[2]), tint[3]]
}

/// Writes the marks of `record`, the permanent in `slot` drawn as `look`, at `now`.
fn write(
    (slot, record, show_sickness): (usize, &ObjectView, bool),
    (look, own): (&Look, &Own),
    fights: &Fights,
    (now, band): (u64, PaintBand),
    builder: &mut FrameBuilder,
) {
    let fighting = Fighting::of(record);
    let since = fights.since(slot, fighting, now);
    if look.pose.opacity <= 0.0 {
        return;
    }
    let card = builder.card();
    let mut marks = Marks::on(look, own, band, builder);
    // The effect begins when a resolving creature reaches its battlefield slot.
    if show_sickness {
        marks.sickness(slot, now, card);
    }
    if record.token {
        let size = Vec2::splat(own.coin.size * card.x);
        marks.icon(sprites::COIN, own.coin.at * card, size, color::COIN);
    }
    if fighting != Fighting::No {
        #[expect(
            clippy::cast_precision_loss,
            reason = "an age in nanoseconds; a few seconds fit an f32's precision well enough"
        )]
        let age = now.saturating_sub(since) as f32 / 1e6;
        #[expect(
            clippy::cast_precision_loss,
            reason = "wrapped animation clock in seconds fits an f32's precision"
        )]
        let time_s = (now % 1_000_000_000_000) as f32 / 1e9;
        let edge = Edge::toward(look.pose.rotation, defending(record.controller), card);
        marks.fight(slot, fighting, &edge, age, time_s);
    }
}

/// Rings a graveyard card with wisps or a halo, using its current pose so the mark
/// follows it as it moves into the hand fan.
fn from_graveyard(
    slot: usize,
    (look, own): (&Look, &Own),
    (now, band): (u64, PaintBand),
    builder: &mut FrameBuilder,
) {
    let opacity = look.pose.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    let pose = look.pose.upward();
    let glows = band.records(Band::Glows);
    let reduced_motion = builder.reduced_motion();
    if builder.tier() == Tier::Enhanced {
        let card = builder.card();
        let size = card + Vec2::splat(2.0 * GRAVEYARD_WISPS_PAD * card.x);
        let transform = pose
            * Affine3A::from_scale_rotation_translation(
                size.extend(1.0),
                Quat::IDENTITY,
                Vec3::Z * own.lift,
            );
        write_state_loop(
            builder,
            transform,
            &StateLoop {
                kind: Vfx::GraveyardWisps,
                band: glows,
                seed: unit_hash(slot, 0),
                now,
                aspect: size.y / size.x,
                tint: [u8::MAX; 4],
                opacity,
                reduced_motion,
            },
        );
    } else {
        let clock = if reduced_motion { 0 } else { now };
        write_away_halo(
            builder,
            &own.away,
            (pose, own.lift),
            (clock, glows, opacity),
        );
    }
}

/// Marks a visible card while its record permits casting it from exile.
fn from_exile(
    slot: usize,
    (look, own): (&Look, &Own),
    (now, band): (u64, PaintBand),
    builder: &mut FrameBuilder,
) {
    let opacity = look.pose.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 {
        return;
    }
    let pose = look.pose.upward();
    let glows = band.records(Band::Glows);
    let reduced_motion = builder.reduced_motion();
    if builder.tier() == Tier::Enhanced {
        let card = builder.card();
        let size = card + Vec2::splat(2.0 * EXILE_CAST_WISPS_PAD * card.x);
        let transform = pose
            * Affine3A::from_scale_rotation_translation(
                size.extend(1.0),
                Quat::IDENTITY,
                Vec3::Z * own.lift,
            );
        write_state_loop(
            builder,
            transform,
            &StateLoop {
                kind: Vfx::ExileCastWisps,
                band: glows,
                seed: unit_hash(slot, 3),
                now,
                aspect: size.y / size.x,
                tint: [u8::MAX; 4],
                opacity,
                reduced_motion,
            },
        );
    } else {
        let clock = if reduced_motion { 0 } else { now };
        write_away_halo(
            builder,
            &own.away,
            (pose, own.lift),
            (clock, glows, opacity),
        );
    }
}

/// Writes the marks on one card: quads in the card's own space, lying just above its upper
/// side whether its face is up or down, in the band of marks on cards on the table or on cards
/// above it, as clear as the card is.
struct Marks<'b, 'f> {
    own: &'b Own,
    card: Affine3A,
    band: Band,
    glow_band: Band,
    particle_band: Band,
    opacity: f32,
    builder: &'b mut FrameBuilder<'f>,
}

impl<'b, 'f> Marks<'b, 'f> {
    fn on(look: &Look, own: &'b Own, band: PaintBand, builder: &'b mut FrameBuilder<'f>) -> Self {
        let pose = look.pose;
        Self {
            own,
            card: pose.upward(),
            band: band.records(Band::TableMarks),
            glow_band: band.records(Band::Glows),
            particle_band: band.records(Band::Particles),
            opacity: pose.opacity.clamp(0.0, 1.0),
            builder,
        }
    }

    /// The quad `size` large with its middle at `at`, turned by `turn` about the card's normal.
    fn place(&self, at: Vec2, size: Vec2, turn: f32) -> Affine3A {
        self.card
            * Affine3A::from_scale_rotation_translation(
                size.extend(1.0),
                Quat::from_rotation_z(turn),
                at.extend(self.own.lift),
            )
    }

    /// The quad `size` large with its middle `out` past the middle of `edge`, turned by `turn`
    /// about the card's normal.
    fn past(&self, edge: &Edge, out: f32, size: Vec2, turn: f32) -> Affine3A {
        past_edge(self.card, self.own.lift, edge, out, size, turn)
    }

    fn sickness(&mut self, slot: usize, now: u64, card: Vec2) {
        let seed = unit_hash(slot, 11);
        let tuning = self.own.sickness;
        let at = tuning.at * card;
        if self.builder.tier() == Tier::Enhanced {
            let size = Vec2::splat(tuning.enhanced_size * card.x);
            let fx = StateLoop {
                kind: Vfx::SummoningSickness,
                band: self.band,
                seed,
                now,
                aspect: 1.0,
                tint: color::SICKNESS,
                opacity: self.opacity,
                reduced_motion: false,
            };
            write_state_loop(self.builder, self.place(at, size, 0.0), &fx);
        } else {
            // The oval makes rotation visible and limits blended area on crowded boards.
            let angle = -TAU * (loop_time_s(now) / tuning.period_s + seed);
            let draw = Draw::icon(
                self.place(at, tuning.baseline_size * card.x, angle),
                with_opacity(color::SICKNESS, self.opacity * tuning.baseline_opacity),
                sprites::RING,
            );
            self.builder.draw_tier_only(self.band, draw);
            self.builder.animate_ambient();
        }
    }

    fn icon(&mut self, sprite: Sprite, at: Vec2, size: Vec2, tint: [u8; 4]) {
        let draw = Draw::icon(
            self.place(at, size, 0.0),
            with_opacity(tint, self.opacity),
            sprite,
        );
        self.builder.draw(self.band, draw);
    }

    /// The wedge of an attacker or the crescent of a blocker on `edge`, `age` milliseconds
    /// after its record first said it fights. A block changes the attacker's color without
    /// replaying its entrance. Baseline draws the lightweight atlas sprites; Enhanced draws the
    /// procedural plasma chevron or golden crescent shield in `Band::Glows` (for bloom) plus
    /// looping ember sparks in `Band::Particles`.
    fn fight(&mut self, slot: usize, fighting: Fighting, edge: &Edge, age: f32, time_s: f32) {
        let fade = (age / self.own.fade_ms).clamp(0.0, 1.0);
        let turn = edge.axis.y.atan2(edge.axis.x) - PI / 2.0;
        if self.builder.tier() == Tier::Enhanced {
            self.fight_enhanced(slot, fighting, edge, (age, time_s, fade, turn));
            return;
        }
        if let Fighting::Attacks { blocked } = fighting {
            let pop = (-age / self.own.wedge.pop_ms).exp();
            let card_width = self.builder.card().x;
            let length = self.own.wedge.chevron * card_width * (1.0 + self.own.wedge.pop.y * pop);
            let size = sprites::wedge_size(
                edge.across * (1.0 + self.own.wedge.pop.x * pop),
                length,
                card_width,
            ) * self.own.wedge.scale;
            // Scale the halo as well as the wedge so it leaves room for the opposing crescent.
            let transform = self.past(edge, length * self.own.wedge.scale.y / 2.0, size, turn);
            let (glow, core) = if blocked {
                (color::BLOCK_LINE, color::BLOCK_LINE_CORE)
            } else {
                (color::WEDGE, color::WEDGE_HOT)
            };
            for (sprite, tint) in [(sprites::WEDGE, glow), (sprites::WEDGE_HOT, core)] {
                let tint = with_opacity(tint, fade * self.opacity);
                self.builder
                    .draw(self.band, Draw::glow(transform, tint, sprite, 0.0));
            }
            return;
        }
        let t = (age / self.own.crescent.open_ms).clamp(0.0, 1.0);
        let open = self.own.crescent.opens_from
            + (1.0 - self.own.crescent.opens_from) * (1.0 - (1.0 - t).powi(3));
        let card_width = self.builder.card().x;
        let size = self.own.crescent.size * Vec2::new(edge.across, card_width) * open;
        let out = self.own.crescent.gap * card_width;
        // The sprite opens along +x. Turn its opening back toward the blocker.
        let draw = Draw::glow(
            self.past(edge, out, Vec2::new(size.y, size.x), turn - PI / 2.0),
            with_opacity(color::CRESCENT, fade * self.opacity),
            sprites::CRESCENT,
            0.0,
        );
        self.builder.draw(self.band, draw);
    }

    /// Enhanced-tier procedural attacker chevron (unblocked crimson-ember / blocked solar-gold)
    /// and blocker golden crescent shield, plus deterministic ember sparks.
    fn fight_enhanced(
        &mut self,
        slot: usize,
        fighting: Fighting,
        edge: &Edge,
        (age, time_s, fade, turn): (f32, f32, f32, f32),
    ) {
        let kind = match fighting {
            Fighting::Attacks { blocked } => FighterKind::Attacker { blocked },
            Fighting::Blocks => FighterKind::Blocker,
            Fighting::No => return,
        };
        let card = self.card;
        let lift = self.own.lift;
        let fx = FighterVfx {
            slot,
            kind,
            glow_band: self.glow_band,
            particle_band: self.particle_band,
            across: edge.across,
            age_ms: age,
            time_s,
            opacity: fade * self.opacity,
        };
        write_fighter(self.builder, self.own, &fx, |out, size| {
            past_edge(card, lift, edge, out, size, turn)
        });
    }
}

/// The way across the table, in the table's space, that a creature controlled by `controller`
/// faces as it fights: an attacker toward the players it attacks, and a blocker toward the
/// attacker it blocks, so both toward their controller's opponent. The viewer sits at -y.
fn defending(controller: Side) -> Vec2 {
    match controller {
        Side::You => Vec2::Y,
        Side::Opponent => -Vec2::Y,
    }
}

//! Prepared life totals, mana pools and changes to life.

use glam::Vec2;
use vellum_protocol::prompt::Click;
use vellum_protocol::protocol::{ManaPool, NamedCounter, Side};
use vellum_protocol::script::Subject;

use game_table::profiles::Profile;
use game_table::table::{HALF_LIFE, HudAnchor, Table};
use game_table::words::Words;
use kit_base::data::effect::NumberOrigin;
use kit_base::data::profiles::{Life, LifeChange, LifeText};
use kit_base::tokens::{color, size, type_style};
use kit_fx::effects::{self, EffectRun, NumberLook};
use kit_scene::{Context, Feature, StateUpdate};
use kit_ui::element::{Element, FloatId, floats};
use kit_ui::input::Tier;
use kit_ui::layout::{FloatLook, Layer};
use std::convert::Infallible;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

pub use game_play::hud::counts::{Count, CountChange, Counts, PlayerCounts, index};

use crate::art::orb;

mod backdrop;
mod counters;
pub mod players;
mod view;
pub use view::life_side;
use view::{change_text, life_change, life_total, pool_text};

/// How a life total is sized to stay inside its orb core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LifeLook {
    pub style: LifeText,
    /// Maximum width of the life text in logical points, stored as `f32::to_bits`.
    max_width: u32,
    /// Minimum type size when shrinking to fit in logical points, stored as `f32::to_bits`.
    fit_least: u32,
    /// Maximum width of a floating mana pool before wrapping, stored as `f32::to_bits`.
    pool_max_width: u32,
}

impl LifeLook {
    /// Derives the life total's text style and orb-fitting bounds from `profile`.
    #[must_use]
    pub fn from_profile(profile: Profile<'_>) -> Self {
        let data = profile.data();
        let max_width = (size::ORB_WIDTH - 2.0 * size::ORB_BEZEL) * data.play.life.orb_scale;
        let fit_least = data.checks.text_points.unwrap_or(0.0);
        let pool_max_width = data
            .table
            .banded
            .and_then(|banded| banded.pool_width)
            .unwrap_or(size::FLOATING_MANA_WIDTH);
        Self {
            style: data.play.life.text,
            max_width: max_width.to_bits(),
            fit_least: fit_least.to_bits(),
            pool_max_width: pool_max_width.to_bits(),
        }
    }

    pub(super) fn max_width(self) -> f32 {
        f32::from_bits(self.max_width)
    }

    pub(super) fn fit_least(self) -> f32 {
        f32::from_bits(self.fit_least)
    }

    pub(super) fn pool_max_width_bits(self) -> u32 {
        self.pool_max_width
    }
}

/// What one player's floats show now, so that a float is shown again only when it changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Shown {
    /// The total, whether a press on it picks the player, whether it lets the pointer
    /// through (`CountFloats::passes`), and how it fits inside its orb.
    life: Option<(i64, bool, bool, LifeLook)>,
    pool: Option<(ManaPool, u32)>,
    counters: Option<u64>,
    change: Option<i64>,
}

/// The floats that show `Counts`, and what each shows now.
#[derive(Debug, Default)]
pub struct CountFloats {
    shown: [Shown; floats::SIDES],
    /// Whether a life total no prompt can pick lets the pointer through to what lies under it:
    /// on the game screen, where the phone's hand stands behind it, but not on the manual
    /// table, whose commands act on the total under the pointer.
    passes: bool,

    /// Whether each player's unspent mana is shown: not on the manual table, whose own row of
    /// mana and counters stands there (`manual::pools`).
    pools: bool,
    /// How many characters each prepared life change has once formatted, so that a frame that
    /// places a change reads its width without formatting it again.
    change_widths: Vec<(i64, usize)>,

    /// The values collected when preparing each player's floats. Keep the buffers so that
    /// preparing the next group of script steps can reuse their capacity.
    upcoming: [Upcoming; floats::SIDES],
}

#[derive(Debug, Default)]
struct Upcoming {
    lives: Vec<i64>,
    changes: Vec<i64>,
    pools: Vec<ManaPool>,
    rows: Vec<Rc<[NamedCounter<i64>]>>,
}

/// Selects a player as the target of the open prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    Target(Side),
}

/// What one life total, life change or mana pool shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Total(Side, i64, bool, bool, LifeLook),
    Change(Side, i64),
    Pool(ManaPool, u32),
}

/// The data needed to build one life total, life change or mana pool.
#[derive(Clone, Copy)]
pub struct Inputs<'a> {
    kind: Kind,
    /// Turns the messages of a change into text.
    words: &'a Words,
}

impl Feature for CountFloats {
    const SOURCE: &'static str = file!();

    type State = Self;
    type Message = Message;
    type Inputs<'a> = Inputs<'a>;
    type ViewKey = Kind;
    type Command = Click;
    type Request = Infallible;

    fn update(
        _: &mut Self,
        message: &Message,
        context: &mut Context<'_, Click, Infallible>,
    ) -> bool {
        let Message::Target(player) = *message;
        context.command(Click::On {
            on: Subject::Player { player },
        });
        false
    }

    fn view_key(_: &Self, input: &Inputs<'_>) -> Kind {
        input.kind
    }

    fn view(_: &Self, input: Inputs<'_>) -> Element {
        Self::build(input.kind, input.words)
    }
}

impl super::FloatFeature for CountFloats {
    fn floats() -> impl Iterator<Item = FloatId> {
        floats::LIFE
            .into_iter()
            .chain(floats::LIFE_CHANGE)
            .chain(floats::POOL)
            .chain(floats::PLAYER_COUNTERS)
    }
}

/// Prepares all totals and pools that playback can show.
pub struct Prepare<'a, Coming> {
    pub layer: &'a mut Layer,
    pub counts: &'a Counts,
    pub coming: Coming,
    pub targets: [bool; floats::SIDES],
    pub look: LifeLook,
    pub passes: bool,
    pub pools: bool,
    pub words: &'a Words,
}

impl<'a, Coming> StateUpdate<CountFloats> for Prepare<'_, Coming>
where
    Coming: Iterator<Item = (&'a [CountChange], &'a Counts)>,
{
    type Output = ();

    fn apply(self, state: &mut CountFloats) -> (bool, ()) {
        state.passes = self.passes;
        state.pools = self.pools;
        state.prepare(
            self.layer,
            self.counts,
            self.coming,
            (self.targets, self.look),
            self.words,
        );
        (false, ())
    }
}

/// Samples prepared totals and pools for one playback frame.
pub struct Draw<'a> {
    pub layer: &'a mut Layer,
    pub counts: &'a Counts,
    pub effects: &'a [EffectRun],
    pub now: u64,
    pub table: &'a Table,
    pub tier: Tier,
    pub visible: bool,
    pub targets: [bool; floats::SIDES],
    pub dimmed: bool,
    /// How dark each seat's orb has gone for losing the game
    /// (`avatar_glow::defeat_levels`): its total dims with it.
    pub defeated: [f32; 2],
    pub words: &'a Words,
}

impl StateUpdate<CountFloats> for Draw<'_> {
    type Output = ();

    fn apply(self, state: &mut CountFloats) -> (bool, ()) {
        state.write(
            self.layer,
            self.counts,
            self.effects,
            self.now,
            (self.table, self.tier, self.words),
            (self.visible, self.targets, self.dimmed, self.defeated),
        );
        (false, ())
    }
}

impl CountFloats {
    /// The element that shows `kind`.
    fn build(kind: Kind, words: &Words) -> Element {
        match kind {
            Kind::Total(side, life, target, passes, look) => {
                life_total(side, life, (target, passes, look))
            }
            Kind::Change(side, by) => life_change(side, by, words),
            Kind::Pool(pool, max_width) => pool_text(pool, f32::from_bits(max_width)),
        }
    }

    /// Anchors the float of `side`'s life change `by`, which `number` samples, beside the orb.
    fn place_change(
        &self,
        layer: &mut Layer,
        side: Side,
        (table, by, incoming): (&Table, i64, bool),
        (number, tint, offset): (NumberLook, Option<[u8; 4]>, Vec2),
    ) {
        let at = index(side);
        let life_style = table.layout().play.life;
        let life_size = layer
            .float_size(floats::LIFE[at])
            .unwrap_or(Vec2::new(0.0, 2.0 * HALF_LIFE));
        let title_height = (type_style::TITLE.size * type_style::TITLE.line_height).ceil();
        let change_size = layer
            .float_size(floats::LIFE_CHANGE[at])
            .unwrap_or(Vec2::new(0.0, title_height));
        let mut number = number;
        // A total of `around_total` profiles shows a gain above it. Where the band between the
        // total and the top of the window's safe area cannot hold the gain at the top of its
        // rise, as under a phone's status bar, the gain floats down from below the total
        // instead, away from the edge, as `away_from_edge` profiles float every change. The
        // choice is made for the whole rise, so the number never jumps sides mid-flight.
        if life_style.change == LifeChange::AroundTotal && number.origin == NumberOrigin::Above {
            let half_life = HALF_LIFE.max(life_size.y / 2.0);
            let rise = table.data().verbs.count.drift.abs();
            let highest = table.life_centre(side).y - half_life - change_size.y - rise;
            if highest < table.camera().window.safe_area.top {
                number.origin = NumberOrigin::Below;
                number.drift = -number.drift;
            }
        }
        let (align, drift) = change_placement(
            number,
            (self.change_width(by), side),
            life_style,
            table.data().verbs.count.drift,
            (life_size, change_size),
        );
        let mut total_offset = offset + drift;
        // On a short desktop window, or on a phone, the opponent's orb sits near the top edge,
        // so an upward life-gain drift can push the float above the window, or into the band at
        // its top that the status bar, the camera cutout or a laptop's notch covers. The float
        // stops at the top of the window's safe area.
        if matches!(
            life_style.change,
            LifeChange::BesideOrb | LifeChange::AroundTotal
        ) {
            let safe_top = table.camera().window.safe_area.top;
            total_offset.y = total_offset
                .y
                .max(align.y * change_size.y - table.life_centre(side).y + safe_top);
        }
        // While it shows one, the opponent's incoming combat damage badge stands on the rim of their orb at the top of
        // the window, moved down by the safe area, and a change floating to the side of their
        // total, as `away_from_edge` and `beside_orb` profiles do, would overlap it. Such a change
        // stands under the badge instead.
        if side != Side::YOU && incoming && number.origin != NumberOrigin::Above {
            let badge = players::incoming_bottom(
                side,
                table.profile(),
                (
                    table.camera().window.safe_area.top,
                    table.life_centre(side).y,
                    table.data().hud.incoming.line,
                ),
            );
            total_offset.y = total_offset
                .y
                .max(align.y * change_size.y - table.life_centre(side).y + badge);
            // A scry's pill ("opponent's pill", `notices`) stands under the opponent's orb in the
            // same column, and a change that appears while it is up would be drawn through its
            // words. The change starts below the pill while it shows.
            if let Some(pill) = layer.float_rect(floats::SCRY_PILL[at]) {
                total_offset.y = total_offset.y.max(
                    align.y * change_size.y - table.life_centre(side).y + pill.y + pill.height,
                );
            }
        }
        layer.anchor_float(
            floats::LIFE_CHANGE[at],
            HudAnchor::Life(side).at(Vec2::ZERO, align, total_offset),
            FloatLook {
                opacity: number.opacity,
                tint,
                ..FloatLook::default()
            },
        );
    }

    /// The characters of the prepared life change `by`, sign included, which `prepare`
    /// counted in its formatted text. A change that was not prepared counts as narrow.
    fn change_width(&self, by: i64) -> usize {
        (self.change_widths.iter())
            .find_map(|&(known, width)| (known == by).then_some(width))
            .unwrap_or(0)
    }

    /// Lays out ahead, in `layer`, each life total, change and pool that `counts` and the
    /// scripts to come (`Show::coming_counts`) will show, and forgets those laid out before that
    /// none of them will. The client calls it as each update arrives, so that `write` lays
    /// nothing out and allocates nothing.
    ///
    /// A player marked in `targets` (the viewer's first) has each total laid out a second time,
    /// as the target a press on picks them by.
    fn prepare<'a>(
        &mut self,
        layer: &mut Layer,
        counts: &Counts,
        coming: impl Iterator<Item = (&'a [CountChange], &'a Counts)>,
        (targets, look): ([bool; floats::SIDES], LifeLook),
        words: &Words,
    ) {
        let upcoming = &mut self.upcoming;
        let mut note = |state: &Counts| {
            for side in state.sides() {
                if let Some(counts) = state.player(side) {
                    let values = &mut upcoming[index(side)];
                    values.lives.push(counts.life);
                    values.changes.push(counts.change);
                    values.pools.push(counts.pool);
                    if self.pools
                        && let Some(row) = &counts.counters
                    {
                        values.rows.push(Rc::clone(row));
                    }
                }
            }
        };
        let mut state = counts.clone();
        self.change_widths.clear();
        note(&state);
        for (changes, rest) in coming {
            for change in changes {
                state.apply(change);
                note(&state);
            }
            state.take_rest(rest);
            note(&state);
        }
        for at in 0..floats::SIDES {
            let side = Side::new(u8::try_from(at).expect("a few sides"));
            let Upcoming {
                lives,
                changes,
                pools,
                rows,
            } = &mut upcoming[at];
            let id = floats::LIFE[at];
            layer.forget_prepared(id, |key| {
                (lives.iter()).any(|&life| {
                    [false, true]
                        .map(|t| total_key(life, t, self.passes, look))
                        .contains(&key)
                })
            });
            for &life in lives.iter() {
                for target in [false, true] {
                    if target && !targets[at] {
                        continue;
                    }
                    let passes = self.passes;
                    layer.prepare(id, total_key(life, target, passes, look), || {
                        Self::build(Kind::Total(side, life, target, passes, look), words)
                    });
                }
            }
            let id = floats::LIFE_CHANGE[at];
            layer.forget_prepared(id, |key| changes.iter().any(|&by| life_key(by) == key));
            for &by in changes.iter() {
                if !self.change_widths.iter().any(|&(known, _)| known == by) {
                    let width = change_text(by, words).chars().count();
                    self.change_widths.push((by, width));
                }
                layer.prepare(id, life_key(by), || {
                    Self::build(Kind::Change(side, by), words)
                });
            }
            counters::prepare(layer, side, rows);
            let id = floats::POOL[at];
            let pool_max_width = look.pool_max_width_bits();
            pools.retain(|pool| *pool != ManaPool::default());
            layer.forget_prepared(id, |key| {
                pools
                    .iter()
                    .any(|&pool| pool_key(pool, pool_max_width) == key)
            });
            for &pool in pools.iter() {
                layer.prepare(id, pool_key(pool, pool_max_width), || {
                    Self::build(Kind::Pool(pool, pool_max_width), words)
                });
            }
            lives.clear();
            changes.clear();
            pools.clear();
            rows.clear();
        }
    }

    /// Shows the prepared totals and pools where the layout puts them. A text effect may
    /// tint a total or float its prepared change. Targetable totals respond to presses.
    /// Under the opening's backdrop, the totals dim with their orbs.
    /// The first visible text effect on each total supplies its tint and number.
    /// [`Self::prepare`] lays out the numbers in advance, including those whose
    /// effects begin after the count step.
    fn write(
        &mut self,
        layer: &mut Layer,
        counts: &Counts,
        effects: &[EffectRun],
        now: u64,
        (table, tier, words): (&Table, Tier, &Words),
        (visible, targets, dimmed, defeated): (bool, [bool; floats::SIDES], bool, [f32; 2]),
    ) {
        let passes = self.passes;
        let data = table.data();
        let life_style = table.layout().play.life;
        let look = LifeLook::from_profile(table.profile());
        for side in counts.sides() {
            let at = index(side);
            let target = targets[at];
            // The phone pager shows an opponent's total in their badge (`players::badge`).
            let paged = side != Side::YOU && table.layout().pager.is_some();
            let hidden = paged || dimmed && (life_style.opening_hides_viewer || side != Side::YOU);
            let counts = counts.player(side).filter(|_| visible && !hidden);
            let effect = effects
                .iter()
                .filter(|run| {
                    run.on == game_table::effect::target(Subject::Player { player: side })
                })
                .find_map(|run| effects::text(run, now, tier, color::LIFE))
                .unwrap_or_default();
            let row = counts
                .filter(|_| self.pools)
                .and_then(|counts| counts.counters.as_deref());
            let mut want = Shown {
                life: counts.map(|counts| (counts.life, target, passes, look)),
                pool: counts
                    .filter(|_| self.pools)
                    .map(|counts| counts.pool)
                    .filter(|pool| *pool != ManaPool::default())
                    .map(|pool| (pool, look.pool_max_width_bits())),
                counters: self.shown[at].counters,
                change: counts.zip(effect.number).map(|(counts, _)| counts.change),
            };
            let shown = self.shown[at];
            if want.life != shown.life {
                let id = floats::LIFE[at];
                show(
                    layer,
                    id,
                    want.life
                        .map(|(life, t, p, look)| total_key(life, t, p, look)),
                    || {
                        want.life.map(|(life, target, passes, look)| {
                            Self::build(Kind::Total(side, life, target, passes, look), words)
                        })
                    },
                );
            }
            if want.pool != shown.pool {
                let id = floats::POOL[at];
                show(
                    layer,
                    id,
                    want.pool.map(|(pool, max_width)| pool_key(pool, max_width)),
                    || {
                        want.pool.map(|(pool, max_width)| {
                            Self::build(Kind::Pool(pool, max_width), words)
                        })
                    },
                );
            }
            if want.change != shown.change {
                let id = floats::LIFE_CHANGE[at];
                show(layer, id, want.change.map(life_key), || {
                    want.change
                        .map(|by| Self::build(Kind::Change(side, by), words))
                });
            }
            // An opponent's total in the phone pager's strip stands a little over the middle of
            // their badge, clear of the counts along its foot (`players::badge`).
            let art_offset = orb::face_offset(side) * life_style.orb_scale;
            let offset = Vec2::new(0.0, art_offset);
            let life = HudAnchor::Life(side);
            let kept = data.hud.avatar_glow.defeat_total_opacity;
            let opacity = backdrop::total_opacity(table, side, art_offset, dimmed)
                * (1.0 - defeated.get(at).copied().unwrap_or(0.0) * (1.0 - kept));
            layer.anchor_float(
                floats::LIFE[at],
                life.at(Vec2::ZERO, Vec2::splat(0.5), offset),
                FloatLook {
                    opacity,
                    tint: effect.tint,
                    ..FloatLook::default()
                },
            );
            place_pool(layer, table, side);
            counters::write(
                layer,
                side,
                row,
                &mut want.counters,
                (table, opacity),
                (effects, now),
            );
            self.shown[at] = want;
            if let Some(number) = effect.number {
                let by = counts.map_or(0, |counts| counts.change);
                let incoming = counts.is_some_and(|counts| counts.incoming);
                let placed = (number, effect.tint, offset);
                self.place_change(layer, side, (table, by, incoming), placed);
            }
        }
    }
}

/// Keep the desktop gain above the position where it overlaps the "Your draw" toggle.
const GAIN_CLEARANCE: f32 = 2.0;

/// The most characters of a life change, sign included, that fit beside the orb in the space
/// between it and the step stops to its left.
const WIDE_CHANGE: usize = 2;

/// The sampled number's alignment and offset relative to the life total.
fn change_placement(
    number: NumberLook,
    (width, side): (usize, Side),
    style: Life,
    drift: f32,
    (life_size, change_size): (Vec2, Vec2),
) -> (Vec2, Vec2) {
    let drift = drift * number.drift;
    let above = number.origin == NumberOrigin::Above;
    let half_life = HALF_LIFE.max(life_size.y / 2.0);
    let (left, offset, anchor) = match style.change {
        LifeChange::AroundTotal if above => (0.0, -half_life + drift, Vec2::new(0.5, 1.0)),
        LifeChange::AroundTotal => (0.0, half_life + drift, Vec2::new(0.5, 0.0)),
        LifeChange::AwayFromEdge if side == Side::YOU => {
            (0.0, -half_life - drift.abs(), Vec2::new(0.5, 1.0))
        }
        // The opponent's total stands at the window's top edge with the phase's name under it,
        // so its change floats out to the right of it, clear of a total of three digits.
        LifeChange::AwayFromEdge => (
            -(2.0 * HALF_LIFE).max(life_size.x / 2.0) - drift.abs(),
            0.0,
            Vec2::new(0.0, 0.5),
        ),
        LifeChange::BesideOrb => {
            // Measure the gain from the top of the orb art and the loss from its bottom.
            let half = orb::ART[3] * style.orb_scale / 2.0;
            let height =
                (type_style::TITLE.size * type_style::TITLE.line_height).max(change_size.y);
            let clear_life = (life_size.x / 2.0).ceil();
            // A loss wider than two characters, or beside a life total that has grown past
            // `LIFE_CHANGE_LEFT` at an enlarged font scale, drops below the step stops instead.
            let wide_loss = !above && (width > WIDE_CHANGE || clear_life > size::LIFE_CHANGE_LEFT);
            if above {
                // Anchor the gain's bottom above the top row of step stops so taller fonts or
                // wider numbers never dip into the "Your draw" / "Opponent's draw" toggle.
                let step_top = -(size::STEP + size::STEP_ROW_GAP / 2.0);
                let bottom =
                    (-half + size::LIFE_CHANGE_TOP + height).min(step_top - GAIN_CLEARANCE);
                let left = size::LIFE_CHANGE_LEFT.max(clear_life + GAIN_CLEARANCE);
                (left, bottom + drift, Vec2::new(1.0, 1.0))
            } else if wide_loss {
                (
                    size::LIFE_CHANGE_WIDE_LEFT,
                    size::LIFE_CHANGE_WIDE_TOP + drift,
                    Vec2::new(1.0, 0.0),
                )
            } else {
                (
                    size::LIFE_CHANGE_LEFT,
                    half - size::LIFE_CHANGE_BOTTOM - height + drift,
                    Vec2::new(1.0, 0.0),
                )
            }
        }
    };
    (anchor, Vec2::new(-left, offset))
}

/// Shows as the float `id` the element prepared under `key`, or nothing. Where none was
/// prepared, which `CountFloats::prepare` should prevent, it is made by `element` and laid out
/// now.
fn show(
    layer: &mut Layer,
    id: FloatId,
    key: Option<u64>,
    element: impl FnOnce() -> Option<Element>,
) {
    if !layer.show_prepared(id, key) {
        debug_assert!(false, "nothing is prepared under {key:?} for float {id:?}");
        layer.float(id, element());
    }
}

/// The key for a life total, including its interaction, text style and orb fit bounds.
fn total_key(life: i64, target: bool, passes: bool, look: LifeLook) -> u64 {
    let mut hasher = DefaultHasher::new();
    life.hash(&mut hasher);
    target.hash(&mut hasher);
    passes.hash(&mut hasher);
    (look.style == LifeText::Title).hash(&mut hasher);
    look.max_width.hash(&mut hasher);
    look.fit_least.hash(&mut hasher);
    hasher.finish()
}

/// The key a life total or a change of one is prepared under.
fn life_key(life: i64) -> u64 {
    life.cast_unsigned()
}

/// The key a pool is prepared under: its counts and wrapping width.
/// Anchors `side`'s mana pool beside their orb, moved down to stay inside the safe area. A pool that wraps onto
/// several lines is centred on its anchor beside the orb, so on a phone the opponent's pool can
/// reach above the top of the window's safe area, into the status bar or the camera cutout.
fn place_pool(layer: &mut Layer, table: &Table, side: Side) {
    let align = table.pool_align();
    let anchor = table
        .camera()
        .window
        .size
        .screen(table.layout().regions[side].anchor.pool);
    let height = layer
        .float_size(floats::POOL[index(side)])
        .map_or(0.0, |size| size.y);
    let down = table.camera().window.safe_area.top - (anchor.y - align.y * height);
    let offset = Vec2::new(0.0, down.max(0.0));
    layer.anchor_float(
        floats::POOL[index(side)],
        HudAnchor::Pool(side).at(Vec2::ZERO, align, offset),
        FloatLook::default(),
    );
}

fn pool_key(pool: ManaPool, max_width: u32) -> u64 {
    let mut hasher = DefaultHasher::new();
    [
        pool.white,
        pool.blue,
        pool.black,
        pool.red,
        pool.green,
        pool.colorless,
        u64::from(max_width),
    ]
    .hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::pool_key;
    use vellum_protocol::protocol::ManaPool;

    #[test]
    fn pool_key_distinguishes_large_mana_pools() {
        let ten_k = ManaPool {
            red: 10_000,
            ..ManaPool::default()
        };
        let twenty_k = ManaPool {
            red: 20_000,
            ..ManaPool::default()
        };
        assert_ne!(pool_key(ten_k, 100), pool_key(twenty_k, 100));
    }
}

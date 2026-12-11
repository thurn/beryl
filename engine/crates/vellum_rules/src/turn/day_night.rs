//! Day and night ([CR 732.1]): "Day and night are designations that the game itself can
//! have. The game starts with neither designation." The kernel keeps the designation among
//! the player marks (`State::day_night`), and this module changes it as each turn begins
//! ([`due`], [`becomes`]), makes it day or night once a permanent with daybound or nightbound
//! is on the battlefield, and transforms the permanents whose face does not match it
//! ([`settle`]). All of it runs only in a game whose table has `Capability::DayNight`.
//!
//! Implements: CR 502.2, CR 702.145, CR 732
//!
//! [CR 732.1]: https://yawgatog.com/resources/magic-rules/#R7321

use vellum_card::TimeOfDay;
use vellum_card::definition::Shape;
use vellum_kernel::{DayNight, Number as _};

use crate::bitboard::Bitboard;
use crate::card::FaceIx;
use crate::continuous::layers;
use crate::fixed::Full;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use crate::replacement::event::{Entry, Sink};
use crate::state::{Count, State};
use crate::table::GameTable;

/// What the beginning of the next turn makes it ([CR 502.2]): "if it's day and the previous
/// turn's active player didn't cast any spells during that turn, it becomes night. If it's
/// night and the previous turn's active player cast two or more spells during that turn, it
/// becomes day." Read before the next turn begins, while the count of the turn that is ending
/// is kept. `None` when nothing changes, and always while it is neither.
///
/// [CR 502.2]: https://yawgatog.com/resources/magic-rules/#R5022
pub(crate) fn due<L: Layout>(s: &State<L>) -> Option<DayNight> {
    let cast = s.counted(Count::SpellsCast, s.turn().active()).to_i64();
    match s.day_night() {
        DayNight::Day if cast == 0 => Some(DayNight::Night),
        DayNight::Night if cast >= 2 => Some(DayNight::Day),
        DayNight::Day | DayNight::Night | DayNight::Neither => None,
    }
}

/// It becomes `to`, and each permanent whose daybound or nightbound face no longer matches
/// transforms ([CR 702.145b]): daybound means "As it becomes night, if this permanent is front
/// face up, transform it," and nightbound ([CR 702.145e]) "As it becomes day, if this
/// permanent is back face up, transform it". The beginning of a turn calls it with what
/// [`due`] returned, as does an effect that says "it becomes night".
///
/// The untap step phases permanents before the designation changes (see CR 502.1), but no
/// player receives priority in between (see CR 502.4), so changing it first and transforming
/// a permanent that phases in at the next check ([`settle`]) comes to the same. A permanent
/// phased out is on no battlefield list, so it is not transformed until it phases in. No card
/// has the keyword phasing, so no permanent phases out in the untap step.
///
/// [CR 702.145b]: https://yawgatog.com/resources/magic-rules/#R702145b
/// [CR 702.145e]: https://yawgatog.com/resources/magic-rules/#R702145e
#[cold]
#[inline(never)]
pub(crate) fn becomes<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    to: DayNight,
) -> Result<(), Full> {
    s.set_day_night(t, to);
    transform_mismatched(s, t, sink)
}

/// [`Effect::ItBecomes`](vellum_card::Effect::ItBecomes): "it becomes night" or "it becomes
/// day" ([`becomes`]). The outcome is nothing the next instruction reads.
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    time: TimeOfDay,
) -> Result<Outcome<L>, Full> {
    let game = run.game();
    becomes(game.state, game.table, game.sink, of_time(time))?;
    Ok(Outcome::NOTHING)
}

/// The kernel's designation for the vocabulary's [`TimeOfDay`].
pub(crate) const fn of_time(time: TimeOfDay) -> DayNight {
    match time {
        TimeOfDay::Neither => DayNight::Neither,
        TimeOfDay::Day => DayNight::Day,
        TimeOfDay::Night => DayNight::Night,
    }
}

/// Makes it day or night once a permanent with daybound or nightbound is on the battlefield,
/// then transforms each permanent whose face does not match. Checked wherever state-based
/// actions are, though it is none: it happens "immediately".
///
/// The rules say ([CR 702.145d]): "Any time a player controls a permanent with daybound, if
/// it's neither day nor night, it becomes day." [CR 702.145g]: "Any time a player controls a
/// permanent with nightbound, if it's neither day nor night and there are no permanents with
/// daybound on the battlefield, it becomes night." [CR 702.145c]: "Any time a player controls a
/// permanent that is front face up with daybound and it's night, that player transforms that
/// permanent. This happens immediately and isn't a state-based action." [CR 702.145f]: "Any
/// time a player controls a permanent that is back face up with nightbound and it's day, that
/// player transforms that permanent. This happens immediately and isn't a state-based action."
///
/// [CR 702.145c]: https://yawgatog.com/resources/magic-rules/#R702145c
/// [CR 702.145d]: https://yawgatog.com/resources/magic-rules/#R702145d
/// [CR 702.145f]: https://yawgatog.com/resources/magic-rules/#R702145f
/// [CR 702.145g]: https://yawgatog.com/resources/magic-rules/#R702145g
#[cold]
#[inline(never)]
pub(crate) fn settle<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<(), Full> {
    if s.day_night() == DayNight::Neither {
        let (mut daybound, mut nightbound) = (false, false);
        for &slot in s.battlefield() {
            let (day, night) = bound(s, t, slot);
            daybound |= day;
            nightbound |= night;
        }
        if daybound {
            s.set_day_night(t, DayNight::Day);
        } else if nightbound {
            s.set_day_night(t, DayNight::Night);
        } else {
            return Ok(());
        }
    }
    transform_mismatched(s, t, sink)
}

/// Whether the face up of the permanent in `slot` has daybound and nightbound: one test of
/// the facts the table keeps for each face.
#[inline]
fn bound<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> (bool, bool) {
    let (card, face) = s.definition(slot).record(t);
    let facts = t.facts(card, face);
    (facts.daybound(), facts.nightbound())
}

/// Transforms each permanent that is front face up with daybound at night, or back face up
/// with nightbound in the day (CR 702.145c, CR 702.145f), then raises their transform events.
fn transform_mismatched<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<(), Full> {
    let now = s.day_night();
    let mut mismatched = Bitboard::EMPTY;
    for &slot in s.battlefield() {
        let face = s.object(slot).face();
        let (day, night) = bound(s, t, slot);
        if (now == DayNight::Night && day && face == FaceIx::FRONT)
            || (now == DayNight::Day && night && face == FaceIx::BACK)
        {
            mismatched.insert(slot);
        }
    }
    if mismatched.is_empty() {
        return Ok(());
    }
    let mut transformed = Bitboard::EMPTY;
    let mut each = s.permanents_in(mismatched);
    while let Some(permanent) = s.next_permanent(&mut each) {
        exercised(s, t, permanent.slot());
        if crate::actions::transform::bound_transform(s, t, permanent) {
            transformed.insert(permanent.slot());
        }
    }
    if transformed.is_empty() {
        return Ok(());
    }
    layers::refresh(s, t, sink)?;
    crate::game::designations::check_permanents(s, t, sink)?;
    let mut each = s.permanents_in(transformed);
    while let Some(permanent) = s.next_permanent(&mut each) {
        crate::actions::transform::transformed(s, t, permanent.slot())?;
    }
    Ok(())
}

/// Records the daybound or nightbound ability of the permanent in `slot`, which is about to
/// transform it, as exercised (`vellum_kernel::coverage`). Builds without debug assertions
/// record nothing, so they skip the walk.
fn exercised<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) {
    if cfg!(debug_assertions) {
        for (_, ability) in s.abilities(t, slot) {
            if ability.is_daybound() || ability.is_nightbound() {
                crate::coverage::hit(ability);
            }
        }
    }
}

/// Puts a double-faced card with daybound onto the battlefield transformed while it is night
/// ([CR 702.145b]): "If it is night and this permanent is represented by a double-faced card,
/// it enters transformed". A card that enters face down, or as a copy of something else, or
/// is no transforming double-faced card, enters as it would.
///
/// [CR 702.145b]: https://yawgatog.com/resources/magic-rules/#R702145b
#[cold]
#[inline(never)]
pub(crate) fn entering<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    slot: L::Slot,
    entry: &mut Entry<L>,
    copied: bool,
) {
    if s.day_night() != DayNight::Night || entry.face != FaceIx::FRONT || copied {
        return;
    }
    let card = s.card_really_is(slot);
    if t.def(card).shape == Shape::Transforming && t.facts(card, FaceIx::FRONT).daybound() {
        entry.face = FaceIx::BACK;
    }
}

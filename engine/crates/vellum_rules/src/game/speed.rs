//! A player's speed ([CR 702.179b]): "Players do not have speed until a rule or effect sets
//! their speed to a specific value." The kernel keeps each player's speed among the player
//! marks (`State::speed`), from 0 for none to 4. This module gives a player speed 1 when they
//! control a permanent with start your engines! ([`starts`]), makes speed's inherent triggered
//! ability trigger as an opponent of the active player loses life ([`lost_life`]), and raises
//! or reduces a speed ([`increase`], [`instruction`]). All of it runs only in a game whose
//! table has `Capability::Speed`.
//!
//! Implements: CR 702.178, CR 702.179, CR 704.5aa
//!
//! [CR 702.179b]: https://yawgatog.com/resources/magic-rules/#R702179b

use vellum_card::{AbilityIx, Players};
use vellum_kernel::Number as _;

use crate::card::FaceIx;
use crate::continuous::layers;
use crate::fixed::Full;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::Layout;
use crate::replacement::event::Sink;
use crate::stack::trigger;
use crate::state::{AbilityRef, PendingTrigger, State, TriggerInfo, TriggeredAbility, TurnFlag};
use crate::table::GameTable;

/// The highest speed ([CR 702.179e]): "A player has max speed if their speed is 4."
///
/// [CR 702.179e]: https://yawgatog.com/resources/magic-rules/#R702179e
pub(crate) const MAX: u8 = 4;

/// The state-based action of start your engines! ([CR 704.5aa]): "If a player controls a
/// permanent with start your engines! and that player has no speed, that player's speed
/// becomes 1." Once every player has speed it reads no permanent. Returns whether a speed
/// was set, which the state-based actions perform as they find it, since it moves no object.
///
/// [CR 704.5aa]: https://yawgatog.com/resources/magic-rules/#R7045aa
#[cold]
#[inline(never)]
pub(crate) fn starts<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<bool, Full> {
    let without = s.players().filter(|p| s.speed(p) == 0);
    if without.is_empty() {
        return Ok(false);
    }
    let mut starting = crate::PlayerSet::default();
    for &slot in s.battlefield() {
        let controller = s.controller(slot);
        if without.contains(controller) && !starting.contains(controller) {
            let (card, face) = s.definition(slot).record(t);
            if t.facts(card, face).starts_engines() {
                starting.insert(controller);
                exercised(s, t, slot);
            }
        }
    }
    if starting.is_empty() {
        return Ok(false);
    }
    for player in starting.in_seat_order() {
        s.set_speed(t, player, 1);
    }
    // The other state-based actions read the layers, which may read a speed.
    layers::refresh(s, t, sink)?;
    Ok(true)
}

/// Records the start your engines! ability of the permanent in `slot`, which just gave its
/// controller speed, as exercised (`vellum_kernel::coverage`). Builds without debug
/// assertions record nothing, so they skip the walk.
fn exercised<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) {
    if cfg!(debug_assertions) {
        for (_, ability) in s.abilities(t, slot) {
            if ability.is_start_your_engines() {
                crate::coverage::hit(ability);
            }
        }
    }
}

/// `loser` lost life: if it is another player's turn, that player's speed's inherent ability
/// triggers ([CR 702.179d]): "Whenever one or more opponents lose life during your turn, if
/// your speed is less than 4, your speed increases by 1. This ability triggers only once each
/// turn." It is there only for a player with speed 1 or more, and once it has triggered in a
/// turn (`TurnFlag::SpeedIncreased`) no later loss triggers it. It waits for the stack as any
/// trigger does, with no source and the active player as its controller.
///
/// [CR 702.179d]: https://yawgatog.com/resources/magic-rules/#R702179d
#[cold]
#[inline(never)]
pub(crate) fn lost_life<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    loser: Seat,
) -> Result<(), Full> {
    let active = s.turn().active();
    let speed = s.speed(active);
    if !s.opponents_of(active).contains(loser)
        || speed == 0
        || speed >= MAX
        || s.turn_flagged(TurnFlag::SpeedIncreased, active)
    {
        return Ok(());
    }
    let Some(card) = t.speed_card::<L>() else {
        debug_assert!(false, "a game with speed holds its inherent ability");
        return Ok(());
    };
    s.flag_turn(t, TurnFlag::SpeedIncreased, active);
    trigger::enqueue(
        s,
        t,
        PendingTrigger {
            of: AbilityRef {
                source: None,
                card,
                face: FaceIx::FRONT,
                ability: TriggeredAbility::own(AbilityIx::new(0)),
                controller: active.into(),
            },
            info: TriggerInfo::new(None, loser, L::Count::ZERO),
            words: None,
            batch: Default::default(),
        },
    )
}

/// Raises `player`'s speed by `by`, to at most 4. A player with no speed has 0 for this, so
/// their speed becomes `by` ([CR 702.179c]): "If a player has no speed and they are instructed
/// to increase their speed by a certain value, their speed becomes that value."
///
/// [CR 702.179c]: https://yawgatog.com/resources/magic-rules/#R702179c
pub(crate) fn increase<L: Layout>(s: &mut State<L>, t: &GameTable, player: Seat, by: u8) {
    let speed = s.speed(player).saturating_add(by).min(MAX);
    s.set_speed(t, player, speed);
}

/// Reduces `player`'s speed by `by`, never below 1, and gives no speed to a player with none,
/// as Spikeshell Harrier's "This effect can't reduce their speed below 1." says.
fn reduce<L: Layout>(s: &mut State<L>, t: &GameTable, player: Seat, by: u8) {
    let speed = s.speed(player);
    if speed > 0 {
        s.set_speed(t, player, speed.saturating_sub(by).max(1));
    }
}

/// [`Effect::ChangeSpeed`](vellum_card::Effect::ChangeSpeed): "your speed increases by 1"
/// ([`increase`]), or with a negative amount, "reduce that opponent's speed by 1". Of several
/// players, each in turn order. The outcome is nothing the next instruction reads.
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    by: i8,
) -> Outcome<L> {
    for player in run.in_turn_order(players) {
        let game = run.game();
        if by < 0 {
            reduce(game.state, game.table, player, by.unsigned_abs());
        } else {
            increase(game.state, game.table, player, by.unsigned_abs());
        }
    }
    Outcome::NOTHING
}

/// Whether the controller of the permanent in `slot` has max speed, for its max speed
/// abilities ([CR 702.178a]): "“Max speed — [Ability]” means “As long as your speed is 4, this
/// object has ‘[Ability].’”" Read as the layers decide which abilities a permanent has, before
/// they decide its controller, so it reads the controller the permanent has without them. A
/// card in another zone reads its owner's, for an ability that works there ([CR 702.178b]):
/// "If an ability granted by a max speed ability states which zones it functions from, the
/// max speed ability that grants that ability functions from those zones."
///
/// [CR 702.178a]: https://yawgatog.com/resources/magic-rules/#R702178a
/// [CR 702.178b]: https://yawgatog.com/resources/magic-rules/#R702178b
#[cold]
#[inline(never)]
pub(crate) fn at_max<L: Layout>(s: &State<L>, slot: L::Slot) -> bool {
    let you = match s.battlefield().iter().position(|&on| on == slot) {
        Some(at) => Some(s.base_controller_at(at)),
        None => s.controller_or_owner(slot),
    };
    you.is_some_and(|you| s.speed(you) == MAX)
}

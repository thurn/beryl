//! Goad ([CR 701.15](https://yawgatog.com/resources/magic-rules/#R70115)): an effect that goads
//! creatures, and the combat requirements a goaded creature has, which the declaration of
//! attackers obeys (`combat::requirements`).
//!
//! A goad is an Effects entry on the creature that starts [`vellum_card::GOADED`] until the next
//! turn of the goading player, so the entry's duration names the player
//! ([`State::goaders`]). Every function the declaration calls is out of line and asked only
//! in a game with a card that goads ([`RuleKind::Goaded`]).
//!
//! Implements: CR 701.15

use vellum_card::{GOADED, Objects};

use crate::PlayerSet;
use crate::bitboard::Bitboard;
use crate::combat::attacks_player;
use crate::continuous::combat_rules::{attack_cost, combat_rules_on};
use crate::continuous::start;
use crate::decision::{OPTIONS, Opt};
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::Seat;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::resolution::Resolution;
use crate::state::{Continuous, Duration, RuleKind, State, Subject};
use crate::table::GameTable;
use vellum_kernel::reference::Permanent;

/// `player` goads the creature `permanent` ([CR 701.15a]): "Certain spells and abilities can
/// goad a creature. Until the next turn of the controller of that spell or ability, that
/// creature is goaded." Nothing happens if `player` goaded it already ([CR 701.15d]): "Once a
/// player has goaded a creature, the same player goading it again has no effect. Doing so
/// doesn't create additional combat requirements." Whether it did.
///
/// [CR 701.15a]: https://yawgatog.com/resources/magic-rules/#R70115a
/// [CR 701.15d]: https://yawgatog.com/resources/magic-rules/#R70115d
pub fn goad<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &Resolution<'_, L>,
    permanent: Permanent<L>,
    player: Seat,
) -> Result<bool, Full> {
    let Some(permanent) = game.state.permanent(permanent.into()) else {
        return Ok(false);
    };
    let goaded = (game.table.rule_id(&GOADED))
        .expect("the card table numbers the rule change of every ability that goads");
    let object = permanent.into();
    if game.state.goaders(object, goaded).contains(player) {
        return Ok(false);
    }
    let change = Continuous::Rule(Subject::Object(object), goaded);
    start(
        game,
        resolution,
        change,
        Duration::UntilYourNextTurn(player),
    )?;
    Ok(true)
}

/// [`Effect::Goad`](vellum_card::Effect::Goad): "Goad [objects]", by the controller of what is
/// resolving, in the order the permanents are on the battlefield. The outcome is the
/// creatures it goaded.
pub(crate) fn instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    objects: Objects,
) -> Result<Outcome<L>, Full> {
    let player = run.resolution().entry.controller();
    let mut left = run.permanents(objects);
    let mut goaded = Bitboard::EMPTY;
    while let Some(permanent) = run.state().next_permanent(&mut left) {
        let (game, resolution) = run.resolving();
        if goad(game, resolution, permanent, player)? {
            goaded.insert(permanent.slot());
        }
    }
    Ok(Outcome::acted_on(run.state(), goaded))
}

/// The players who goaded the creature in `slot` and whose goading lasts now. Empty, after one
/// test, in a game with no card that goads.
#[inline]
pub(crate) fn goaders_of<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> PlayerSet {
    match t.rules_of(RuleKind::Goaded).iter().next() {
        None => PlayerSet::default(),
        Some(goaded) => goaders_by(s, slot, goaded),
    }
}

#[cold]
#[inline(never)]
fn goaders_by<L: Layout>(s: &State<L>, slot: L::Slot, goaded: crate::state::RuleId) -> PlayerSet {
    let object = s.object_ref(slot);
    if !s.effect_rules_on(object).contains(goaded) {
        return PlayerSet::default();
    }
    s.goaders(object, goaded)
}

/// How many of the combat requirements of a creature `goaders` goaded it can obey by
/// attacking. Each goad makes two ([CR 701.15b]): "A goaded creature attacks each combat if
/// able and attacks a player other than the controller of the permanent, spell, or ability
/// that caused it to be goaded if able." And each goader's count ([CR 701.15c]): "A creature
/// can be goaded by multiple players. Doing so creates additional combat requirements." So one requirement to attack for each goader, and
/// one to attack a player other than each, of which the defending player it attacks obeys
/// those of the other goaders. `toward` counts the creature's other requirements that only
/// attacking a given player obeys (encore's "attacks that opponent this turn if able"), which
/// add to those. A player that costs mana to attack obeys none of either kind (see CR 508.1d:
/// "If a creature can't attack unless a player pays a cost, that player is not required to pay
/// that cost").
///
/// [CR 701.15b]: https://yawgatog.com/resources/magic-rules/#R70115b
/// [CR 701.15c]: https://yawgatog.com/resources/magic-rules/#R70115c
#[cold]
#[inline(never)]
pub(crate) fn obeyed_by_attacking<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    goaders: PlayerSet,
    toward: impl Fn(Seat) -> u32,
) -> Result<u32, Full> {
    let mut best = 0;
    for player in s.defending_players().in_seat_order() {
        best = best.max(of_a_player(s, t, goaders, player, &toward)?);
    }
    Ok(goaders.count() + best)
}

/// The requirements to attack a player other than one of `goaders`, and those `toward` counts,
/// that attacking `player` obeys: none if attacking them costs mana.
fn of_a_player<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    goaders: PlayerSet,
    player: Seat,
    toward: &impl Fn(Seat) -> u32,
) -> Result<u32, Full> {
    if !attack_cost(s, t, player)?.is_zero() {
        return Ok(0);
    }
    Ok(goaders.without(player).count() + toward(player))
}

/// Keeps of the targets offered to `attacker` those that obey the most of its requirements to
/// attack a player: to attack a player other than a goader ([CR 701.15b]), and to attack some
/// players this turn (`combat::attacks_player`). A planeswalker or a battle obeys none of them,
/// since attacking it is attacking no player. Nothing changes for a creature with neither.
///
/// `Opt::Defender(None)` is the defending player of a game of two, the one each player has.
/// A game with more defending players offers each as an `Opt::AttackPlayer`, and keeps those
/// that obey the most ([`keep_players`]): requirements to attack a specific player apply only
/// to creatures attacking that player (see CR 802.3a).
///
/// [CR 701.15b]: https://yawgatog.com/resources/magic-rules/#R70115b
#[cold]
#[inline(never)]
pub(crate) fn keep_targets<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    attacker: L::Slot,
    targets: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let goaders = goaders_of(s, t, attacker);
    let rules = combat_rules_on(s, t, attacker);
    let toward = |player| attacks_player::obeyed_by(s, t, attacker, rules, player);
    if goaders.is_empty() && attacks_player::count(t, rules) == 0 {
        return Ok(());
    }
    if s.defending_players().count() > 1 {
        return keep_players(s, t, goaders, &toward, targets);
    }
    if !targets.as_slice().contains(&Opt::Defender(None)) {
        return Ok(());
    }
    let Some(defending) = s.defending_players().sole() else {
        return Ok(());
    };
    if of_a_player(s, t, goaders, defending, &toward)? == 0 {
        return Ok(());
    }
    let mut kept: L::Queue<Opt<L>, OPTIONS> = Default::default();
    kept.push(Opt::Defender(None))?;
    *targets = kept;
    Ok(())
}

/// [`keep_targets`] in a game with more than one defending player: of the players offered,
/// keeps those attacking whom obeys the most requirements, if attacking any obeys one.
fn keep_players<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    goaders: PlayerSet,
    toward: &impl Fn(Seat) -> u32,
    targets: &mut L::Queue<Opt<L>, OPTIONS>,
) -> Result<(), Full> {
    let mut best = 0;
    let mut kept: L::Queue<Opt<L>, OPTIONS> = Default::default();
    for &opt in targets.as_slice() {
        let Opt::AttackPlayer(player) = opt else {
            continue;
        };
        let obeyed = of_a_player(s, t, goaders, player, toward)?;
        if obeyed > best {
            best = obeyed;
            kept = Default::default();
        }
        if obeyed == best {
            kept.push(opt)?;
        }
    }
    if best > 0 {
        *targets = kept;
    }
    Ok(())
}

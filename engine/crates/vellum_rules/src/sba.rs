//! State-based actions (architecture §8.4).
//!
//! Implements: CR 104.2a, CR 104.3a, CR 104.4a, CR 704.3, CR 704.5a, CR 704.5b, CR 704.5c, CR 704.5d, CR 704.5e, CR 704.5f, CR 704.5g, CR 704.5h, CR 704.5i, CR 704.5j, CR 704.5m, CR 704.5q, CR 704.5s, CR 704.6c

mod attachments;
mod roles;

use vellum_kernel::Attachment;

use crate::PlayerSet;

use crate::actions::attach;
use crate::bitboard::Bitboard;
use crate::card::{Keywords, Subtype, Supertypes, Types};
use crate::continuous::layers;
use crate::decision::{Outcome, StallReason};
use crate::fixed::Full;
use crate::ids::Seat;
use crate::layout::{Layout, PerPlayer, Table};
use crate::replacement;
use crate::replacement::event::{self, Entry, Event, LossCause, Reason, Sink};
use crate::state::{CounterKind, Derived, Object, Pending, State, Zone};
use crate::table::{Capability, GameTable};
use vellum_card::Regeneration;

/// Checks state-based actions and performs them, returning whether any were performed. A
/// player losing ends the game; a legend-rule choice opens [`Pending::LegendRule`], whose
/// answer performs it, and `next` then checks again.
///
/// [CR 704.3](https://yawgatog.com/resources/magic-rules/#R7043): "Whenever a player would get
/// priority (see rule 117, "Timing and Priority"), the game checks for any of the listed
/// conditions for state-based actions, then performs all applicable state-based actions
/// simultaneously as a single event. If any state-based actions are performed as a result of
/// a check, the check is repeated".
///
/// Repeated checks that keep performing actions are bounded by the profile's
/// `state_based_iterations` (architecture §8.4).
///
/// The legend rule asks its controller first, so it follows the other actions of the same
/// check, in the repeated check, rather than with them.
pub fn check<L: Layout>(s: &mut State<L>, t: &GameTable, sink: &mut Sink<L>) -> Result<bool, Full> {
    if check_losses(s, t, sink) {
        return Ok(true);
    }
    layers::refresh(s, t, sink)?;
    let dungeons = t.can(Capability::BeforeStateActions) && before_state_actions(s, t, sink)?;
    let (mut graveyard, tokens, legendary) = doomed(s, t);
    // One table test skips these scans in games without these state-based actions.
    let extra = if t.can_any([
        Capability::AttachmentStateChecks,
        Capability::Saga,
        Capability::Deathtouch,
    ]) {
        read_additional_actions(s, t, &mut graveyard)
    } else {
        Extra::default()
    };
    // A battle at 0 defense or with no one who can protect it (see CR 704.5v to 704.5y).
    if t.can(Capability::Battles) {
        crate::combat::battles::state_actions(s, t, &mut graveyard)?;
    }
    // When other actions remove objects, the next check reads the new battlefield
    // before asking which legendary permanent to keep (see CR 704.3 and 704.5j).
    let moves = !(graveyard | tokens | extra.sacrifices).is_empty();
    let legends = !moves && any_group(s, t, &legendary);
    if !moves && extra.loose.is_empty() && !legends {
        // See CR 903.9a: a commander put into a graveyard or exile asks its owner, after the
        // other actions, as the legend rule does.
        if s.has_commanders_returning() && crate::zones::command::ask(s) {
            return Ok(true);
        }
        s.reset_state_based_checks();
        return Ok(dungeons);
    }
    perform(s, t, sink, graveyard, tokens, extra, legends)
}

/// Makes it day or night and transforms the permanents whose face does not match it, which is
/// no state-based action but happens at once (see CR 702.145c). Checks Ascend before state
/// triggers and state-based actions read the battlefield, and performs the actions that change
/// no object's place: removing +1/+1 and -1/-1 counters in pairs, a finished dungeon leaving
/// the game, and a player's first speed. Returns whether any of those was performed.
#[cold]
#[inline(never)]
fn before_state_actions<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<bool, Full> {
    if t.can(Capability::DayNight) {
        crate::turn::day_night::settle(s, t, sink)?;
    }
    crate::game::designations::check_permanents(s, t, sink)?;
    if t.can(Capability::StaticControl) {
        note_control_changes(s, t)?;
    }
    // An effect "until you lose control of the spell or the permanent it becomes" (see
    // CR 702.62a) ends here, before any player gets priority, once the object's controller has
    // changed, and so does a Ring-bearer's designation (see CR 701.54a). The layers read again
    // without them.
    if t.can(Capability::EndsOnLostControl) && (s.end_lost_control() | s.end_lost_ring_bearers()) {
        layers::refresh(s, t, sink)?;
    }
    // See CR 702.95e: a pair broken since the last check ends, so it does not form again.
    if t.can(Capability::Soulbond) && s.end_broken_pairs() {
        layers::refresh(s, t, sink)?;
    }
    // See CR 603.8: "Note that state triggers aren't the same as state-based actions."
    crate::stack::trigger::match_states(s, t)?;
    let annihilated = t.can(Capability::CounterAnnihilation) && annihilate_counters(s, t, sink)?;
    // See CR 704.5aa: a speed changes no object, so it is set as it is found.
    let started = t.can(Capability::Speed) && crate::game::speed::starts(s, t, sink)?;
    // See CR 309.6: a finished dungeon leaves the game. It changes no object, so it is
    // performed as it is found, in the same check as the actions below.
    Ok(
        (t.can(Capability::Dungeons) && crate::game::dungeon::complete_finished(s, t)?)
            || annihilated
            || started,
    )
}

/// Removes +1/+1 and -1/-1 counters in pairs ([CR 704.5q]): "If a permanent has both a +1/+1
/// counter and a -1/-1 counter on it, N +1/+1 and N -1/-1 counters are removed from it, where N
/// is the smaller of the number of +1/+1 and -1/-1 counters on it." The pairs change no
/// permanent's power or toughness, so removing them before the other actions of the same
/// check are read leads to the same result as removing them with those actions (see CR
/// 704.3). Returns whether any were removed. Only a game with a face that places -1/-1
/// counters looks ([`Capability::CounterAnnihilation`], which sets
/// [`Capability::BeforeStateActions`]).
///
/// [CR 704.5q]: https://yawgatog.com/resources/magic-rules/#R7045q
#[cold]
#[inline(never)]
fn annihilate_counters<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
) -> Result<bool, Full> {
    let mut removed = false;
    let mut permanents = s.permanents_in(s.in_zone(Zone::Battlefield));
    while let Some(permanent) = s.next_permanent(&mut permanents) {
        let slot = permanent.slot();
        let pairs = s
            .counters_of(slot, CounterKind::PlusOne)
            .min(s.counters_of(slot, CounterKind::MinusOne));
        if vellum_kernel::Number::is_zero(pairs) {
            continue;
        }
        for kind in [CounterKind::PlusOne, CounterKind::MinusOne] {
            let Some(object) = s.current(crate::state::ObjectRef::from(permanent)) else {
                break;
            };
            let layered = s.layers_read_counters(t, slot, kind);
            let e = s.remove_counters(object, kind, pairs, layered);
            event::settle(s, t, sink, e)?;
        }
        removed = true;
    }
    Ok(removed)
}

/// Marks the permanents whose controller a static ability changed since the last check as
/// not continuously controlled since their controller's most recent turn began
/// ([`State::note_control_changes`], see CR 302.6): such a change shows only in the layer
/// results. [`check`] calls it after refreshing them, in a game with a card whose static
/// ability changes control, and comes whenever a player would get priority (CR 704.3), so
/// every change is noted before a player can attack with the permanent or activate its
/// abilities. Out of line, and not in `layers::refresh`: code added to the recompute's path
/// changes how the compiler inlines it, which cost the rollout benchmark 1.5% of its
/// instructions. A permanent with echo whose controller changed now owes its echo cost (see
/// CR 702.30a), in a game with a card that has echo.
#[cold]
#[inline(never)]
fn note_control_changes<L: Layout>(s: &mut State<L>, t: &GameTable) -> Result<(), Full> {
    if t.can(Capability::Echo) {
        crate::keywords::echo::note_control_changes(s, t)
    } else {
        s.note_control_changes()
    }
}

/// The illegal attachments to detach and the completed Sagas to sacrifice.
#[derive(Default)]
struct Extra<L: Layout> {
    loose: Bitboard<L::Slot>,
    sacrifices: Bitboard<L::Slot>,
}

/// Performs the actions collected by [`check`] as one event (see CR 704.3).
/// Keep the mutation out of the path that checks for actions before priority.
#[cold]
#[inline(never)]
fn perform<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    graveyard: Bitboard<L::Slot>,
    tokens: Bitboard<L::Slot>,
    Extra { loose, sacrifices }: Extra<L>,
    legends: bool,
) -> Result<bool, Full> {
    let mut graveyard = graveyard | sacrifices;
    if s.count_state_based_check() > s.profile().limits.state_based_iterations {
        s.end_game(Outcome::Stalled(StallReason::StateBasedIterations));
        return Ok(true);
    }
    // CR 704.3 checks all conditions before performing any actions. Detaching Equipment
    // can change a creature's toughness, so classify lethal damage before detaching it.
    let lethal = if s.has_regeneration_shields() {
        destroyed_for_damage(s, t, graveyard & !sacrifices)
    } else {
        Bitboard::EMPTY
    };
    if t.can(Capability::Deathtouch) {
        s.clear_deathtouch_damage(graveyard);
    }
    let mut loose = s.permanents_in(loose);
    while let Some(attached) = s.next_permanent(&mut loose) {
        // A bestowed Aura is the only Aura here (see CR 702.103f).
        if s.bestowed(t, attached.slot()) {
            s.cease_bestowed(attached);
        } else {
            attach::unattach(s, attached);
        }
    }
    if graveyard.is_empty() && tokens.is_empty() {
        if legends {
            s.ask(Pending::LegendRule {
                kept: Bitboard::EMPTY,
            });
        }
        return Ok(true);
    }
    // A creature with lethal damage is destroyed (CR 704.5g), so its destruction is proposed
    // to the replacement effects of destruction: a regeneration shield replaces it
    // (see [CR 614.8](https://yawgatog.com/resources/magic-rules/#R6148)): "Regeneration is a
    // destruction-replacement effect."
    // A shield counter does not: its replacement effect is of a destruction "as the result of
    // an effect" (see [CR 122.1c](https://yawgatog.com/resources/magic-rules/#R1221c)).
    if !lethal.is_empty() {
        let proposed = s.permanents_in(lethal);
        let destroyed =
            replacement::destruction(s, t, sink, proposed, Regeneration::Allowed, false)?;
        graveyard &= !(lethal & !destroyed);
    }
    // "As a single event": the one batch below is every action of this check that has an
    // event, and a batch's events are kept as one group (`event::move_batch`).
    s.reclaim_tokens(tokens)?;
    if graveyard.is_empty() {
        // Reclaiming a token can end a layer input even when no permanent moves.
        layers::refresh(s, t, sink)?;
        return Ok(true);
    }
    if !sacrifices.is_empty() {
        event::move_state_based(s, t, sink, graveyard, sacrifices)?;
        return Ok(true);
    }
    event::move_batch(
        s,
        t,
        sink,
        graveyard,
        Zone::Graveyard,
        Reason::StateBased,
        Entry::default(),
    )?;
    Ok(true)
}

/// What [`doomed`] finds: the permanents bound for graveyards, the tokens that cease to exist,
/// and each player's legendary permanents.
type Doomed<L> = (
    Bitboard<<L as Layout>::Slot>,
    Bitboard<<L as Layout>::Slot>,
    Legendary<L>,
);

/// Each of `leaving` leaves a game that goes on without them, in turn order, for their cause
/// in `causes`. A capacity that runs out stalls the game: only `Large`, the widest layout,
/// seats players who can leave.
#[cold]
#[inline(never)]
fn go_on_without<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    leaving: PlayerSet,
    causes: &Causes<L>,
) {
    // The order is settled before anyone leaves: it borrows nothing of the state.
    for player in s.players_in_turn_order(leaving) {
        let cause = causes[player.index()].expect("a player who loses has a cause");
        if crate::game::leave::leave(s, t, sink, player, cause).is_err() {
            s.end_game(Outcome::Stalled(StallReason::Capacity));
            return;
        }
    }
}

/// The legendary permanents each player controls.
type Legendary<L> = PerPlayer<L, Bitboard<<L as Layout>::Slot>>;

/// The permanents state-based actions put into graveyards, and the tokens that cease to
/// exist.
///
/// [CR 704.5d](https://yawgatog.com/resources/magic-rules/#R7045d): "If a token is in a zone
/// other than the battlefield, it ceases to exist." A copy of a spell, which is in the shared pool
/// with the tokens, ceases to exist in a zone other than the stack ([CR 704.5e]).
///
/// [CR 704.5f](https://yawgatog.com/resources/magic-rules/#R7045f): "If a creature has
/// toughness 0 or less, it's put into its owner's graveyard."
///
/// [CR 704.5g](https://yawgatog.com/resources/magic-rules/#R7045g): "If a creature has
/// toughness greater than 0, it has damage marked on it, and the total damage marked on it is
/// greater than or equal to its toughness, that creature has been dealt lethal damage and is
/// destroyed."
///
/// [CR 704.5i](https://yawgatog.com/resources/magic-rules/#R7045i): "If a planeswalker has
/// loyalty 0, it's put into its owner's graveyard."
///
/// [CR 704.5m](https://yawgatog.com/resources/magic-rules/#R7045m): "If an Aura is attached to
/// an illegal object or player, or is not attached to an object or player, that Aura is put
/// into its owner's graveyard." What is legal is what the enchant abilities the Aura has now
/// allow, with protection ([`attach::may_enchant`]): Animate Dead attached to a creature
/// card that left its graveyard, or to a creature it did not put onto the battlefield, goes
/// to the graveyard. An Aura whose object left the battlefield or a graveyard is attached to
/// nothing (`zone::leave` detaches it from a permanent, `event::move_batch_to` from a card).
///
/// With them, in the same pass, the legendary permanents each player controls, for the legend
/// rule.
///
/// [CR 704.5e]: https://yawgatog.com/resources/magic-rules/#R7045e
fn doomed<L: Layout>(s: &State<L>, t: &GameTable) -> Doomed<L> {
    // A game none of whose cards is an Aura or makes one never asks (the count gate).
    let aura = t.subtypes().has(Subtype::Aura);
    let auras = aura.possible();
    let mut graveyard = Bitboard::EMPTY;
    let mut legendary: Legendary<L> = Table::filled(Bitboard::EMPTY);
    for (slot, d) in s.permanents_with_derived() {
        if d.supertypes.contains(Supertypes::LEGENDARY) {
            legendary[d.controller.index()].insert(slot);
        }
        let types = d.types;
        let dies = types.intersects(Types::CREATURE.union(Types::PLANESWALKER)) && {
            let o = s.object(slot);
            // See CR 702.12b: indestructible permanents "ignore the state-based action
            // that checks for lethal damage".
            let toughness = d.toughness;
            let lethal = types.contains(Types::CREATURE)
                && (toughness <= <L::Pt as vellum_kernel::Number>::ZERO
                    || (lethal_damage(d, o) && !d.keywords.contains(Keywords::INDESTRUCTIBLE)));
            lethal
                || (types.contains(Types::PLANESWALKER)
                    && vellum_kernel::Number::is_zero(o.counters().loyalty))
        };
        if dies || (auras && aura.of(d.subtypes) && aura_to_graveyard(s, t, slot)) {
            graveyard.insert(slot);
        }
    }
    // The zones' memberships hold everything off the battlefield and in a zone, so the
    // token slots need no scan. A token on the stack is a copy of a spell, which no token
    // can be, and stays there
    // ([CR 704.5e](https://yawgatog.com/resources/magic-rules/#R7045e)): "If a copy of a spell is in a zone
    // other than the stack, it ceases to exist."
    // See CR 723.3c: "This copy remains in exile for as long as the prepared permanent
    // remains on the battlefield and has the prepared designation."
    let away = s.in_zone(Zone::Library)
        | s.in_zone(Zone::Hand)
        | s.in_zone(Zone::Graveyard)
        | s.in_zone(Zone::Exile);
    let candidates = away & L::TOKEN_POOL;
    let tokens = if candidates.is_empty() {
        Bitboard::EMPTY
    } else {
        expired_tokens(s, candidates)
    };
    (graveyard, tokens, legendary)
}

/// Whether a creature with toughness greater than 0 has damage marked on it at least equal to
/// its toughness, the lethal damage of CR 704.5g.
#[inline]
fn lethal_damage<L: Layout>(d: &Derived<L>, o: &Object<L>) -> bool {
    use vellum_kernel::Number as _;
    let toughness = d.toughness;
    d.types.contains(Types::CREATURE)
        && toughness > L::Pt::ZERO
        && o.damage().to_i64() >= toughness.to_i64()
}

/// Whether an Aura is put into its owner's graveyard for being unattached or attached
/// illegally (see CR 704.5m): one that is not a bestowed Aura, which ceases to be bestowed
/// instead ([`attachments::attached_illegally`]).
#[cold]
#[inline(never)]
fn aura_to_graveyard<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    illegal_aura(s, t, slot) && !(t.can(Capability::AttachmentStateChecks) && s.bestowed(t, slot))
}

/// Whether an Aura is unattached or attached illegally (see CR 704.5m).
fn illegal_aura<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> bool {
    match s.object(slot).attachment() {
        None => true,
        Some(Attachment::Object(host)) => !attach::may_enchant(s, t, slot, host),
        Some(Attachment::Player(player)) => !attach::may_enchant_player(s, t, slot, player),
    }
}

/// Tokens and spell copies outside the battlefield and stack that cease to exist
/// (see CR 704.5d–e). A copy still linked to a prepared permanent stays in exile
/// (see CR 723.3c).
#[cold]
#[inline(never)]
fn expired_tokens<L: Layout>(s: &State<L>, candidates: Bitboard<L::Slot>) -> Bitboard<L::Slot> {
    let prepared = s.has_preparations();
    candidates.filter(|slot| {
        let object = s.object(slot);
        object.is_token()
            && !(prepared && object.zone() == Zone::Exile && s.prepare_source(slot).is_some())
    })
}

/// The permanents going to the graveyard only because they are destroyed for lethal damage
/// or deathtouch (CR 704.5g–h), which a regeneration shield may replace. A
/// creature with toughness 0 is put into its owner's graveyard and not destroyed
/// ([CR 704.5f](https://yawgatog.com/resources/magic-rules/#R7045f)), and neither is an
/// Aura attached to nothing or a planeswalker with no loyalty, so no shield saves them.
/// Only a game with a shield asks, so [`doomed`], which every check calls, reads no more.
fn destroyed_for_damage<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    graveyard: Bitboard<L::Slot>,
) -> Bitboard<L::Slot> {
    let aura = t.subtypes().has(Subtype::Aura);
    graveyard.filter(|slot| {
        let (d, o) = (s.derived(slot), s.object(slot));
        let unattached = aura.of(d.subtypes) && o.attachment().is_none();
        let no_loyalty = d.types.contains(Types::PLANESWALKER)
            && vellum_kernel::Number::is_zero(o.counters().loyalty);
        (lethal_damage(d, o) || deathtouch_damage(d, o)) && !unattached && !no_loyalty
    })
}

/// Under [CR 704.5h], "If a creature has toughness greater than 0, and it’s been dealt damage by a
/// source with deathtouch since the last time state-based actions were checked, that creature is
/// destroyed. Regeneration can replace this event."
///
/// [CR 704.5h]: https://yawgatog.com/resources/magic-rules/#R7045h
fn deathtouch_damage<L: Layout>(d: &Derived<L>, o: &Object<L>) -> bool {
    use vellum_kernel::Number as _;
    let toughness = d.toughness;
    d.types.contains(Types::CREATURE) && toughness > L::Pt::ZERO && o.took_deathtouch_damage()
}

/// Collects a check's deathtouch destructions and consumes marks on the objects that survive.
/// The destruction path consumes the rest after checking whether they can regenerate.
fn check_deathtouch<L: Layout>(s: &mut State<L>, graveyard: &mut Bitboard<L::Slot>) {
    let mut survivors = s
        .phased_out()
        .filter(|slot| s.object(slot).took_deathtouch_damage());
    for (slot, d) in s.permanents_with_derived() {
        let object = s.object(slot);
        if object.took_deathtouch_damage() {
            if deathtouch_damage(d, object) && !d.keywords.contains(Keywords::INDESTRUCTIBLE) {
                graveyard.insert(slot);
            } else {
                survivors.insert(slot);
            }
        }
    }
    s.clear_deathtouch_damage(survivors);
}

/// Finds deathtouch destructions, illegal attachments, superseded Roles and completed Sagas
/// when the game may have them.
///
/// CR 704.5s: "... that Saga’s controller sacrifices it." The conditions are read before
/// the game performs any of these actions.
#[cold]
#[inline(never)]
fn read_additional_actions<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    graveyard: &mut Bitboard<L::Slot>,
) -> Extra<L> {
    if t.can(Capability::Deathtouch) {
        check_deathtouch(s, graveyard);
    }
    let loose = if t.can(Capability::AttachmentStateChecks) {
        roles::superseded(s, t, graveyard);
        attachments::attached_illegally(s, t)
    } else {
        Bitboard::EMPTY
    };
    let sacrifices = if t.can(Capability::Saga) {
        crate::saga::completed(s, t)
    } else {
        Bitboard::EMPTY
    };
    Extra { loose, sacrifices }
}

/// Ends the game if a player has lost.
///
/// [CR 704.5a](https://yawgatog.com/resources/magic-rules/#R7045a): "If a player has 0 or less
/// life, that player loses the game."
///
/// [CR 704.5b](https://yawgatog.com/resources/magic-rules/#R7045b): "If a player attempted to
/// draw a card from a library with no cards in it since the last time state-based actions were
/// checked, that player loses the game."
///
/// [CR 704.5c](https://yawgatog.com/resources/magic-rules/#R7045c): "If a player has ten or
/// more poison counters, that player loses the game." Only a game with a card that uses player
/// counters reads them.
///
/// [CR 704.6c](https://yawgatog.com/resources/magic-rules/#R7046c): "In a Commander game, a
/// player who's been dealt 21 or more combat damage by the same commander over the course of
/// the game loses the game." Only a format with commanders reads it. A player who has left the
/// game is no longer checked, though the damage dealt to them is kept.
///
/// [CR 104.4a](https://yawgatog.com/resources/magic-rules/#R1044a): "If all the players
/// remaining in a game lose simultaneously, the game is a draw."
fn check_losses<L: Layout>(s: &mut State<L>, t: &GameTable, sink: &mut Sink<L>) -> bool {
    let losses = t.format().losses();
    let mut causes: Causes<L> = Table::filled(None);
    // Each player's cause is their own: the result is the same in any order.
    for player in s.players().in_seat_order() {
        let p = s.player(player);
        // Several may hold at one check: life is named, then the library, then poison, then
        // commander damage.
        causes[player.index()] = if p.life() <= L::Life::from(losses.life) {
            Some(LossCause::Life)
        } else if losses.empty_library && p.drew_from_empty() {
            Some(LossCause::Library)
        } else if t.can(Capability::PlayerCounters) && poisoned(s, player, losses.poison) {
            Some(LossCause::Poison)
        } else if let Some(most) = losses.commander_damage
            && State::<L>::KEEPS_COMMAND_ZONE
            && s.most_commander_damage(player) >= most
        {
            Some(LossCause::CommanderDamage)
        } else {
            None
        };
    }
    if causes.iter().all(Option::is_none) {
        return false;
    }
    end(s, t, sink, &causes);
    true
}

/// Whether `player` has at least `most` poison counters (see CR 704.5c). Out of line, so a
/// game with player counters pays for the read only after the life and library tests.
#[cold]
#[inline(never)]
fn poisoned<L: Layout>(s: &State<L>, player: Seat, most: u8) -> bool {
    s.player_counters_of(player, CounterKind::Poison) >= L::Count::from(most)
}

/// Why each player loses the game, if they do.
type Causes<L> = PerPlayer<L, Option<LossCause<L>>>;

/// Ends the game as `loser` loses it for `cause`: they conceded
/// ([CR 104.3a](https://yawgatog.com/resources/magic-rules/#R1043a)): "A player can concede
/// the game at any time. A player who concedes leaves the game immediately. That player loses
/// the game."
pub(crate) fn end_game<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    loser: Seat,
    cause: LossCause<L>,
) {
    let mut causes: Causes<L> = Table::filled(None);
    causes[loser.index()] = Some(cause);
    end(s, t, sink, &causes);
}

/// Ends the game as an effect has each of `losers` lose it
/// (see [CR 104.3e](https://yawgatog.com/resources/magic-rules/#R1043e)): "An effect may state
/// that a player loses the game." With none of them, nothing ends.
pub(crate) fn lose_game<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    losers: PlayerSet,
    cause: LossCause<L>,
) {
    if losers.is_empty() {
        return;
    }
    let mut causes: Causes<L> = Table::filled(None);
    // Every one of them gets the one cause: the result is the same in any order.
    for loser in losers.in_seat_order() {
        causes[loser.index()] = Some(cause);
    }
    end(s, t, sink, &causes);
}

/// Ends the game as each player with a cause loses it. The one player left wins
/// ([CR 104.2a](https://yawgatog.com/resources/magic-rules/#R1042a)): "A player still in the
/// game wins the game if that player's opponents have all left the game." With nobody left it
/// is a draw ([CR 104.4a](https://yawgatog.com/resources/magic-rules/#R1044a)): "If all the
/// players remaining in a game lose simultaneously, the game is a draw."
///
/// The format determines whether the remaining players constitute one side. While it does
/// not, the game goes on, and each loser leaves it, in turn order (see CR 800.4a; `leave`).
fn end<L: Layout>(s: &mut State<L>, t: &GameTable, sink: &mut Sink<L>, causes: &Causes<L>) {
    let left = s
        .players()
        .filter(|player| causes[player.index()].is_none());
    let leaving = s
        .players()
        .filter(|player| causes[player.index()].is_some());
    let Some(outcome) = t.format().outcome_after_loss(left) else {
        go_on_without(s, t, sink, leaving, causes);
        return;
    };
    // A designation a loser holds passes on as they leave (see CR 726.4, and see CR 727.4).
    crate::game::designations::leave(s, sink, leaving);
    reveal_face_down(s, sink);
    s.end_game(outcome);
    // They lose at once: the events of one happening, by seat, kept as one group.
    sink.together();
    for player in s.players().in_seat_order() {
        sink.push(match causes[player.index()] {
            Some(cause) => Event::Lose { player, cause },
            None => Event::Win { player },
        });
    }
    sink.apart();
}

/// The legendary permanents each player controls.
fn legendary<L: Layout>(s: &State<L>) -> Legendary<L> {
    let mut by_controller: Legendary<L> = Table::filled(Bitboard::EMPTY);
    // A permanent's derived characteristics, its controller among them, are at its place in
    // the battlefield list.
    for (slot, d) in s.permanents_with_derived() {
        if d.supertypes.contains(Supertypes::LEGENDARY) {
            by_controller[d.controller.index()].insert(slot);
        }
    }
    by_controller
}

/// Whether the permanents in `a` and `b` have the same name. The same card with the same face
/// up does without comparing the names.
fn same_name<L: Layout>(s: &State<L>, t: &GameTable, a: L::Slot, b: L::Slot) -> bool {
    let (ca, cb) = (s.definition(a), s.definition(b));
    ca == cb || ca.name(t) == cb.name(t)
}

/// Whether some player controls two legendary permanents of `legendary` with the same name:
/// whether any legend-rule group exists, kept or not.
fn any_group<L: Layout>(s: &State<L>, t: &GameTable, legendary: &Legendary<L>) -> bool {
    legendary.iter().any(|&mine| {
        s.count_objects(mine) >= 2
            && (mine.any_pair(|a, b| same_name(s, t, a, b))
                || (s.has_stacks() && mine.any(|slot| s.multiplicity(slot) >= 2)))
    })
}

/// The legendary permanents with the same controller and name as the one in `slot`, of
/// `legendary`, each player's.
fn legend_group<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    legendary: &Legendary<L>,
    slot: L::Slot,
) -> Bitboard<L::Slot> {
    // The name of a permanent is its face up's (see CR 712.6c, 712.6d).
    let name_of = s.definition(slot).name(t);
    legendary[s.controller(slot).index()].filter(|other| s.definition(other).name(t) == name_of)
}

/// The choice for the next legend-rule group in APNAP order (see CR 704.5j).
pub(crate) fn legend_decision<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    kept: Bitboard<L::Slot>,
) -> Option<crate::decision::Decision<L>> {
    let (player, group) = unresolved_legends(s, t, kept)?;
    Some(crate::decision::Decision::objects(
        player,
        crate::decision::DecisionKind::ChooseObject,
        crate::engine::collapse(s, group),
        crate::card::Prompt::new(crate::card::Purpose::LegendRule).most(1),
    ))
}

/// The first legend-rule group, in APNAP order, with no permanent in `kept`: its controller
/// and members.
///
/// [CR 704.5j](https://yawgatog.com/resources/magic-rules/#R7045j): "If two or more legendary
/// permanents with the same name are controlled by the same player, that player chooses one of
/// them, and the rest are put into their owners' graveyards. This is called the 'legend
/// rule.'"
pub(crate) fn unresolved_legends<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    kept: Bitboard<L::Slot>,
) -> Option<(Seat, Bitboard<L::Slot>)> {
    let legendary = &legendary(s);
    for player in s.players_in_turn_order(s.players()) {
        let mut seen = Bitboard::EMPTY;
        for &slot in s.battlefield() {
            if !legendary[player.index()].contains(slot) || seen.contains(slot) {
                continue;
            }
            let group = legend_group(s, t, legendary, slot);
            if s.count_objects(group) >= 2 && (group & kept).is_empty() {
                return Some((player, group));
            }
            seen |= group;
        }
    }
    None
}

/// Applies the legend rule once every group has a kept permanent: the rest go to their
/// owners' graveyards, simultaneously.
pub(crate) fn apply_legend_rule<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    kept: Bitboard<L::Slot>,
) -> Result<(), Full> {
    let legendary = legendary(s);
    // A permanent is in its own group, so the doomed are those not kept whose group has
    // another member (or another token in the same stack).
    let legends = legendary
        .iter()
        .fold(Bitboard::EMPTY, |all, &mine| all | mine);
    let mut doomed =
        (legends & !kept).filter(|slot| s.count_objects(legend_group(s, t, &legendary, slot)) >= 2);
    if s.has_stacks() {
        let mut kept_legends = legends & kept;
        while let Some(slot) = kept_legends.min(|slot| slot) {
            kept_legends.remove(slot);
            let mult = s.multiplicity(slot);
            if mult > 1 {
                let extra = s.split_token_stack(slot, mult - 1)?;
                doomed.insert(extra);
            }
        }
    }
    s.settle_question();
    event::move_batch(
        s,
        t,
        sink,
        doomed,
        Zone::Graveyard,
        Reason::StateBased,
        Entry::default(),
    )
}

/// See [CR 708.9]: "At the end of each game, all face-down permanents, face-down
/// components of merged permanents, and face-down spells must be revealed to all players."
///
/// [CR 708.9]: https://yawgatog.com/resources/magic-rules/#R7089
pub(crate) fn reveal_face_down<L: Layout>(s: &mut State<L>, sink: &mut Sink<L>) {
    s.reveal_face_down_components();
    let reveal = |s: &mut State<L>, sink: &mut Sink<L>, slot| {
        let object = s.object(slot);
        if object.face() == crate::card::FaceIx::DOWN
            && let Some(owner) = object.owner()
        {
            s.reveal(sink, owner, slot);
        }
    };
    for i in 0..s.battlefield().len() {
        let slot = s.battlefield()[i];
        reveal(s, sink, slot);
    }
    for i in 0..s.stack().len() {
        if let Some(spell) = s.stack()[i].spell() {
            reveal(s, sink, spell.slot);
        }
    }
    for (_, slot) in s
        .phased_out()
        .sorted(|slot| (s.object(slot).timestamp(), slot))
    {
        reveal(s, sink, slot);
    }
}

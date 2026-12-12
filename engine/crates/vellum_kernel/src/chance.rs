//! What chance produced, as a save records it (architecture §14): the identity of each hidden
//! card at the moment a player first learns it, and each coin flip's and die roll's result. A replay
//! reproduces these outcomes rather than the random draws behind them, so it does not depend
//! on the seed, on how the streams are derived, or on how many draws the engine makes.
//!
//! The session lends a [`Chance`] to the engine through the sink of the calls that play the
//! game on ([`crate::event::Sink::set_chance`]). Search never does, so its copies of the state
//! pay one branch at each chokepoint and record nothing.
//!
//! A card's identity matters from the moment someone learns it: until then, which card sits in a
//! slot no player knows could be any card of the rest of its owner's decklist, as a determinization
//! deals it ([`crate::Observation::determinize`]). No one may look at a library (see [CR 401.2]:
//! "Players can't look at or change the order of cards in a library"), and a shuffle leaves its
//! cards in an order no player knows (see [CR 701.24a]: "randomize the cards within it so that no
//! player knows their order"). So replay binds a recorded card to the slot being revealed by
//! swapping identities with another slot of the same owner and zone that no player knows, the move
//! a shuffle's rebinding makes ([`crate::zone`]). A shuffled library's order never matters until
//! one of its cards is revealed.
//!
//! [CR 401.2]: https://yawgatog.com/resources/magic-rules/#R4012
//! [CR 701.24a]: https://yawgatog.com/resources/magic-rules/#R70124a
//!
//! Implements: none. Records and replays random outcomes.

use std::collections::{BTreeSet, VecDeque};

use crate::bitboard::Bitboard;
use crate::event::Sink;
use crate::fixed::Full;
use crate::ids::{CardId, LargeCardIx, Seat};
use crate::layout::{Layout, Queue};
use crate::state::{Flag, State, TurnStep, Zone, ZoneKey, hidden_pick_answer, hidden_pick_of};
use crate::table::GameTable;

#[cfg(test)]
mod tests;

/// The outcome of one random event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Random {
    /// A card no player knew became known: `card` is what `owner`'s slot holds, as a game
    /// index of the widest numbering, so a record reads the same whatever layout the game is
    /// in ([`CardId::wide`]).
    Reveal { owner: Seat, card: LargeCardIx },
    /// `player` flipped a coin and won the flip, or lost it.
    Flip { player: Seat, won: bool },
    /// The subgame starts with this randomly chosen player.
    SubgameStarter(Seat),
    /// One card chosen at random from a set of candidates: `owner` and `card` identify which
    /// card was chosen (same representation as [`Random::Reveal`]).
    Pick { owner: Seat, card: LargeCardIx },
    /// `player` rolled a die with `sides` faces, and it came up `result`.
    Roll { player: Seat, sides: u8, result: u8 },
}

/// Where a replay could not reproduce what the record says chance produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mismatch {
    pub turn: u16,
    pub step: TurnStep,
    /// What the record holds next of this kind, if anything.
    pub recorded: Option<Random>,
    /// What happened instead: for a reveal, the slot's owner and the card the game's own
    /// randomness had put there.
    pub happened: Random,
}

/// The outcomes of a game's random events: recorded as they happen, and while replaying,
/// dictated by a record.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chance {
    /// Every outcome since the session last took them ([`Chance::take`]), in order.
    happened: Vec<Random>,
    /// While replaying, the recorded outcomes still to come, each kind in its own order: a
    /// later build that reveals a card at another moment relative to a flip still replays.
    replaying: Option<Recorded>,
    /// The first outcome replay could not reproduce.
    mismatch: Option<Mismatch>,
    /// The results the game's next die rolls come up, in order, as a scenario fixes them
    /// ([`Chance::with_rolls`]).
    fixed: VecDeque<u8>,
    /// Names whose zone counts can depend on a random discard, for oracle snapshots.
    discard_candidates: Option<BTreeSet<(Seat, &'static str)>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Recorded {
    reveals: VecDeque<(Seat, LargeCardIx)>,
    flips: VecDeque<(Seat, bool)>,
    subgame_starters: VecDeque<Seat>,
    picks: VecDeque<(Seat, LargeCardIx)>,
    rolls: VecDeque<(Seat, u8, u8)>,
}

impl Chance {
    /// Records which cards could be randomly discarded, so an oracle that makes its own
    /// picks can compare the public facts that are independent of their identities.
    pub fn tracking_discard_candidates() -> Self {
        Self {
            discard_candidates: Some(BTreeSet::new()),
            ..Self::default()
        }
    }

    /// The owner and name of each card that could have been discarded from a hand where
    /// the choice could change which names were discarded.
    pub fn discard_candidates(&self) -> Option<&BTreeSet<(Seat, &'static str)>> {
        self.discard_candidates.as_ref()
    }

    /// Has the outcomes in `record` happen, each kind in order, as chance would have. A
    /// recorded outcome is consumed whether or not it could be reproduced.
    pub fn replay(&mut self, record: impl IntoIterator<Item = Random>) {
        let r = self.replaying.get_or_insert_with(Recorded::default);
        for outcome in record {
            match outcome {
                Random::Reveal { owner, card } => r.reveals.push_back((owner, card)),
                Random::Flip { player, won } => r.flips.push_back((player, won)),
                Random::SubgameStarter(seat) => r.subgame_starters.push_back(seat),
                Random::Pick { owner, card } => r.picks.push_back((owner, card)),
                Random::Roll {
                    player,
                    sides,
                    result,
                } => r.rolls.push_back((player, sides, result)),
            }
        }
    }

    /// Lets chance take its course again: the game's own randomness decides from here.
    pub fn stop_replaying(&mut self) {
        self.replaying = None;
    }

    /// The first recorded outcome still to come while replaying, if any: a reveal before a
    /// flip, a flip before a subgame starter, a subgame starter before a random pick, and a
    /// random pick before a die roll.
    pub fn next_recorded(&self) -> Option<Random> {
        let r = self.replaying.as_ref()?;
        r.reveals
            .front()
            .map(|&(owner, card)| Random::Reveal { owner, card })
            .or_else(|| {
                r.flips
                    .front()
                    .map(|&(player, won)| Random::Flip { player, won })
            })
            .or_else(|| {
                r.subgame_starters
                    .front()
                    .copied()
                    .map(Random::SubgameStarter)
            })
            .or_else(|| {
                r.picks
                    .front()
                    .map(|&(owner, card)| Random::Pick { owner, card })
            })
            .or_else(|| {
                r.rolls
                    .front()
                    .map(|&(player, sides, result)| Random::Roll {
                        player,
                        sides,
                        result,
                    })
            })
    }

    /// The outcomes since the last take, in order.
    pub fn take(&mut self) -> Vec<Random> {
        std::mem::take(&mut self.happened)
    }

    /// The outcomes since the last take, in order, kept.
    pub fn happened(&self) -> &[Random] {
        &self.happened
    }

    /// The same chance, with the game's next die rolls coming up `results`, in order, whoever
    /// rolls and whatever the die: a scenario fixes its rolls so. A fixed roll is recorded
    /// in what happened as a drawn one is.
    #[must_use]
    pub fn with_rolls(mut self, results: &[u8]) -> Self {
        self.fixed.extend(results);
        self
    }

    /// The first outcome replay could not reproduce, if any, which it forgets.
    pub fn take_mismatch(&mut self) -> Option<Mismatch> {
        self.mismatch.take()
    }

    fn replaying(&self) -> bool {
        self.replaying.is_some()
    }

    fn mismatch<L: Layout>(&mut self, s: &State<L>, recorded: Option<Random>, happened: Random) {
        self.mismatch.get_or_insert(Mismatch {
            turn: s.turn.number,
            step: s.turn.step,
            recorded,
            happened,
        });
    }
}

/// Whether no player knows the card in `slot`.
fn unknown<L: Layout>(s: &State<L>, slot: L::Slot) -> bool {
    !s.known_to_someone().contains(slot)
}

/// Settles the identity of the card in `slot` as a player is about to learn it, at a
/// knowledge chokepoint (architecture §13): draw, look at, reveal, and any move to a public
/// zone or a hand. Only a card no player knows yet is settled, and a token never is: what it
/// is was never hidden.
#[inline]
pub fn settle<L: Layout>(s: &mut State<L>, sink: &mut Sink<L>, slot: L::Slot) {
    settle_but(s, sink, slot, Bitboard::EMPTY);
}

/// [`settle`], trading identities with none of `settled`: cards settled just before, which a
/// player is about to learn with this one.
fn settle_but<L: Layout>(
    s: &mut State<L>,
    sink: &mut Sink<L>,
    slot: L::Slot,
    settled: Bitboard<L::Slot>,
) {
    let Some(chance) = sink.chance.as_deref_mut() else {
        return;
    };
    let o = s.object(slot).clone();
    if !unknown(s, slot) || o.flags.has(Flag::Token) {
        return;
    }
    // A paused body run again reveals what its earlier runs revealed: chance took its course
    // there, once (crate::resolve).
    if sink.revealed.contains(slot) {
        sink.revealed.remove(slot);
        return;
    }
    if let Some(r) = &mut chance.replaying {
        let happened = Random::Reveal {
            owner: o.pile_seat(),
            card: o.card.wide(),
        };
        match r.reveals.pop_front() {
            None => chance.mismatch(s, None, happened),
            Some((owner, card)) => {
                let recorded = Some(Random::Reveal { owner, card });
                if owner != o.pile_seat() {
                    chance.mismatch(s, recorded, happened);
                } else if card != o.card.wide() {
                    // A card the layout's index cannot name is in no slot to trade with.
                    let traded = card.to::<L::Card>().and_then(|card| {
                        let p = partner(s, slot, card, settled | sink.revealed)?;
                        s.object_mut(p).card = o.card;
                        s.object_mut(slot).card = card;
                        Some(())
                    });
                    if traded.is_none() {
                        chance.mismatch(s, recorded, happened);
                    }
                }
            }
        }
    }
    chance.happened.push(Random::Reveal {
        owner: o.pile_seat(),
        card: s.object(slot).card.wide(),
    });
}

/// Takes from `run`, a copy of `s` played on, the identity of each library card no player
/// knows in `s`: a run that replayed a record may have bound recorded cards to the slots it
/// revealed, trading identities among the cards no one knew ([`settle`]). They stay unknown
/// to every player in `s`.
pub fn adopt_unknown<L: Layout>(s: &mut State<L>, run: &State<L>) {
    let known = s.known_to_someone();
    for p in s.zone_owners(Zone::Library).in_seat_order() {
        for slot in (s.zone(ZoneKey::Of(p, Zone::Library)) & !known).iter() {
            s.object_mut(slot).card = run.object(slot).card;
        }
    }
}

/// Another slot of the owner of `slot`, in its zone, that no player knows and that holds
/// `card`, but those `settled` (or revealed by an earlier run of a paused body, whose
/// identities are known in the committed state): the first by slot, as any of them would do.
fn partner<L: Layout>(
    s: &State<L>,
    slot: L::Slot,
    card: L::Card,
    settled: Bitboard<L::Slot>,
) -> Option<L::Slot> {
    let o = s.object(slot);
    if o.zone.index() >= Zone::OWNED {
        return None;
    }
    (s.zone(ZoneKey::Of(o.pile_seat(), o.zone)) & !settled)
        .iter()
        .find(|&p| p != slot && unknown(s, p) && s.object(p).card == card)
}

/// [`settle`] for each card in `cards`, those in a library from its top down and then the
/// rest by slot: an order the game's randomness does not choose, as it chooses which slots
/// are where in a library.
pub fn settle_all<L: Layout>(s: &mut State<L>, sink: &mut Sink<L>, cards: Bitboard<L::Slot>) {
    if sink.chance.is_none() {
        return;
    }
    let mut settled = Bitboard::EMPTY;
    for owner in s.zone_owners(Zone::Library).in_seat_order() {
        for i in (0..s.library(owner).len()).rev() {
            let slot = s.library(owner)[i];
            if cards.contains(slot) {
                settle_but(s, sink, slot, settled);
                settled.insert(slot);
            }
        }
    }
    for slot in (cards & !settled).iter() {
        settle_but(s, sink, slot, settled);
        settled.insert(slot);
    }
}

/// Picks a seat to choose who starts (see [CR 103.1]: "the players may use any mutually
/// agreeable method (flipping a coin, rolling dice, etc.) to do so").
///
/// [CR 103.1]: https://yawgatog.com/resources/magic-rules/#R1031
pub(crate) fn starting_player_chooser<L: Layout>(s: &mut State<L>) -> Seat {
    let players = s.players();
    let nth = s.rng.other.below(u64::from(players.count()));
    let nth = usize::try_from(nth).expect("a seat count fits in usize");
    players
        .in_seat_order()
        .nth(nth)
        .expect("a draw below the number of players")
}

/// Flips a coin for `player` and returns whether they won the flip: one draw from the game's
/// randomness, or while replaying, the recorded result.
///
/// A paused body run again flips as its earlier runs flipped, from its record
/// ([`crate::asking`]): chance took its course there, once.
pub fn flip<L: Layout>(s: &mut State<L>, sink: &mut Sink<L>, player: Seat) -> Result<bool, Full> {
    let drawn = s.rng.other.below(2) == 0;
    if let Some(outcome) = sink.asking.random_outcome() {
        return Ok(Into::<usize>::into(outcome) != 0);
    }
    let won = chance_flip(s, sink, player, drawn);
    sink.asking.note_random(index::<L>(usize::from(won)))?;
    Ok(won)
}

/// [`flip`]'s result as chance records it, or as a save being replayed dictates it.
fn chance_flip<L: Layout>(s: &State<L>, sink: &mut Sink<L>, player: Seat, drawn: bool) -> bool {
    let Some(chance) = sink.chance.as_deref_mut() else {
        return drawn;
    };
    let mut won = drawn;
    if let Some(r) = &mut chance.replaying {
        let happened = Random::Flip { player, won };
        match r.flips.pop_front() {
            Some((p, recorded)) if p == player => won = recorded,
            recorded => chance.mismatch(
                s,
                recorded.map(|(player, won)| Random::Flip { player, won }),
                happened,
            ),
        }
    }
    chance.happened.push(Random::Flip { player, won });
    won
}

/// `n` as a record entry.
fn index<L: Layout>(n: usize) -> L::Index {
    L::Index::try_from(n)
        .ok()
        .expect("a slot's index and one more fit an index")
}

/// Rolls a die with `sides` faces for `player` and returns the result, from 1 to `sides`: one
/// draw from the game's randomness, or while replaying, the recorded result. Every face is
/// equally likely, as a fair die's are.
///
/// A paused body run again rolls as its earlier runs rolled, from its record
/// ([`crate::asking`]): chance took its course there, once.
pub fn roll<L: Layout>(
    s: &mut State<L>,
    sink: &mut Sink<L>,
    player: Seat,
    sides: u8,
) -> Result<u8, Full> {
    let drawn = u8::try_from(s.rng.other.below(u64::from(sides.max(1))))
        .expect("a draw below a u8 fits in a u8")
        + 1;
    if let Some(outcome) = sink.asking.random_outcome() {
        return Ok(u8::try_from(Into::<usize>::into(outcome)).unwrap_or(drawn));
    }
    let result = chance_roll(s, sink, player, sides, drawn);
    sink.asking.note_random(index::<L>(usize::from(result)))?;
    Ok(result)
}

/// [`roll`]'s result as chance records it, a scenario fixes it, or a save being replayed
/// dictates it.
fn chance_roll<L: Layout>(
    s: &State<L>,
    sink: &mut Sink<L>,
    player: Seat,
    sides: u8,
    drawn: u8,
) -> u8 {
    let Some(chance) = sink.chance.as_deref_mut() else {
        return drawn;
    };
    let mut result = chance.fixed.pop_front().unwrap_or(drawn);
    if let Some(r) = &mut chance.replaying {
        let happened = Random::Roll {
            player,
            sides,
            result,
        };
        match r.rolls.pop_front() {
            Some((p, d, recorded))
                if p == player && d == sides && (1..=sides).contains(&recorded) =>
            {
                result = recorded;
            }
            recorded => chance.mismatch(
                s,
                recorded.map(|(player, sides, result)| Random::Roll {
                    player,
                    sides,
                    result,
                }),
                happened,
            ),
        }
    }
    chance.happened.push(Random::Roll {
        player,
        sides,
        result,
    });
    result
}

/// Chooses who starts a subgame, honoring the recorded choice during replay.
pub fn subgame_starter<L: Layout>(s: &mut State<L>, sink: &mut Sink<L>) -> Seat {
    let drawn = starting_player_chooser(s);
    let Some(chance) = sink.chance.as_deref_mut() else {
        return drawn;
    };
    let mut starter = drawn;
    if let Some(r) = &mut chance.replaying {
        if let Some(recorded) = r.subgame_starters.pop_front() {
            starter = recorded;
        } else {
            chance.mismatch(s, None, Random::SubgameStarter(drawn));
        }
    }
    chance.happened.push(Random::SubgameStarter(starter));
    starter
}

/// Records the possible names of cards in a partial random discard when requested by the
/// caller. A whole hand, or a hand of one name, always discards the same names and counts.
pub fn track_discard_candidates<L: Layout>(
    s: &State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    player: Seat,
    hand: Bitboard<L::Slot>,
    count: i64,
) {
    let Some(candidates) = sink
        .chance
        .as_deref_mut()
        .and_then(|chance| chance.discard_candidates.as_mut())
    else {
        return;
    };
    if count >= i64::from(hand.count()) {
        return;
    }
    let mut names = hand.iter().map(|slot| s.name(t, slot));
    if let Some(first) = names.next()
        && names.any(|name| name != first)
    {
        candidates.extend(hand.iter().map(|slot| (player, s.name(t, slot))));
    }
}

/// Picks one object uniformly at random from `candidates` (which must be non-empty): one draw
/// from the game's randomness, or while replaying, a candidate matching the recorded owner
/// and card: the one drawn, if it does.
///
/// The draw indexes the candidates in [`State::in_game_order`], never in slot order. Slots are
/// handles that the deal fills at random, so with the same seed an index into slot order
/// would pick a different card whenever the deck's slots were numbered differently.
pub fn pick_at_random<L: Layout>(
    s: &mut State<L>,
    t: &GameTable,
    sink: &mut Sink<L>,
    candidates: Bitboard<L::Slot>,
) -> Result<L::Slot, Full> {
    debug_assert!(!candidates.is_empty());
    let count = u64::from(candidates.count());
    let index = usize::try_from(s.rng.other.below(count))
        .expect("the draw is less than the candidate count");
    let drawn = *s
        .in_game_order(t, candidates)?
        .as_slice()
        .get(index)
        .expect("candidates is non-empty");
    // A paused body run again picks what its earlier runs picked, from its record
    // ([`crate::asking`]): chance took its course there, once.
    if let Some(picked) = sink
        .asking
        .random_outcome()
        .and_then(hidden_pick_of::<L>)
        .filter(|&slot| candidates.contains(slot))
    {
        return Ok(picked);
    }
    let chosen = chance_pick(s, sink, candidates, drawn);
    sink.asking
        .note_random(hidden_pick_answer::<L>(Some(chosen)))?;
    Ok(chosen)
}

/// [`pick_at_random`]'s pick as chance records it, or as a save being replayed dictates it.
fn chance_pick<L: Layout>(
    s: &State<L>,
    sink: &mut Sink<L>,
    candidates: Bitboard<L::Slot>,
    drawn: L::Slot,
) -> L::Slot {
    let Some(chance) = sink.chance.as_deref_mut() else {
        return drawn;
    };
    let mut chosen = drawn;
    if let Some(r) = &mut chance.replaying {
        let o = s.object(drawn);
        let happened = Random::Pick {
            owner: o.pile_seat(),
            card: o.card.wide(),
        };
        match r.picks.pop_front() {
            None => chance.mismatch(s, None, happened),
            Some((owner, card)) => {
                let recorded_as = |slot: L::Slot| {
                    let obj = s.object(slot);
                    obj.pile_seat() == owner && obj.card.wide() == card
                };
                // The candidate drawn as the game drew it, where it matches: another copy of
                // the same card would be a different object, in a different place in its
                // zone, and the replay's views would part from the game's.
                let matched = if recorded_as(drawn) {
                    Some(drawn)
                } else {
                    candidates.iter().find(|&slot| recorded_as(slot))
                };
                match matched {
                    Some(slot) => chosen = slot,
                    None => chance.mismatch(s, Some(Random::Pick { owner, card }), happened),
                }
            }
        }
    }
    let o = s.object(chosen);
    chance.happened.push(Random::Pick {
        owner: o.pile_seat(),
        card: o.card.wide(),
    });
    chosen
}

/// Whether the sink holds a chance that is replaying a record, which may have bound
/// identities.
pub fn replaying<L: Layout>(sink: &Sink<L>) -> bool {
    sink.chance.as_deref().is_some_and(Chance::replaying)
}
